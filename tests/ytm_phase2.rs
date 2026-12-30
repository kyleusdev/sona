use std::time::Duration;

use sona::ytm::client::{YtmClient, YtmError};
use sona::ytm::models::{SearchTab, Thumbnail};
use sona::ytm::resolver::{
    ResolveError, StreamResolver, extract_visitor_data, select_best_direct_audio_formats,
    video_target_url,
};

#[tokio::test]
async fn resolver_detects_missing_yt_dlp_binary() {
    let resolver = StreamResolver::new(Some("definitely-nonexistent-yt-dlp-binary-xyz".to_owned()));

    let probe_err = resolver
        .check_available()
        .await
        .expect_err("expected missing binary error");
    assert!(
        matches!(probe_err, ResolveError::YtDlpNotFound { .. }),
        "unexpected error: {probe_err:?}"
    );

    let resolve_err = resolver
        .resolve("dQw4w9WgXcQ")
        .await
        .expect_err("expected missing binary error");
    assert!(
        matches!(resolve_err, ResolveError::YtDlpNotFound { .. }),
        "unexpected error: {resolve_err:?}"
    );
}

#[tokio::test]
async fn resolver_rejects_empty_video_id() {
    let resolver = StreamResolver::default();
    let err = resolver
        .resolve("   ")
        .await
        .expect_err("expected empty id error");
    assert!(matches!(err, ResolveError::InvalidVideoId));
}

#[tokio::test]
async fn resolver_ttl_cache_hit_invalidation_and_expiration() {
    let resolver = StreamResolver::with_ttl(
        Some("definitely-nonexistent-yt-dlp-binary-xyz".to_owned()),
        Duration::from_millis(60),
    );

    let expected = "https://rr1---sn-example.googlevideo.com/videoplayback?id=test";
    resolver.insert_cached("abc123XYZ_-", expected);

    // Must serve directly from cache without spawning yt-dlp.
    let resolved = resolver
        .resolve("abc123XYZ_-")
        .await
        .expect("cache hit should succeed without invoking yt-dlp");
    assert_eq!(resolved, expected);
    assert_eq!(resolver.cached_count(), 1);

    // Wait for TTL expiry and verify cache miss triggers subprocess (which fails with NotFound).
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(resolver.get_cached("abc123XYZ_-").is_none());
    resolver.prune_expired();
    assert_eq!(resolver.cached_count(), 0);

    let err = resolver
        .resolve("abc123XYZ_-")
        .await
        .expect_err("expired entry should attempt subprocess");
    assert!(matches!(err, ResolveError::YtDlpNotFound { .. }));

    // Invalidation removes fresh entries immediately.
    resolver.insert_cached("fresh_id", expected);
    assert!(resolver.get_cached("fresh_id").is_some());
    resolver.invalidate("fresh_id");
    assert!(resolver.get_cached("fresh_id").is_none());
}

#[test]
fn video_target_url_handles_leading_hyphen_and_full_urls() {
    assert_eq!(
        video_target_url("-abc123XYZ_"),
        "https://music.youtube.com/watch?v=-abc123XYZ_"
    );
    assert_eq!(
        video_target_url("https://music.youtube.com/watch?v=dQw4w9WgXcQ"),
        "https://music.youtube.com/watch?v=dQw4w9WgXcQ"
    );
}

#[test]
fn resolver_custom_path_overrides_discovery() {
    let custom = "C:\\Custom\\yt-dlp.exe";
    let resolver = StreamResolver::new(Some(custom.to_owned()));
    assert!(resolver.has_custom_path());
    assert_eq!(resolver.yt_dlp_binary(), custom);

    resolver.set_custom_path(None);
    assert!(!resolver.has_custom_path());
    let detected = resolver.yt_dlp_binary();
    assert!(!detected.is_empty());
}

#[test]
fn thumbnail_selects_highest_resolution() {
    let thumbs = vec![
        Thumbnail {
            url: "https://example.com/small.jpg".to_owned(),
            width: 60,
            height: 60,
        },
        Thumbnail {
            url: "https://example.com/large.jpg".to_owned(),
            width: 544,
            height: 544,
        },
        Thumbnail {
            url: "https://example.com/mid.jpg".to_owned(),
            width: 226,
            height: 226,
        },
    ];

    assert_eq!(
        Thumbnail::best_url(&thumbs),
        Some("https://example.com/large.jpg")
    );
}

#[tokio::test]
async fn ytm_client_rejects_empty_search_query() {
    let client = YtmClient::in_memory().expect("in-memory YtmClient should build");
    let err = client
        .search("   ", SearchTab::Songs)
        .await
        .expect_err("empty query should fail");
    assert!(matches!(err, YtmError::EmptyQuery));
}

/// Live end-to-end integration test against YouTube Music InnerTube (+ `yt-dlp` if installed).
/// Run explicitly via: `cargo test --test ytm_phase2 live_ -- --ignored --nocapture`
#[tokio::test]
#[ignore = "requires internet access (and yt-dlp in PATH for audio URL resolution)"]
async fn live_innertube_search_playlist_and_resolve() {
    let client = YtmClient::in_memory().expect("in-memory YtmClient should build");

    // 1. Search songs
    let songs = client
        .search("Daft Punk Instant Crush", SearchTab::Songs)
        .await
        .expect("song search should succeed");
    assert!(!songs.songs.is_empty(), "expected at least one song result");
    let first_song = &songs.songs[0];
    println!(
        "Song: [{}] {} — {} ({})",
        first_song.id,
        first_song.title,
        first_song.artist_display(),
        first_song.format_duration()
    );

    // 2. Search albums
    let albums = client
        .search("Random Access Memories", SearchTab::Albums)
        .await
        .expect("album search should succeed");
    assert!(
        !albums.albums.is_empty(),
        "expected at least one album result"
    );
    println!(
        "Album: [{}] {} — {}",
        albums.albums[0].id,
        albums.albums[0].title,
        albums.albums[0].artist_display()
    );

    // 3. Search playlists & fetch tracks
    let playlists = client
        .search("synthwave", SearchTab::Playlists)
        .await
        .expect("playlist search should succeed");
    assert!(
        !playlists.playlists.is_empty(),
        "expected at least one playlist result"
    );
    let first_pl = &playlists.playlists[0];
    let full_pl = client
        .get_playlist(&first_pl.id, 20)
        .await
        .expect("fetching playlist tracks should succeed");
    assert!(
        !full_pl.tracks.is_empty(),
        "expected playlist '{}' to contain tracks",
        full_pl.title
    );
    println!(
        "Playlist: [{}] {} ({} tracks loaded)",
        full_pl.id,
        full_pl.title,
        full_pl.tracks.len()
    );

    // 4. Stream URL resolution via yt-dlp (validates both missing-binary and live resolution)
    let resolver = StreamResolver::default();
    match resolver.resolve(&first_song.id).await {
        Ok(url) => {
            assert!(url.starts_with("http"));
            assert_eq!(
                resolver.get_cached(&first_song.id).as_deref(),
                Some(url.as_str())
            );
            println!("Resolved stream URL successfully ({} chars)", url.len());
        }
        Err(ResolveError::YtDlpNotFound { binary }) => {
            println!("Skipped live stream URL check: '{binary}' is not installed on PATH");
        }
        Err(other) => panic!("unexpected yt-dlp resolve failure: {other}"),
    }
}

#[test]
fn extract_visitor_data_parses_valid_token_and_ignores_noise() {
    let payload = r#")]}'
[["VISITOR_DATA","CgtlTnZuTG5BZ2M0TSiuutPZBjIKCgJERRIEEgAgVkgB"],{"short":"Cgt123"}]"#;
    assert_eq!(
        extract_visitor_data(payload).as_deref(),
        Some("CgtlTnZuTG5BZ2M0TSiuutPZBjIKCgJERRIEEgAgVkgB")
    );
    assert_eq!(extract_visitor_data("no token here"), None);
    assert_eq!(extract_visitor_data(r#"{"bad":"Cgt has spaces"}"#), None);
}

#[test]
fn select_best_direct_audio_formats_prefers_opus_and_highest_bitrate() {
    let formats = vec![
        serde_json::json!({
            "itag": 137,
            "mimeType": "video/mp4; codecs=\"avc1.640028\"",
            "bitrate": 2_000_000,
            "url": "https://rr1.googlevideo.com/video"
        }),
        serde_json::json!({
            "itag": 140,
            "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
            "averageBitrate": 129_000,
            "contentLength": "2048000",
            "url": "https://rr1.googlevideo.com/aac140"
        }),
        serde_json::json!({
            "itag": 251,
            "mimeType": "audio/webm; codecs=\"opus\"",
            "averageBitrate": 145_000,
            "contentLength": "2369241",
            "url": "https://rr1.googlevideo.com/opus251"
        }),
        serde_json::json!({
            "itag": 250,
            "mimeType": "audio/webm; codecs=\"opus\"",
            "averageBitrate": 70_000,
            "url": "https://rr1.googlevideo.com/opus250"
        }),
        serde_json::json!({
            "itag": 774,
            "mimeType": "audio/webm; codecs=\"opus\"",
            "averageBitrate": 256_000,
            "signatureCipher": "s=abc&url=https://rr1.googlevideo.com/ciphered"
        }),
    ];

    let ranked = select_best_direct_audio_formats(&formats);
    assert_eq!(ranked.len(), 3);
    assert_eq!(ranked[0].itag, 251);
    assert_eq!(ranked[0].ext, "webm");
    assert_eq!(ranked[0].content_length, Some(2_369_241));
    assert!(ranked[0].is_opus);
    assert_eq!(ranked[1].itag, 250);
    assert_eq!(ranked[2].itag, 140);
    assert_eq!(ranked[2].ext, "m4a");
    assert!(!ranked[2].is_opus);
}

#[tokio::test]
#[ignore = "live end-to-end StreamResolver native InnerTube fast path benchmark"]
async fn live_native_fast_path_resolve_source_benchmark() {
    use sona::ytm::models::TrackSource;

    let resolver = StreamResolver::default();
    resolver.warm_visitor_data().await;

    for vid in ["RKATeGQbfY8", "GnUBDp3NWj8", "MKGydIX_o0A"] {
        resolver.remove_cached_audio_file(vid);
        let src = TrackSource::YouTubeMusic {
            video_id: vid.to_owned(),
        };
        let t0 = std::time::Instant::now();
        let path = resolver
            .resolve_source(&src)
            .await
            .expect("native fast path must resolve and cache audio file");
        let ms = t0.elapsed().as_millis();
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        println!("[{vid}] cached={path} ({bytes} bytes) in {ms} ms");
        assert!(bytes > 100_000, "cached file too small: {bytes}");
    }
}

#[tokio::test]
#[ignore = "live benchmark comparing rustypipe native player() latency and HTTP status"]
async fn live_rustypipe_fast_audio_probe() {
    use rustypipe::client::ClientType;
    let client = YtmClient::in_memory().expect("init YtmClient");
    let http = reqwest::Client::builder()
        .local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
        .build()
        .expect("build reqwest client");

    for ctype in [ClientType::Tv, ClientType::Ios] {
        println!("=== RustyPipe ClientType::{ctype:?} ===");
        for vid in ["uN52zrlE534", "_WZ9R5PnLvE", "E8gmARGvPlI"] {
            let t0 = std::time::Instant::now();
            match client
                .resolve_fast_audio_stream_for_client(vid, ctype)
                .await
            {
                Ok(stream) => {
                    let resolve_ms = t0.elapsed().as_millis();
                    let t2 = std::time::Instant::now();
                    let ranged = http
                        .get(&stream.url)
                        .header(reqwest::header::USER_AGENT, &stream.user_agent)
                        .header(reqwest::header::RANGE, "bytes=0-1572863")
                        .send()
                        .await;
                    let ranged_status = ranged.as_ref().map(|r| r.status().as_u16()).unwrap_or(0);
                    let ranged_bytes = match ranged {
                        Ok(r) if r.status().is_success() => {
                            r.bytes().await.map(|b| b.len()).unwrap_or(0)
                        }
                        _ => 0,
                    };
                    let ranged_ms = t2.elapsed().as_millis();

                    println!(
                        "[{vid}] resolve={resolve_ms}ms ext={} size={}B | range1.5MB={ranged_status} ({ranged_bytes}B in {ranged_ms}ms)",
                        stream.ext, stream.size
                    );
                }
                Err(err) => {
                    println!(
                        "[{vid}] rustypipe ERR in {}ms: {err}",
                        t0.elapsed().as_millis()
                    );
                }
            }
        }
    }
}
