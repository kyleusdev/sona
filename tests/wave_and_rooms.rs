use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sona::audio::commands::{AudioCommand, AudioEvent, AudioSource, PlaybackState};
use sona::audio::engine::{AudioBackend, AudioEngineHandle, AudioError, GaplessTransitionInfo};
use sona::rooms::protocol::{RoomEvent, RoomPlaybackState, RoomTrack};
use sona::rooms::{
    ClockEstimator, DriftController, DriftDecision, RoomConnectOptions, RoomsClient,
    build_ws_url_with_options, expected_room_position_ms,
};
use sona::ytm::client::{WaveMixMode, WaveSeedPool};
use sona::ytm::models::{AlbumRef, ArtistRef, LikeStatus, Track, TrackSource};
use sona::ytm::resolver::StreamResolver;
use sona::ytm::wave::{
    CandidateBatch, CandidateOrigin, Listen, Observation, SessionContext, Taste, TasteProfile,
    canonical_song_key, extract_genre_hints_from_text, rerank_active_wave_queue,
};

fn make_track(id: &str, title: &str, artist: &str, genres: &[&str], duration_secs: u64) -> Track {
    Track {
        id: id.to_owned(),
        title: title.to_owned(),
        artists: vec![ArtistRef {
            id: Some(format!("ar_{}", artist.to_lowercase().replace(' ', "_"))),
            name: artist.to_owned(),
        }],
        album: Some(AlbumRef {
            id: format!("al_{}", artist.to_lowercase().replace(' ', "_")),
            name: format!("{artist} Album"),
        }),
        duration_secs: Some(duration_secs),
        thumbnails: Vec::new(),
        like_status: LikeStatus::Unknown,
        is_explicit: false,
        genres: genres.iter().map(|s| (*s).to_owned()).collect(),
        source: TrackSource::YouTubeMusic {
            video_id: id.to_owned(),
        },
    }
}

fn complete_listen(track: Track, at: i64, repeated: bool) -> Listen {
    Listen {
        track,
        at,
        weight: if repeated { 5 } else { 4 },
        heard_secs: 200,
        completed: true,
        repeated,
    }
}

fn skip_listen(track: Track, at: i64) -> Listen {
    Listen {
        track,
        at,
        weight: -4,
        heard_secs: 6,
        completed: false,
        repeated: false,
    }
}

// ============================================================================
// 1. Personal Wave: Distinct Musical Profiles, Artist Graph & Multi-Seed Consensus
// ============================================================================

#[test]
fn personal_wave_adapts_cleanly_across_different_music_profiles() {
    let now = 1_800_000_000_i64; // ~08:00 UTC

    let synth_pool = [
        make_track(
            "s1",
            "Nightcall",
            "Kavinsky",
            &["synthwave", "electronic"],
            258,
        ),
        make_track(
            "s2",
            "Sunset",
            "The Midnight",
            &["synthwave", "retrowave"],
            275,
        ),
        make_track(
            "s3",
            "Turbo Killer",
            "Carpenter Brut",
            &["synthwave", "darksynth"],
            208,
        ),
    ];
    let rock_pool = [
        make_track("r1", "Группа крови", "Кино", &["post-punk", "rock"], 285),
        make_track(
            "r2",
            "Судно",
            "Молчат Дома",
            &["post-punk", "coldwave"],
            141,
        ),
        make_track(
            "r3",
            "Everlong",
            "Foo Fighters",
            &["alternative", "rock"],
            250,
        ),
    ];

    let mut synth_profile = TasteProfile::default();
    let mut rock_profile = TasteProfile::default();
    for i in 0..6 {
        synth_profile.record_listen(complete_listen(
            synth_pool[i % synth_pool.len()].clone(),
            now - (i as i64) * 3600,
            false,
        ));
        rock_profile.record_listen(complete_listen(
            rock_pool[i % rock_pool.len()].clone(),
            now - (i as i64) * 3600,
            false,
        ));
    }

    // Shared candidate pool containing brand-new tracks from both worlds
    let candidates = vec![
        make_track(
            "cand_synth",
            "Neon Drift",
            "Timecop1983",
            &["synthwave"],
            240,
        ),
        make_track("cand_rock", "Звезда", "Буерак", &["post-punk", "rock"], 210),
        make_track(
            "cand_synth2",
            "Midnight Highway",
            "FM-84",
            &["synthwave", "electronic"],
            260,
        ),
        make_track(
            "cand_rock2",
            "Ночной город",
            "Перемотка",
            &["post-punk"],
            195,
        ),
    ];

    let synth_taste = Taste::from_pool(
        &WaveSeedPool {
            profile: Some(synth_profile),
            ..Default::default()
        },
        now,
    );
    let rock_taste = Taste::from_pool(
        &WaveSeedPool {
            profile: Some(rock_profile),
            ..Default::default()
        },
        now,
    );

    let synth_ranked = synth_taste.rank_wave(
        vec![CandidateBatch {
            origin: CandidateOrigin::SeedRadio { seed_idx: 0 },
            seed_artist: None,
            inferred_genres: Vec::new(),
            tracks: candidates.clone(),
        }],
        WaveMixMode::Personal,
        4,
        &HashSet::new(),
        None,
    );
    let rock_ranked = rock_taste.rank_wave(
        vec![CandidateBatch {
            origin: CandidateOrigin::SeedRadio { seed_idx: 0 },
            seed_artist: None,
            inferred_genres: Vec::new(),
            tracks: candidates,
        }],
        WaveMixMode::Personal,
        4,
        &HashSet::new(),
        None,
    );

    assert!(
        synth_ranked[0].id.starts_with("cand_synth"),
        "expected synthwave fan top pick to be synthwave, got {}",
        synth_ranked[0].id
    );
    assert!(
        rock_ranked[0].id.starts_with("cand_rock"),
        "expected post-punk fan top pick to be post-punk, got {}",
        rock_ranked[0].id
    );
}

#[test]
fn personal_wave_discovers_unheard_artists_via_artist_graph_and_multi_seed_consensus() {
    let now = 1_800_000_000_i64;
    let mut profile = TasteProfile::default();

    let fav = make_track("fav1", "Instant Crush", "Daft Punk", &["electronic"], 337);
    for d in 0..5 {
        profile.record_listen(complete_listen(fav.clone(), now - d * 86_400, false));
    }
    // Feed real artist similarity graph: Daft Punk <-> Justice (user has NEVER played Justice!)
    profile.ingest_artist_relationships(
        "Daft Punk",
        &[(Some("ar_justice".to_owned()), "Justice".to_owned())],
        &["electronic".to_owned(), "french house".to_owned()],
    );

    let adjacent = profile.discover_adjacent_artists(now, 5);
    assert!(
        adjacent.iter().any(|(name, _, _)| name == "Justice"),
        "artist graph should surface unheard related artist Justice, got {adjacent:?}"
    );

    let taste = Taste::from_pool(
        &WaveSeedPool {
            profile: Some(profile),
            ..Default::default()
        },
        now,
    );
    let justice_track = make_track("j1", "D.A.N.C.E.", "Justice", &[], 242);
    let random_track = make_track("u1", "Random Song", "Unrelated Band", &[], 242);
    assert!(
        taste.affinity(&justice_track) > taste.affinity(&random_track),
        "1-hop graph-connected unheard artist must score higher than unrelated artist"
    );

    // Multi-seed consensus: track surfaced by 2 independent seeds beats a 1-seed track!
    let consensus = make_track("cons", "Consensus Cut", "New Artist A", &[], 210);
    let one_off = make_track("one", "One-Off Cut", "New Artist B", &[], 210);
    let ranked = taste.rank_wave(
        vec![
            CandidateBatch {
                origin: CandidateOrigin::SeedRadio { seed_idx: 0 },
                seed_artist: None,
                inferred_genres: Vec::new(),
                tracks: vec![one_off, consensus.clone()],
            },
            CandidateBatch {
                origin: CandidateOrigin::SeedRadio { seed_idx: 1 },
                seed_artist: None,
                inferred_genres: Vec::new(),
                tracks: vec![consensus],
            },
        ],
        WaveMixMode::Personal,
        4,
        &HashSet::new(),
        None,
    );
    assert_eq!(ranked[0].id, "cons");
}

#[test]
fn personal_wave_adapts_immediately_to_skips_new_genres_throwbacks_and_reranks_queue() {
    let now = 1_800_000_000_i64;
    let mut profile = TasteProfile::default();
    let mut session = SessionContext::default();

    // Old favorite from 60 days ago (throwback!)
    let throwback = make_track("old_fav", "Classic Hit", "Old Band", &["rock"], 230);
    for i in 0..4 {
        profile.record_listen(complete_listen(
            throwback.clone(),
            now - (60 + i) * 86_400,
            false,
        ));
    }

    // User suddenly starts exploring Jazz today (new emerging genre!)
    let jazz1 = make_track("jz1", "Blue in Green", "Miles Davis", &["jazz"], 320);
    let jazz2 = make_track("jz2", "Autumn Leaves", "Bill Evans", &["jazz"], 300);
    profile.record_listen(complete_listen(jazz1.clone(), now - 7200, false));
    profile.record_listen(complete_listen(jazz2.clone(), now - 3600, false));
    assert!(
        profile.rising_genres(now, 3).contains(&"jazz".to_owned()),
        "emerging jazz genre should be detected in rising_genres"
    );

    // User skips 2 tracks by "Annoying Artist" in the current session!
    let skip1 = make_track("sk1", "Loud Track 1", "Annoying Artist", &["hyperpop"], 150);
    let skip2 = make_track("sk2", "Loud Track 2", "Annoying Artist", &["hyperpop"], 150);
    for s in [skip1, skip2] {
        let listen = skip_listen(s.clone(), now - 60);
        let genres = profile.genres_for_track(&s);
        session.record_listen(&listen, &genres);
        profile.record_listen(listen);
    }

    let pool = WaveSeedPool {
        profile: Some(profile.clone()),
        session: Some(session),
        ..Default::default()
    };
    let taste = Taste::from_pool(&pool, now);
    assert!(
        taste.is_throwback(&throwback),
        "60-day-old loved track should register as throwback"
    );

    // Live queue re-ranking immediately demotes remaining tracks by the skipped artist!
    let remaining_up_next = vec![
        make_track("sk3", "Loud Track 3", "Annoying Artist", &["hyperpop"], 150),
        make_track("jz3", "So What", "Chet Baker", &["jazz"], 280),
        make_track("jz4", "Take Five", "Dave Brubeck", &["jazz"], 310),
    ];
    let reranked = rerank_active_wave_queue(
        &pool,
        WaveMixMode::Personal,
        Some(&jazz2),
        remaining_up_next,
        now,
    );
    assert_ne!(
        reranked[0].id, "sk3",
        "live skip rerank must demote skipped artist from next-up slot"
    );
    assert_eq!(reranked.last().unwrap().id, "sk3");
}

#[test]
fn personal_wave_deduplicates_remasters_enforces_artist_spacing_and_persists_profile() {
    let now = 1_800_000_000_i64;
    let mut profile = TasteProfile::default();
    let liked = make_track("l1", "Seed Song", "Artist 0", &["indie"], 210);
    profile.record_like(&liked, true, now - 86_400);

    // Verify canonical deduplication collapses official audio / remaster / feat variants
    let v1 = make_track("id1", "Nightcall", "Kavinsky", &["synthwave"], 258);
    let v2 = make_track(
        "id2",
        "Nightcall (Official Audio)",
        "Kavinsky",
        &["synthwave"],
        258,
    );
    let v3 = make_track(
        "id3",
        "Nightcall [Remastered 2020]",
        "Kavinsky",
        &["synthwave"],
        258,
    );
    let v4 = make_track(
        "id4",
        "Nightcall - Official Video",
        "Kavinsky",
        &["synthwave"],
        258,
    );
    assert_eq!(canonical_song_key(&v1), canonical_song_key(&v2));
    assert_eq!(canonical_song_key(&v1), canonical_song_key(&v3));
    assert_eq!(canonical_song_key(&v1), canonical_song_key(&v4));

    // Build 500 candidates across 25 artists (including remaster duplicates) and profile ranking speed!
    let mut cands = vec![v1, v2, v3, v4];
    for a in 0..25 {
        for k in 0..20 {
            cands.push(make_track(
                &format!("c_{a}_{k}"),
                &format!("Song {k}"),
                &format!("Artist {a}"),
                if a % 2 == 0 {
                    &["indie"]
                } else {
                    &["electronic"]
                },
                180 + (k as u64) * 5,
            ));
        }
    }

    let taste = Taste::from_pool(
        &WaveSeedPool {
            profile: Some(profile.clone()),
            ..Default::default()
        },
        now,
    );
    let t0 = Instant::now();
    let wave = taste.rank_wave(
        vec![CandidateBatch {
            origin: CandidateOrigin::SeedRadio { seed_idx: 0 },
            seed_artist: None,
            inferred_genres: Vec::new(),
            tracks: cands,
        }],
        WaveMixMode::Personal,
        36,
        &HashSet::new(),
        None,
    );
    let rank_elapsed = t0.elapsed();
    assert_eq!(wave.len(), 36);
    assert!(
        rank_elapsed < Duration::from_millis(80),
        "ranking 500 candidates should be ultra-fast (<80ms), took {rank_elapsed:?}"
    );

    // Zero duplicate Nightcalls
    let nightcalls = wave
        .iter()
        .filter(|t| t.title.to_lowercase().starts_with("nightcall"))
        .count();
    assert!(nightcalls <= 1);

    // Zero back-to-back identical primary artists & strict per-artist cap (<= 2)
    let mut counts = std::collections::HashMap::<String, usize>::new();
    for pair in wave.windows(2) {
        let a1 = pair[0].artists[0].name.to_lowercase();
        let a2 = pair[1].artists[0].name.to_lowercase();
        assert_ne!(a1, a2, "wave must never play the same artist back-to-back");
    }
    for t in &wave {
        let c = counts.entry(t.artists[0].name.to_lowercase()).or_default();
        *c += 1;
        assert!(
            *c <= 2,
            "artist {} exceeded cap of 2 in 36-track wave",
            t.artists[0].name
        );
    }

    // Verify genre hint extraction from multilingual YTM playlist titles
    let hints = extract_genre_hints_from_text("Ночной пост-панк и Dark Synthwave");
    assert!(hints.contains(&"post-punk".to_owned()));
    assert!(hints.contains(&"synthwave".to_owned()));

    // Verify TasteProfile persists atomically independent of continue_where_left_off
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("sona_taste_test_{}_{nanos}", std::process::id()));
    let path = dir.join("taste_profile.json");
    profile.save_to(&path).expect("save taste profile");
    let loaded = TasteProfile::load_from(&path).expect("load taste profile");
    assert!(loaded.tracks.contains_key("l1"));
    assert!(loaded.artists.contains_key("artist 0"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn observation_tracks_repeat_and_excludes_pauses() {
    let t = make_track("obs1", "Repeat Song", "Artist", &["indie"], 200);
    let t0 = Instant::now();
    let mut obs = Observation::new(t);
    obs.mark_repeated();
    obs.playing(true, t0);
    obs.playing(false, t0 + Duration::from_secs(160));
    let listen = obs
        .finish(t0 + Duration::from_secs(500), 1000, true)
        .unwrap();
    assert_eq!(listen.weight, 5);
    assert!(listen.completed);
    assert!(listen.repeated);
    assert_eq!(listen.heard_secs, 160);
}

// ============================================================================
// 2. Listening Rooms: High Latency Clock Sync, Two-Stage Drift & Room Switching
// ============================================================================

#[tokio::test]
async fn rooms_high_latency_sync_and_rapid_room_switch_isolation() {
    // High-latency (420-620ms RTT) + spike simulation
    let mut clock = ClockEstimator::new();
    let true_offset = 1_450_i64;
    for i in 0..6 {
        let sent = 100_000 + i * 500;
        let rtt = 420 + (i % 3) * 80;
        let server_ts = sent + (rtt / 2) + true_offset;
        clock.record_sample(sent, server_ts, sent + rtt);
    }
    // Massive asymmetric congestion spike (+2.5s RTT)
    let (offset, _) = clock.record_sample(105_000, 108_000, 107_500);
    assert!((offset - true_offset).abs() <= 40, "got {offset}ms");

    // Verify expected position projection + two-stage drift controller
    let playback = RoomPlaybackState {
        current_track: Some(RoomTrack {
            item_id: Some("item_1".to_owned()),
            video_id: "vid_abc".to_owned(),
            title: "Sync Test".to_owned(),
            artist: "Artist".to_owned(),
            cover_url: None,
            duration: Some(300),
            added_by_id: None,
            added_by_name: None,
        }),
        is_playing: true,
        position_ms: 20_000,
        server_timestamp_ms: 200_000,
        revision: 3,
    };
    let expected = expected_room_position_ms(&playback, 200_000 - offset + 5_000, offset);
    assert!((expected - 25_000).abs() <= 40);

    let mut drift = DriftController::new();
    let now = Instant::now();
    // 180ms ahead -> gentle 0.97x slow-down nudge (no seek click!)
    assert_eq!(
        drift.evaluate_sync(expected + 180, expected, true, 350, now),
        DriftDecision::SpeedNudge(0.97)
    );
    // 1200ms behind -> hard seek with lead compensation
    assert!(matches!(
        drift.evaluate_sync(expected - 1200, expected, true, 350, now),
        DriftDecision::HardSeek { .. }
    ));

    // Rapid room switching: generation token strictly isolates events across switches
    let (mut client, slot) = RoomsClient::new();
    let mut rx = slot.take().await.unwrap();
    let g0 = client.generation();
    client.disconnect(true);
    let g1 = client.generation();
    assert_ne!(g0, g1);
    let (evt_gen, evt) = rx.recv().await.unwrap();
    assert_eq!(evt_gen, g1);
    assert!(matches!(evt, RoomEvent::Disconnected { reason: None }));

    // Handshake URL encodes full creator options & stable client_id
    let ws_url = build_ws_url_with_options(
        "https://rooms.example.workers.dev",
        "ryk-492",
        "Alex",
        &RoomConnectOptions {
            room_name: Some("Chill Session".to_owned()),
            collaborative: Some(true),
            allow_guest_queue: Some(false),
            avatar_color: Some("#22c55e".to_owned()),
            client_id: Some(client.client_id().to_owned()),
        },
    )
    .expect("ws url");
    assert!(ws_url.contains("client_id=sona_"));
    assert!(ws_url.contains("room_name=Chill+Session"));
    assert!(ws_url.contains("allow_guest_queue=false"));
}

// ============================================================================
// 3. Gapless Audio Preparation, Instant Pre-Decoded Switch & Zero-Hop Cache
// ============================================================================

struct GaplessMockBackend {
    state: PlaybackState,
    current_id: Option<String>,
    prepared: Option<(String, bool)>,
    pumps_left: usize,
    pending_transition: Option<GaplessTransitionInfo>,
    activated_prepared_instantly: Arc<AtomicBool>,
}

impl AudioBackend for GaplessMockBackend {
    fn load_and_play(
        &mut self,
        _source: AudioSource,
        _duration_hint: Option<Duration>,
    ) -> Result<Option<Duration>, AudioError> {
        self.state = PlaybackState::Playing;
        self.pumps_left = 3;
        Ok(Some(Duration::from_secs(180)))
    }

    fn prepare_next(
        &mut self,
        track_id: String,
        _source: AudioSource,
        _duration_hint: Option<Duration>,
        auto_chain: bool,
    ) -> Result<(), AudioError> {
        self.prepared = Some((track_id, auto_chain));
        Ok(())
    }

    fn clear_prepared_next(&mut self) {
        self.prepared = None;
    }

    fn try_activate_prepared(
        &mut self,
        track_id: &str,
    ) -> Result<Option<Option<Duration>>, AudioError> {
        if self.prepared.as_ref().is_some_and(|(id, _)| id == track_id) {
            self.prepared = None;
            self.current_id = Some(track_id.to_owned());
            self.state = PlaybackState::Playing;
            self.pumps_left = 5;
            self.activated_prepared_instantly
                .store(true, Ordering::Release);
            return Ok(Some(Some(Duration::from_secs(210))));
        }
        Ok(None)
    }

    fn take_gapless_transition(&mut self) -> Option<GaplessTransitionInfo> {
        self.pending_transition.take()
    }

    fn pause(&mut self) -> Result<(), AudioError> {
        self.state = PlaybackState::Paused;
        Ok(())
    }

    fn resume(&mut self) -> Result<(), AudioError> {
        self.state = PlaybackState::Playing;
        Ok(())
    }

    fn stop(&mut self) {
        self.state = PlaybackState::Stopped;
        self.pumps_left = 0;
    }

    fn seek(&mut self, pos: Duration) -> Result<Duration, AudioError> {
        Ok(pos)
    }

    fn set_volume(&mut self, _: f32) {}
    fn set_muted(&mut self, _: bool) {}
    fn position(&self) -> Duration {
        Duration::ZERO
    }
    fn duration(&self) -> Option<Duration> {
        Some(Duration::from_secs(180))
    }
    fn state(&self) -> PlaybackState {
        self.state
    }

    fn pump(&mut self) -> Result<bool, AudioError> {
        if self.pumps_left > 0 {
            self.pumps_left -= 1;
            if self.pumps_left == 0
                && let Some((next_id, true)) = self.prepared.take()
            {
                self.pending_transition = Some(GaplessTransitionInfo {
                    from_track_id: self.current_id.clone().unwrap_or_default(),
                    to_track_id: next_id.clone(),
                    duration: Some(Duration::from_secs(200)),
                    format_info: None,
                });
                self.current_id = Some(next_id);
                self.pumps_left = 4;
            }
        }
        Ok(true)
    }

    fn has_ended(&self) -> bool {
        self.state == PlaybackState::Playing
            && self.pumps_left == 0
            && self.pending_transition.is_none()
    }
}

#[tokio::test]
async fn audio_engine_executes_gapless_transition_and_instant_prepared_skip() {
    let activated_fast = Arc::new(AtomicBool::new(false));
    let backend = GaplessMockBackend {
        state: PlaybackState::Stopped,
        current_id: None,
        prepared: None,
        pumps_left: 0,
        pending_transition: None,
        activated_prepared_instantly: Arc::clone(&activated_fast),
    };
    let (handle, mut rx) = AudioEngineHandle::spawn_with_backend(backend, 0.8, false).unwrap();

    let t1 = make_track("t1", "Song 1", "A", &[], 180);
    let t2 = make_track("t2", "Song 2", "B", &[], 200);
    let t3 = make_track("t3", "Song 3", "C", &[], 210);

    // 1. Start t1 and immediately prepare t2 with auto_chain = true
    handle
        .send(AudioCommand::Load {
            generation: 1,
            track: t1,
            source: AudioSource::Memory {
                bytes: Vec::new(),
                hint_ext: None,
            },
        })
        .await
        .unwrap();
    handle
        .send(AudioCommand::PrepareNext {
            track: t2,
            source: AudioSource::Memory {
                bytes: Vec::new(),
                hint_ext: None,
            },
            auto_chain: true,
        })
        .await
        .unwrap();

    // Must observe seamless GaplessTransition from t1 -> t2 without Stopping!
    let mut saw_gapless = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(AudioEvent::GaplessTransition {
            from_track_id,
            to_track_id,
            ..
        })) = tokio::time::timeout(Duration::from_millis(300), rx.recv()).await
        {
            assert_eq!(from_track_id, "t1");
            assert_eq!(to_track_id, "t2");
            saw_gapless = true;
            break;
        }
    }
    assert!(saw_gapless, "expected seamless GaplessTransition t1 -> t2");

    // 2. Prepare t3 (auto_chain = false, e.g. Listening Room mode) and trigger manual Load(t3)
    handle
        .send(AudioCommand::PrepareNext {
            track: t3.clone(),
            source: AudioSource::Memory {
                bytes: Vec::new(),
                hint_ext: None,
            },
            auto_chain: false,
        })
        .await
        .unwrap();
    handle
        .send(AudioCommand::Load {
            generation: 2,
            track: t3,
            source: AudioSource::Memory {
                bytes: Vec::new(),
                hint_ext: None,
            },
        })
        .await
        .unwrap();

    // Verify Load(t3) used instant prepared activation WITHOUT emitting a Loading flash!
    let mut saw_playing_t3 = false;
    let mut saw_loading_t3 = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    while tokio::time::Instant::now() < deadline && !saw_playing_t3 {
        if let Ok(Some(evt)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await {
            match evt {
                AudioEvent::StateChanged(PlaybackState::Loading) => saw_loading_t3 = true,
                AudioEvent::StateChanged(PlaybackState::Playing) => saw_playing_t3 = true,
                _ => {}
            }
        }
    }
    assert!(activated_fast.load(Ordering::Acquire));
    assert!(saw_playing_t3);
    assert!(
        !saw_loading_t3,
        "pre-decoded Load must skip Loading state flicker"
    );

    handle.send(AudioCommand::Shutdown).await.unwrap();
}

#[tokio::test]
async fn stream_resolver_sync_peek_and_head_notify_are_zero_hop_for_local_files() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("sona_peek_test_{}_{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let audio_file = dir.join("song.flac");
    std::fs::write(&audio_file, b"fLaC_dummy_payload").unwrap();

    let resolver = StreamResolver::default();
    let src = TrackSource::LocalFile {
        path: audio_file.to_string_lossy().into_owned(),
    };
    assert_eq!(resolver.peek_cached_file(&src), Some(audio_file.clone()));

    let rx = resolver.prefetch_queue_and_notify_head(vec![src]);
    let resolved = tokio::time::timeout(Duration::from_millis(200), rx)
        .await
        .expect("must resolve instantaneously")
        .expect("oneshot ok");
    assert_eq!(resolved, Some(audio_file));

    let _ = std::fs::remove_dir_all(&dir);
}
