use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use discord_rich_presence::{DiscordIpc, DiscordIpcClient, activity};

use crate::audio::commands::PlaybackState;
use crate::ytm::models::Track;

/// Public Sona Discord Rich Presence Application ID (safe for public repositories; no secret needed).
pub const DISCORD_CLIENT_ID: &str = "1586511623386833108";

/// Optional fallback artwork key if a track has no external thumbnail URL.
pub const ASSET_FALLBACK_LOGO: &str = "sona-logo";

/// Open-source author profile link exposed in Discord Rich Presence.
pub const AUTHOR_PROFILE_URL: &str = "https://github.com/kyleusdev";

/// Label for the secondary Discord Rich Presence button (Discord limit: 1..=32 chars).
pub const AUTHOR_BUTTON_LABEL: &str = "Get Sona · by Kyleus";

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

#[derive(Debug, Clone)]
struct StampedSnapshot {
    snapshot: PresenceSnapshot,
    captured_at: Instant,
}

#[derive(Debug)]
enum RpcCommand {
    SetEnabled(bool),
    Update(Option<Box<StampedSnapshot>>),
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
        let stamped = snapshot.map(|snapshot| {
            Box::new(StampedSnapshot {
                snapshot,
                captured_at: Instant::now(),
            })
        });
        let _ = self.tx.send(RpcCommand::Update(stamped));
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(RpcCommand::Shutdown);
    }
}

fn run_rpc_worker(rx: mpsc::Receiver<RpcCommand>, mut enabled: bool) {
    let mut client: Option<DiscordIpcClient> = None;
    let mut connected = false;
    let mut latest: Option<StampedSnapshot> = None;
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
                    Some(stamped) if stamped.snapshot.state.is_active() => {
                        send_activity(ipc, stamped)
                    }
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
    latest: &mut Option<StampedSnapshot>,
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
        RpcCommand::Update(stamped) => {
            match &stamped {
                Some(s) if s.snapshot.state == PlaybackState::Paused => {
                    if paused_since.is_none() {
                        *paused_since = Some(Instant::now());
                    }
                }
                _ => {
                    *paused_since = None;
                }
            }
            *latest = stamped.map(|b| *b);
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

/// Builds the ordered `(label, url)` buttons (max 2, matching Discord RPC limits) for a track
/// source: an optional primary listening link plus the Sona open-source author link.
pub fn build_activity_buttons(
    source: &crate::ytm::models::TrackSource,
) -> Vec<(&'static str, String)> {
    let mut buttons = Vec::with_capacity(2);
    match source {
        crate::ytm::models::TrackSource::YouTubeMusic { video_id } => {
            buttons.push((
                "Listen on YouTube Music",
                format!("https://music.youtube.com/watch?v={video_id}"),
            ));
        }
        crate::ytm::models::TrackSource::SoundCloud { url } => {
            buttons.push(("Listen on SoundCloud", url.clone()));
        }
        crate::ytm::models::TrackSource::LocalFile { .. } => {}
    }
    buttons.push((AUTHOR_BUTTON_LABEL, AUTHOR_PROFILE_URL.to_owned()));
    buttons
}

fn send_activity(
    ipc: &mut DiscordIpcClient,
    stamped: &StampedSnapshot,
) -> Result<(), discord_rich_presence::error::Error> {
    let snap = &stamped.snapshot;
    let title = clamp_discord_text(&snap.track.title, 128, 2);
    let artist = clamp_discord_text(&snap.track.artist_display(), 128, 2);
    let source = snap.track.resolved_source();
    let is_valid_discord_url =
        |u: &str| u.len() <= 256 && (u.starts_with("https://") || u.starts_with("http://"));
    let is_ytm = matches!(source, crate::ytm::models::TrackSource::YouTubeMusic { .. });
    let details_url = match &source {
        crate::ytm::models::TrackSource::YouTubeMusic { video_id }
            if !video_id.trim().is_empty() =>
        {
            Some(format!("https://music.youtube.com/watch?v={video_id}"))
        }
        crate::ytm::models::TrackSource::SoundCloud { url } => Some(url.clone()),
        _ => None,
    }
    .filter(|u| is_valid_discord_url(u));
    let button_specs: Vec<(&'static str, String)> = build_activity_buttons(&source)
        .into_iter()
        .filter(|(_, u)| is_valid_discord_url(u))
        .collect();

    let thumb = snap
        .track
        .best_thumbnail_url()
        .filter(|u| is_valid_discord_url(u))
        .unwrap_or(ASSET_FALLBACK_LOGO);

    let album_text = snap
        .track
        .album
        .as_ref()
        .map(|a| clamp_discord_text(&a.name, 128, 2))
        .unwrap_or_else(|| {
            if snap.state.is_playing() {
                "Sona · Playing".to_owned()
            } else {
                "Sona · Paused".to_owned()
            }
        });
    let album_url = if is_ytm {
        snap.track
            .album
            .as_ref()
            .map(|a| a.id.trim())
            .filter(|id| !id.is_empty())
            .map(|id| format!("https://music.youtube.com/browse/{id}"))
            .filter(|u| is_valid_discord_url(u))
    } else {
        None
    };

    let mut assets = activity::Assets::new()
        .large_image(thumb)
        .large_text(&album_text);

    if let Some(ref url) = album_url {
        assets = assets.large_url(url);
    }

    let buttons: Vec<activity::Button<'_>> = button_specs
        .iter()
        .map(|(label, url)| activity::Button::new(*label, url.as_str()))
        .collect();

    let mut payload = activity::Activity::new()
        .activity_type(activity::ActivityType::Listening)
        .status_display_type(activity::StatusDisplayType::Name)
        .details(&title)
        .state(&artist)
        .assets(assets)
        .buttons(buttons);

    if let Some(ref url) = details_url {
        payload = payload.details_url(url);
    }

    if is_ytm
        && let Some(channel_id) = snap
            .track
            .primary_artist_id()
            .map(str::trim)
            .filter(|id| !id.is_empty())
    {
        let state_url = format!("https://music.youtube.com/channel/{channel_id}");
        if is_valid_discord_url(&state_url) {
            payload = payload.state_url(state_url);
        }
    }

    if snap.state.is_playing()
        && let Ok(now_dur) = SystemTime::now().duration_since(UNIX_EPOCH)
    {
        // Compensate for worker debounce / reconnect delay so Discord's timeline stays accurate.
        let total = snap
            .duration
            .or_else(|| snap.track.duration_secs.map(Duration::from_secs));
        let raw_pos = snap.position.saturating_add(stamped.captured_at.elapsed());
        let clamped_pos = match total {
            Some(dur) => raw_pos.min(dur),
            None => raw_pos,
        };
        let now_ms = now_dur.as_millis() as i64;
        let pos_ms = clamped_pos.as_millis() as i64;
        let start_ms = now_ms.saturating_sub(pos_ms);

        let mut ts = activity::Timestamps::new().start(start_ms);
        if let Some(total) = total {
            let remaining_ms = total.saturating_sub(clamped_pos).as_millis() as i64;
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
