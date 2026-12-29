# Sona — Target System Architecture

This document defines the target architecture for transforming the existing Rust/Iced codebase into **Sona**, preserving all working subsystems while resolving the structural, reliability, and UX gaps identified in `docs/AUDIT.md`.

---

## 1. Architectural Principles

1. **Pure Native Rust + Iced MVU:** Zero WebView, zero Chromium, zero Electron, zero HTML UI. All rendering is native `iced 0.14` (`wgpu` / `tiny-skia`) with bundled `Inter` fonts and centralized monochrome SVG icons.
2. **Strict Thread & Isolation Boundaries:**
   - **GUI Thread (Iced):** Pure view rendering and fast synchronous state updates only. Never performs disk I/O, HTTP calls, image decoding/blurring, or subprocess execution.
   - **Tokio Async Pool:** InnerTube (`rustypipe`), LRCLIB, Spotify public metadata, `yt-dlp` subprocesses (`CREATE_NO_WINDOW`), WebSocket room sessions, bounded disk/image cache workers, and atomic persistence.
   - **Dedicated Audio Thread (`sona-audio-engine`):** Demuxing (`symphonia`), decoding (`symphonia` + `symphonia-opus`), resampling, and `rtrb` ring-buffer feeding. Blocks on `cmd_rx` when paused/stopped (0% idle CPU).
   - **Real-Time WASAPI Callback (`cpal`):** Lock-free `rtrb` reads, smooth 10-band biquad EQ with parameter ramping, smooth gain slew, zero heap allocations, zero locks.
   - **Dedicated Integration Thread (`sona-discord-rpc`):** Isolated Discord IPC with silent reconnects so RPC failures never stall playback or UI.
3. **Bounded Everything:** Every channel (`mpsc::channel(cap)`), every cache (`LruCache` with hard entry cap + TTL where appropriate), and every background task (cancellable via `CancellationToken` / `AbortHandle`). Zero `.unwrap()` in production code.

---

## 2. Module Architecture (Evolutionary Plan)

Rather than discarding working files, existing modules evolve into clean domain boundaries:

```text
sona/
├── Cargo.toml / Cargo.lock
├── assets/
│   ├── fonts/               # Bundled static Inter (Regular, Medium, SemiBold, Bold)
│   ├── sona-logo.svg        # Monochrome Sona 4-point star emblem (vector)
│   ├── sona-logo.png        # Transparent white Sona emblem (tray / window icon source)
│   ├── sona-icon.png        # 512x512 obsidian squircle app icon (README / branding)
│   └── sona.ico             # Multi-resolution Windows executable icon (16..256px)
├── docs/
│   ├── AUDIT.md             # Phase 0 repository audit
│   ├── ARCHITECTURE.md      # Target architecture (this document)
│   ├── ROADMAP.md           # 12-phase incremental execution plan
│   ├── PERFORMANCE_BASELINE.md # Real measured baseline metrics
│   ├── PROTOCOL.md          # Listen Together v1 envelope specification (Phase 8/9)
│   ├── CONFIGURATION.md     # Config schema, migration & storage layout (Phase 1/10)
│   └── BUILD.md             # Windows x64 build, test & release guide (Phase 12)
├── src/
│   ├── main.rs              # Window settings, fonts, tracing/file log init, Iced shell
│   ├── lib.rs               # Public module exports
│   ├── app/
│   │   ├── mod.rs
│   │   ├── state.rs         # Root AppState + domain sub-states
│   │   ├── message.rs       # Typed Elm/MVU Message enum
│   │   ├── subscription.rs  # Bounded event streams, hotkeys, window events
│   │   ├── theme.rs         # Centralized Quiet Precision tokens (zero scattered literals)
│   │   └── update/          # Split from 1,993-LOC update.rs by domain (playback, search,
│   │                        # playlists, lyrics, eq, rooms, settings, window)
│   ├── audio/
│   │   ├── commands.rs      # AudioCommand / AudioEvent / AudioSource (HttpUrl, LocalFile, Memory)
│   │   ├── engine.rs        # AudioBackend trait + SymphoniaCpalBackend (WASAPI + rtrb)
│   │   ├── eq.rs            # 10-band RBJ biquad bank with smooth coefficient/gain ramping
│   │   └── queue.rs         # QueueManager (lossless shuffle, bounded history, repeat)
│   ├── ytm/
│   │   ├── models.rs        # Unified Track + TrackSource (YouTubeMusic, SoundCloud, LocalFile)
│   │   ├── client.rs        # RustyPipe InnerTube client
│   │   ├── auth.rs          # Browser cookies & OAuth device login
│   │   ├── resolver.rs      # Bounded TTL StreamResolver + yt-dlp (CREATE_NO_WINDOW)
│   │   ├── local.rs         # Local audio file scanner, metadata/cover reader (Phase 6)
│   │   └── lyrics.rs        # LRCLIB client, LRC parser (timestamp_ms), bounded disk+RAM cache
│   ├── playlists/
│   │   ├── store.rs         # Atomic %APPDATA%\Sona\playlists.json + SyncedPlaylist model
│   │   ├── importer.rs      # YTM / SoundCloud / Spotify public embed + cancellable 4x matcher
│   │   └── mod.rs
│   ├── rooms/               # Evolved from src/integrations/rooms.rs (Phase 9)
│   │   ├── protocol.rs      # Versioned v1 envelope + all client/server message schemas
│   │   ├── clock.rs         # Multi-sample smoothed Ping/Pong clock-offset estimator
│   │   ├── synchronization.rs # Authoritative state projection + drift cooldown engine
│   │   └── client.rs        # Reconnecting tokio-tungstenite WebSocket client (bounded channels)
│   ├── integrations/
│   │   ├── smtc.rs          # Windows SMTC via souvlaki (bounded channel)
│   │   ├── tray.rs          # Windows Tray + Sona RGBA icon (bounded channel)
│   │   ├── discord_rpc.rs   # Non-blocking Discord RPC worker
│   │   └── hotkeys.rs       # Configurable Windows shortcuts / global hotkey hooks (Phase 10)
│   ├── storage/
│   │   ├── config.rs        # Versioned typed AppConfig ([general], [appearance], [equalizer],
│   │   │                    # [playback], [integrations], [rooms], [window])
│   │   ├── migration.rs     # Non-destructive legacy YTMD -> Sona migrator + report (Phase 1)
│   │   └── image_cache.rs   # Bounded RAM LRU + disk cache for artwork & blurred backdrops
│   └── ui/
│       ├── icons.rs         # Centralized 1.5px Lucide-style monochrome SVG catalog
│       ├── topbar.rs        # 42px borderless titlebar (logo, search pill, room pill, win controls)
│       ├── sidebar.rs       # 220px/64px rail (Home, Search, Library, Playlists, Listen Together, Settings)
│       ├── player_bar.rs    # Persistent bottom transport bar (with Fullscreen, Lyrics, EQ, Queue)
│       ├── lyrics_view.rs   # Fullscreen player + blurred backdrop + synced lyrics + auto-scroll resume
│       ├── eq_modal.rs      # Floating 10-band EQ modal + interactive logarithmic Canvas curve
│       ├── rooms_view.rs    # Compact Listen Together floating panel (create/join/members/queue/chat)
│       ├── playlist_modal.rs# External URL auto-detect + Local playlist creation + cancelable progress
│       ├── playlist_view.rs # Unified detail view (YTM/SC/SP/Local + Sync status + unresolved report)
│       ├── search_view.rs   # Multi-tab search results
│       ├── queue_view.rs    # Queue & history view
│       ├── settings_view.rs # Settings + About + migration/cache/hotkey controls
│       └── components.rs    # Home, Library, shared cards, rows, badges, toasts
└── rooms-server/            # Cloudflare Workers + SQLite Durable Objects (Phase 8)
    ├── wrangler.toml
    ├── package.json
    ├── tsconfig.json
    └── src/
        ├── index.ts         # Worker router (POST /api/rooms, GET /ws/:code, /health)
        ├── room.ts          # ListeningRoom Durable Object (Hibernation WebSocket API + Alarms)
        ├── protocol.ts      # Versioned v1 envelope types matching Rust src/rooms/protocol.rs
        ├── validation.ts    # Strict payload & room-code validation + permission enforcement
        └── synchronization.ts # Authoritative clock/position projection & revision helpers
```

---

## 3. Data Flow & Concurrency Model

```text
  [User Input / Keyboard / SMTC / Tray / Room WS]
                        │ (bounded channels & Iced events)
                        ▼
               [Iced update(state, msg)]
                  │                 │
         (state mutation)     (async Task / bounded cmd)
                  │                 ├──► [AudioEngine Thread] ──► rtrb ──► [WASAPI + TenBandEq]
                  ▼                 ├──► [Tokio Workers: RustyPipe / yt-dlp / LRCLIB / Spotify]
          [Iced view(state)]        ├──► [ImageCache: L1 LRU / L2 Disk / spawn_blocking blur]
                  │                 ├──► [Rooms WS Task] ◄──► [Cloudflare Durable Object]
                  ▼                 └──► [Atomic Persistence: config.toml / playlists.json]
         [Native GPU / CPU Frame]
```

### Bounded Resource Policy
| Resource | Current | Target Bound |
|---|---|---|
| `AudioCommand` / `AudioEvent` channels | `64` / `128` | Keep `64` / `128` (bounded) |
| `SmtcAction` / `TrayAction` channels | Unbounded | Bounded `64` (`try_send`) |
| `RoomEvent` / `RoomClientMessage` channels | Unbounded | Bounded `128` / `64` |
| `ImportEvent` progress channel | Unbounded | Bounded `64` |
| `ImageCache` L1 artwork / blurred LRU | `64` / `16` | Keep `64` / `16` + disk cache cap |
| `LyricsCache` (RAM + disk) | Unbounded `HashMap` | RAM LRU `64` + `%APPDATA%\Sona\cache\lyrics\` |
| `StreamResolver` URL cache | Unbounded `HashMap` (4h TTL) | Hard cap `256` entries + 4h TTL |
| `QueueManager.history` | `200` | Keep `200` |
| Spotify matcher concurrency | `Semaphore(4)` | Keep `Semaphore(4)` + `CancellationToken` |

---

## 4. Storage Layout (`%APPDATA%\Sona`)

```text
%APPDATA%\Sona\
├── config.toml           # Versioned typed configuration (atomic write)
├── playlists.json        # Unified YTM / SoundCloud / Spotify / Local playlists (atomic write)
├── cache\
│   ├── artwork\          # Compressed cover art bytes (FNV-1a keyed)
│   ├── blurred\          # Optional precomputed blurred thumbnails or RAM-only bounded LRU
│   ├── audio\            # Temporary stream-download cache
│   ├── lyrics\           # Cached LRCLIB responses by track ID
│   └── metadata\         # RustyPipe storage & bounded yt-dlp metadata cache
├── logs\
│   └── sona.log          # Rotating/bounded application log
└── data\
    ├── history.json      # Optional persisted playback history
    └── queue.json        # Optional persisted queue state for "continue where left off"
```

Legacy migration reads `%APPDATA%\ytmd\ytmd\config\config.toml` and `%LOCALAPPDATA%\ytmd\ytmd\cache\rustypipe` read-only, validates and converts into `%APPDATA%\Sona\`, verifies on disk, writes a migration summary, and leaves legacy files untouched.

---

## 5. Design Language — Quiet Precision (Master Spec Tokens)

| Token | Hex | Usage |
|---|---|---|
| `BG_BASE` | `#09090B` | Main application canvas |
| `SURFACE_1` | `#0E0E11` | Topbar, sidebar, persistent player bar |
| `SURFACE_2` | `#131317` | Cards, inputs, floating drawers/modals |
| `SURFACE_3` | `#19191F` | Hover surfaces, active nav pills, elevated controls |
| `BORDER` | `#22222A` | Hairline dividers, card borders, input borders |
| `BORDER_HOVER` | `#30303A` | Hover & focus borders |
| `TEXT_PRIMARY` | `#F4F4F5` | Titles, active labels, track titles |
| `TEXT_SECONDARY` | `#A1A1AA` | Artists, descriptions, inactive labels |
| `TEXT_MUTED` | `#71717A` | Timestamps, badges, placeholders |
| `ACCENT` | `#E4E4E7` | High-contrast monochrome accent & primary actions |
| `SUCCESS` | `#4ADE80` | Connected / synced / verified pills |
| `WARNING` | `#FBBF24` | Missing `yt-dlp` / degraded sync / partial match |
| `ERROR` | `#F87171` | Errors & Close hover state |
