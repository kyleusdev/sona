use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use discord_rich_presence::{DiscordIpc, DiscordIpcClient, activity};

use crate::audio::commands::PlaybackState;
use crate::ytm::models::Track;

/// Official YTMDesktop Discord Rich Presence Application ID (from `ytmdesktop` reference).
pub const DISCORD_CLIENT_ID: &str = "1143202598460076053";

/// Small image asset keys hosted on the YTMDesktop Discord application.
pub const ASSET_PLAY_KEY: &str = "play-border";
pub const ASSET_PAUSE_KEY: &str = "pause-border";
pub const ASSET_FALLBACK_LOGO: &str = "ytmd-logo";

/// Clear Discord presence after remaining paused for 30 seconds (matching `ytmdesktop`).
const PAUSE_CLEAR_TIMEOUT: Duration = Duration::from_secs(30);
/// Minimum interval between presence updates to avoid Discord IPC rate-limits.
const UPDATE_DEBOUNCE: Duration = Duration::from_millis(900);

#[derive(Debug, Clone)]
pub struct PresenceSnapshot {
    pub track: Track,
    pub state: PlaybackState,
    pub position: Duration,
    pub duration: Option<Duration>,
}

#[derive(Debug)]
enum RpcCommand {
    SetEnabled(bool),
    Update(Option<Box<PresenceSnapshot>>),
    Shutdown,
}

/// Non-blocking handle to the resilient background Discord Rich Presence worker thread.
#[derive(Debug, Clone)]
pub struct DiscordRpcWorker {
    tx: Sender<RpcCommand>,
}

impl DiscordRpcWorker {
    pub fn spawn(initial_enabled: bool) -> Self {
        let (tx, rx) = mpsc::channel::<RpcCommand>();

        let _ = std::thread::Builder::new()
            .name("sona-discord-rpc".to_owned())
            .spawn(move || {
                run_rpc_worker(rx, initial_enabled);
            });

        Self { tx }
    }

    pub fn set_enabled(&self, enabled: bool) {
        let _ = self.tx.send(RpcCommand::SetEnabled(enabled));
    }

    pub fn update(&self, snapshot: Option<PresenceSnapshot>) {
        let _ = self.tx.send(RpcCommand::Update(snapshot.map(Box::new)));
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(RpcCommand::Shutdown);
    }
}

fn run_rpc_worker(rx: mpsc::Receiver<RpcCommand>, mut enabled: bool) {
    let mut client: Option<DiscordIpcClient> = None;
    let mut connected = false;
    let mut latest: Option<PresenceSnapshot> = None;
    let mut dirty = false;
    let mut last_sent = Instant::now() - UPDATE_DEBOUNCE;
    let mut paused_since: Option<Instant> = None;
    let mut next_reconnect_at = Instant::now();
    let mut reconnect_backoff_secs: u64 = 5;

    loop {
        let wait = if !enabled {
            Duration::from_secs(60)
        } else if dirty || paused_since.is_some() {
            Duration::from_millis(500)
        } else if !connected {
            Duration::from_secs(2)
        } else {
            Duration::from_secs(5)
        };

        match rx.recv_timeout(wait) {
            Ok(cmd) => {
                if !process_cmd(
                    cmd,
                    &mut enabled,
                    &mut client,
                    &mut connected,
                    &mut latest,
                    &mut dirty,
                    &mut paused_since,
                    &mut next_reconnect_at,
                    &mut reconnect_backoff_secs,
                ) {
                    break;
                }
                // Drain burst updates so rapid seeks coalesce into one Discord IPC write.
                while let Ok(more) = rx.try_recv() {
                    if !process_cmd(
                        more,
                        &mut enabled,
                        &mut client,
                        &mut connected,
                        &mut latest,
                        &mut dirty,
                        &mut paused_since,
                        &mut next_reconnect_at,
                        &mut reconnect_backoff_secs,
                    ) {
                        close_client(&mut client, &mut connected);
                        return;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        if !enabled {
            continue;
        }

        // Silent automatic reconnect when Discord isn't running yet.
        if !connected && Instant::now() >= next_reconnect_at {
            let mut ipc = DiscordIpcClient::new(DISCORD_CLIENT_ID);
            match ipc.connect() {
                Ok(()) => {
                    tracing::debug!("Connected to Discord Rich Presence IPC");
                    client = Some(ipc);
                    connected = true;
                    reconnect_backoff_secs = 5;
                    if latest.is_some() {
                        dirty = true;
                    }
                }
                Err(_) => {
                    next_reconnect_at =
                        Instant::now() + Duration::from_secs(reconnect_backoff_secs);
                    reconnect_backoff_secs = (reconnect_backoff_secs * 2).min(30);
                }
            }
        }

        if !connected {
            continue;
        }

        // Clear activity automatically after 30s of being paused.
        if let Some(since) = paused_since
            && since.elapsed() >= PAUSE_CLEAR_TIMEOUT
        {
            paused_since = None;
            dirty = false;
            if let Some(ipc) = client.as_mut()
                && ipc.clear_activity().is_err()
            {
                close_client(&mut client, &mut connected);
                next_reconnect_at = Instant::now() + Duration::from_secs(5);
            }
            continue;
        }

        if dirty && last_sent.elapsed() >= UPDATE_DEBOUNCE {
            dirty = false;
            last_sent = Instant::now();
            if let Some(ipc) = client.as_mut() {
                let res = match &latest {
                    Some(snap) if snap.state.is_active() => send_activity(ipc, snap),
                    _ => ipc.clear_activity(),
                };
                if res.is_err() {
                    tracing::debug!("Discord IPC disconnected; will reconnect silently");
                    close_client(&mut client, &mut connected);
                    next_reconnect_at = Instant::now() + Duration::from_secs(5);
                }
            }
        }
    }

    close_client(&mut client, &mut connected);
}

#[allow(clippy::too_many_arguments)]
fn process_cmd(
    cmd: RpcCommand,
    enabled: &mut bool,
    client: &mut Option<DiscordIpcClient>,
    connected: &mut bool,
    latest: &mut Option<PresenceSnapshot>,
    dirty: &mut bool,
    paused_since: &mut Option<Instant>,
    next_reconnect_at: &mut Instant,
    reconnect_backoff_secs: &mut u64,
) -> bool {
    match cmd {
        RpcCommand::SetEnabled(new_enabled) => {
            if *enabled == new_enabled {
                return true;
            }
            *enabled = new_enabled;
            if !new_enabled {
                close_client(client, connected);
                *paused_since = None;
                *dirty = false;
            } else {
                *reconnect_backoff_secs = 5;
                *next_reconnect_at = Instant::now();
                if latest.is_some() {
                    *dirty = true;
                }
            }
            true
        }
        RpcCommand::Update(snapshot) => {
            match &snapshot {
                Some(snap) if snap.state == PlaybackState::Paused => {
                    if paused_since.is_none() {
                        *paused_since = Some(Instant::now());
                    }
                }
                _ => {
                    *paused_since = None;
                }
            }
            *latest = snapshot.map(|b| *b);
            *dirty = true;
            true
        }
        RpcCommand::Shutdown => false,
    }
}

fn close_client(client: &mut Option<DiscordIpcClient>, connected: &mut bool) {
    if let Some(mut ipc) = client.take() {
        let _ = ipc.clear_activity();
        let _ = ipc.close();
    }
    *connected = false;
}

fn send_activity(
    ipc: &mut DiscordIpcClient,
    snap: &PresenceSnapshot,
) -> Result<(), discord_rich_presence::error::Error> {
    let title = clamp_discord_text(&snap.track.title, 128, 2);
    let artist = clamp_discord_text(&snap.track.artist_display(), 128, 2);
    let (details_url, button_label) = match snap.track.resolved_source() {
        crate::ytm::models::TrackSource::YouTubeMusic { video_id } => (
            Some(format!("https://music.youtube.com/watch?v={video_id}")),
            "Listen on YouTube Music",
        ),
        crate::ytm::models::TrackSource::SoundCloud { url } => (Some(url), "Listen on SoundCloud"),
        crate::ytm::models::TrackSource::LocalFile { .. } => (None, "Sona"),
    };

    let thumb = snap
        .track
        .best_thumbnail_url()
        .filter(|u| u.len() <= 256)
        .unwrap_or(ASSET_FALLBACK_LOGO);

    let (small_key, small_text) = if snap.state.is_playing() {
        (ASSET_PLAY_KEY, "Sona · Playing")
    } else {
        (ASSET_PAUSE_KEY, "Sona · Paused")
    };

    let album_text = snap
        .track
        .album
        .as_ref()
        .map(|a| clamp_discord_text(&a.name, 128, 2));
    let album_url = snap
        .track
        .album
        .as_ref()
        .map(|a| format!("https://music.youtube.com/browse/{}", a.id));

    let mut assets = activity::Assets::new()
        .large_image(thumb)
        .small_image(small_key)
        .small_text(small_text);

    if let Some(ref album_name) = album_text {
        assets = assets.large_text(album_name);
    }
    if let Some(ref url) = album_url {
        assets = assets.large_url(url);
    }

    let mut payload = activity::Activity::new()
        .activity_type(activity::ActivityType::Listening)
        .status_display_type(activity::StatusDisplayType::State)
        .details(&title)
        .state(&artist)
        .assets(assets);

    if let Some(ref url) = details_url {
        payload = payload
            .details_url(url)
            .buttons(vec![activity::Button::new(button_label, url)]);
    }

    if let Some(channel_id) = snap.track.primary_artist_id() {
        let state_url = format!("https://music.youtube.com/channel/{channel_id}");
        payload = payload.state_url(state_url);
    }

    if snap.state.is_playing()
        && let Ok(now_dur) = SystemTime::now().duration_since(UNIX_EPOCH)
    {
        let now_ms = now_dur.as_millis() as i64;
        let pos_ms = snap.position.as_millis() as i64;
        let start_ms = now_ms.saturating_sub(pos_ms);

        let mut ts = activity::Timestamps::new().start(start_ms);
        if let Some(total) = snap
            .duration
            .or_else(|| snap.track.duration_secs.map(Duration::from_secs))
        {
            let remaining_ms = total.saturating_sub(snap.position).as_millis() as i64;
            ts = ts.end(now_ms.saturating_add(remaining_ms));
        }
        payload = payload.timestamps(ts);
    }

    ipc.set_activity(payload)
}

/// Clamps and pads Discord RPC fields (`2..=128` chars), matching `ytmdesktop`'s `stringLimit`.
pub fn clamp_discord_text(input: &str, max_chars: usize, min_chars: usize) -> String {
    let char_count = input.chars().count();
    if char_count > max_chars {
        let truncated: String = input.chars().take(max_chars.saturating_sub(3)).collect();
        return format!("{}...", truncated.trim_end());
    }
    if char_count < min_chars {
        let mut padded = input.to_owned();
        while padded.chars().count() < min_chars {
            padded.push('\u{200B}');
        }
        return padded;
    }
    input.to_owned()
}
