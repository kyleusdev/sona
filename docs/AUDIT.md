# Sona — Phase 0 Repository Audit

**Audit date:** 2026-12-26  
**Package:** `sona` v0.1.0 (Rust Edition 2024, `rustc 1.101.0`, `cargo 1.101.0`)  
**Target platform:** Windows 10 / Windows 11 x64  
**Scope:** Complete static and runtime inspection prior to Phase 1+ product transformation. Zero application source files were modified during this audit.

---

## 1. Repository Inventory & Scale

| Area | Files | Lines of Code | Notes |
|---|---:|---:|---|
| `src/app/` | 6 | 3,597 | MVU `AppState`, `Message`, `update.rs` (1,993 LOC), `theme.rs` (860 LOC), `subscription.rs` |
| `src/ui/` | 14 | 3,795 | Frameless topbar, sidebar, player bar, lyrics, EQ modal, rooms modal, playlist modal/view, search, queue, settings, icons |
| `src/audio/` | 5 | 1,960 | Pure-Rust `SymphoniaCpalBackend` (`engine.rs` 1,300 LOC), 10-band RBJ biquad EQ (`eq.rs`), `QueueManager` (`queue.rs`), commands |
| `src/ytm/` | 6 | 1,693 | RustyPipe InnerTube client, auth (cookies + OAuth device flow), `yt-dlp` stream resolver, LRCLIB lyrics client/parser |
| `src/playlists/` | 3 | 830 | Unified playlist JSON store + YouTube Music / SoundCloud / Spotify embed importer & 4-way concurrent matcher |
| `src/integrations/` | 5 | 1,362 | Windows SMTC (`souvlaki`), Discord RPC (`discord-rich-presence`), System Tray (`tray-icon` + `muda`), WebSocket Rooms client |
| `src/storage/` | 3 | 530 | TOML `AppConfig` + two-tier RAM/disk `ImageCache` (including Gaussian-blurred backdrop cache) |
| `src/lib.rs`, `src/main.rs` | 2 | 231 | Crate root, Iced application bootstrap, CLI `probe` mode, view shell composition |
| `tests/` | 3 | 597 | Audio/queue tests, storage/icon/Discord tests, YTM/resolver tests |
| `rooms-server/` | 5 | 516 | Standalone TypeScript Cloudflare Worker + SQLite Durable Object (`ListeningRoom`) |
| `assets/` | 5 | — | `sona-logo.svg` + 4 static `Inter` TTF weights (~1.30 MB embedded via `include_bytes!`) |
| `ytmd ref/` | — | — | Read-only Electron/Vue reference repository (`ytmdesktop`); not linked or compiled into Sona |

**Total Rust source (`src/`):** 44 files, **13,998 lines**.

---

## 2. Current Dependency Versions (`Cargo.toml` & `Cargo.lock`)

Total locked crates in `Cargo.lock`: **705**.

| Crate | Declared | Resolved (`Cargo.lock`) | Role |
|---|---|---|---|
| `iced` | `0.14` (`tokio`, `image`, `svg`, `canvas`, `advanced`) | `0.14.0` | Native Elm/MVU GUI framework (`wgpu` + `tiny-skia`) |
| `tokio` | `1.55` | `1.55.0` | Multi-threaded async runtime |
| `futures` | `0.3` | `0.3.34` | Async stream & combinator utilities |
| `rustypipe` | `0.11` (`userdata`) | `0.11.4` | YouTube Music InnerTube API + user library/auth |
| `reqwest` | `0.13` (`native-tls`, `http2`, `charset`, `system-proxy`) | `0.13.5` (+ `0.12.28` transitive) | HTTP client (Windows SChannel) |
| `tokio-tungstenite` | `0.26` (`native-tls`) | `0.26.2` | Async WebSocket client for Listen Together |
| `stream-download` | `0.25` (`reqwest-native-tls`, `temp-storage`) | `0.25.2` | Seekable HTTP range streaming backed by temp files |
| `symphonia` | `0.6` (`opt-simd`, `mkv`, `isomp4`, `aac`, `ogg`, `vorbis`, `mp3`, `flac`, `pcm`, `wav`) | `0.6.1` | Pure-Rust demuxer & audio decoders |
| `symphonia-opus` | `0.1` | `0.1.3` | Pure-Rust RFC 6716 Opus decoder |
| `cpal` | `0.18` | `0.18.2` | Windows WASAPI audio output |
| `rtrb` | `0.4` | `0.4.1` | Lock-free SPSC ring buffer between decode thread & WASAPI callback |
| `image` | `0.25` (`jpeg`, `png`, `webp`, `ico`) | `0.25.10` | Off-thread cover art decoding, downscaling, and Gaussian blur |
| `lru` | `0.19` | `0.19.2` (+ `0.16.4` transitive) | Bounded in-memory LRU caches |
| `souvlaki` | `0.9` | `0.9.3` | Windows System Media Transport Controls (SMTC) |
| `discord-rich-presence` | `1.2` | `1.2.0` | Non-blocking Discord IPC Rich Presence |
| `tray-icon` / `muda` | `0.29` / `0.22` | `0.29.0` / `0.22.3` | Native Windows system tray icon & context menu |
| `raw-window-handle` | `0.6` | `0.6.2` | Extracting Win32 `HWND` for SMTC attachment |
| `serde` / `serde_json` / `toml` | `1.0` / `1.0` / `1.2` | `1.0.230` / `1.0.157` / `1.2.3` | Serialization & config/playlist persistence |
| `directories` | `6.0` | `6.0.0` | OS-native `%APPDATA%` / `%LOCALAPPDATA%` resolution |
| `anyhow` / `thiserror` | `1.0` / `2.0` | `1.0.105` / `2.0.24` (+ `1.0.69` transitive) | Error handling |
| `tracing` / `tracing-subscriber` | `0.1` / `0.3` | `0.1.45` / `0.3.24` | Structured logging |
| `rand` | `0.10` | `0.10.5` (+ `0.9.5` transitive) | Queue shuffle & randomness |

**Duplicate transitive crates observed:** `reqwest` (`0.12.28` + `0.13.5`), `rand` (`0.9.5` + `0.10.5`), `thiserror` (`1.0.69` + `2.0.24`), `lru` (`0.16.4` + `0.19.2`). Aligning `reqwest` or auditing feature sets later can modestly reduce binary size and compile time.

---

## 3. Existing Functionality & Reusable Modules

The prototype has already evolved well past an initial scaffold. The following modules are functional, tested, and directly reusable:

1. **Pure-Rust Audio Engine (`src/audio/engine.rs`, `src/audio/commands.rs`, `src/audio/eq.rs`, `src/audio/queue.rs`):**
   - Dedicated OS audio worker thread (`sona-audio-engine`) sleeping at 0% CPU when paused/stopped.
   - `AudioBackend` trait cleanly isolates `SymphoniaCpalBackend` from unit tests (`MockAudioBackend`).
   - `stream-download` + `Symphonia 0.6` + `symphonia-opus` + `cpal` WASAPI + lock-free `rtrb` SPSC ring buffer (~1.5s capacity) + linear stereo resampler (bypassed at 48 kHz -> 48 kHz).
   - Smooth per-frame gain slew (`GAIN_STEP = 0.004`), perceptual 50 dB logarithmic volume curve, and automatic WASAPI device error recovery.
   - Real-time 10-band RBJ peaking EQ (`TenBandEq`) running in `f64` Transposed Direct Form II inside the `cpal` callback with soft-clipping above `0.96`.
   - `AudioSource::LocalFile(PathBuf)` playback path already implemented in `engine.rs`.
   - Lossless shuffle/un-shuffle `QueueManager` with `MAX_HISTORY = 200`, 3s previous-restart threshold, and `Off`/`All`/`One` repeat.
2. **YouTube Music, `yt-dlp`, & LRCLIB (`src/ytm/`):**
   - `YtmClient` wrapping `rustypipe` with home feed, categorized search, playlist/album/artist detail fetching, and cookie + Google OAuth device login (`src/ytm/auth.rs`).
   - `StreamResolver` using `CREATE_NO_WINDOW = 0x0800_0000`, `--` argument separation (no shell invocation), 4-hour TTL cache, single-flight deduplication, 70% track prefetch, plus SoundCloud flat-playlist JSON & `scsearch1:` helpers.
   - `lyrics.rs` keyless LRCLIB `/api/get` + `/api/search` client with LRC parser (`[mm:ss.xx]`, `[mm:ss.xxx]`, multi-timestamp, `[offset:ms]`, title cleanup).
3. **Unified Multi-Platform Playlists (`src/playlists/`):**
   - `PlaylistStore` atomic JSON persistence to `%APPDATA%\Sona\playlists.json` with CRUD and `source_cache`.
   - `importer.rs` handling YouTube Music, SoundCloud, and Spotify public embed metadata with 4-way `Semaphore` bounded matching and live progress streaming.
4. **Windows Integrations (`src/integrations/`):**
   - `SmtcBridge` (`souvlaki`) attaching via Win32 `HWND`, syncing metadata/playback and receiving media key events.
   - `DiscordRpcWorker` on a dedicated background thread with debounced updates, 30s pause clear, and exponential reconnect backoff.
   - `TrayController` (`tray-icon` + `muda`) with procedural 4x4-supersampled Sona squircle RGBA icon.
   - `RoomsClient` (`tokio-tungstenite`) + `rooms-server/` Cloudflare Worker with SQLite Durable Object (`ListeningRoom`, Hibernation WebSocket API).
5. **GUI Shell & Caching (`src/ui/`, `src/storage/`, `src/app/`):**
   - Borderless window (`decorations: false`) with custom `42px` topbar, bundled static `Inter` fonts (4 weights), monochrome Lucide-style SVG icon catalog (`src/ui/icons.rs`), collapsible sidebar, bottom player bar, fullscreen blurred lyrics overlay, 10-band EQ modal with `Canvas` spline, Rooms drawer, and Playlist import modal.
   - Two-tier `ImageCache` (RAM LRU 64 + disk cache + blurred backdrop LRU 16) with off-thread `spawn_blocking` decoding & Gaussian blur.

---

## 4. Current Application Lifecycle, Data Flow & UI State Management

- **Bootstrap (`src/main.rs` -> `AppState::boot`):**
  1. Initializes `tracing` subscriber (stderr only; no file logging yet) and panic hook.
  2. Handles CLI `probe` mode if invoked with `probe` / `--probe`.
  3. Loads `%APPDATA%\Sona\config.toml` (`AppConfig::load_or_default`) and generates 32x32 RGBA window icon.
  4. Launches `iced::application(AppState::boot, update::update, view)` with 4 embedded Inter TTF fonts and `decorations: false`.
  5. `AppState::boot()` spawns `AudioEngineHandle`, initializes `YtmClient`, `StreamResolver`, `ImageCache`, `DiscordRpcWorker`, `SmtcBridge`, `TrayController`, `RoomsClient`, loads `PlaylistStore`, and dispatches parallel async `Task`s for Home feed, Auth session restore, and `yt-dlp --version` probe.
- **Event/Subscription Loop (`src/app/subscription.rs`):**
  - Streams async events from `AudioEventSlot`, `SmtcEventSlot`, `TrayEventSlot`, `RoomsEventSlot`, plus Iced `window::{open_events, resize_events, close_requests}` and keyboard shortcuts (`Ctrl+F`, `Escape`, `Space`, `Left`/`Right`, `Up`/`Down`, `M`).
- **State Transitions (`src/app/update.rs`):**
  - Pure Elm/MVU `update(&mut AppState, Message) -> Task<Message>`. Currently concentrated in one 1,993-line file.
  - All network I/O, image decoding/blurring, `yt-dlp` subprocesses, and config/playlist writes run off the GUI thread via `Task::perform`, `Task::run`, or `tokio::task::spawn_blocking`.

---

## 5. Audit Findings — Compliance Gaps, Bottlenecks & Risks

### 5.1 Violations of Master Specification Absolute Restrictions
| # | Finding | Location | Severity |
|---|---|---|---|
| 1 | Production `.unwrap()` in `view()` (`layers.pop().unwrap()`) | `src/main.rs:219` | **High** (violates Restriction #8) |
| 2 | Unbounded `mpsc::unbounded_channel()` used in 4 subsystems (`rooms`, `smtc`, `tray`, `importer`) | `src/integrations/{rooms,smtc,tray}.rs`, `src/playlists/importer.rs` | **High** (violates Restriction #16) |
| 3 | Unbounded in-memory `lyrics_cache: HashMap<String, LyricsData>` with no LRU eviction | `src/app/state.rs:377` | **High** (violates Restriction #16) |
| 4 | Unbounded `StreamResolver.cache: HashMap<String, CachedStream>` (TTL-pruned only on insert, no max cap) | `src/ytm/resolver.rs:101` | **Medium** (violates Restriction #16) |
| 5 | Detached `tokio::spawn` tasks without cancellation tokens in playlist importer and stream prefetcher | `src/playlists/importer.rs:86`, `src/ytm/resolver.rs:386` | **Medium** (violates Restriction #15) |
| 6 | Destructive/silent config path switch: switched directly to `%APPDATA%\Sona` without migrating legacy `%APPDATA%\ytmd\ytmd\config\config.toml` | `src/storage/config.rs` | **High** (violates Restriction #17 & Phase 1) |

### 5.2 Functional & Architectural Gaps vs Master Specification
1. **Branding & Config Migration (Phase 1 / Phase 10):**
   - Missing legacy YTMD config detection, validation, atomic conversion, verification, and migration report.
   - Missing `%APPDATA%\Sona\{cache/{artwork,blurred,audio,lyrics,metadata}, logs/, data/{history.json,queue.json}}` layout and file logging.
   - Missing typed `schema_version`, `[appearance]`, `[equalizer]`, and `rooms.drift_threshold_ms` / `playback.crossfade_ms` fields in `config.toml`.
   - Missing About panel in Settings; `rooms-server` still carries `ytmd-rooms-server` naming.
2. **Design System & GUI Redesign (Phase 2 / Phase 3):**
   - `theme.rs` diverges from the Master Spec palette (currently uses `#E11D48` crimson accent instead of `#E4E4E7` monochrome accent; `#8A8F98`/`#6B7280` text instead of `#A1A1AA`/`#71717A`; scattered `Color::from_rgba(...)` literals in `theme.rs`, `lyrics_view.rs`, `eq_modal.rs`).
   - Sidebar lacks a dedicated `Listen Together` nav item; Player bar lacks a dedicated `Fullscreen` button independent of Lyrics.
   - Native borderless window lacks edge/corner resize hit-testing or Win32 snap ergonomics verification on frameless windows.
3. **Fullscreen Lyrics (Phase 4):**
   - `LyricLine` stores `Duration` instead of `timestamp_ms: u64`; no disk cache under `%APPDATA%\Sona\cache\lyrics\`.
   - Auto-scroll uses `snap_to(idx / (len - 1))` without manual-scroll detection or an "Auto-scroll paused / Resume" indicator.
4. **Equalizer & DSP (Phase 5):**
   - Coefficient updates in `cpal` callback swap instantaneously on `eq_generation` rather than ramping smoothly across frames (risk of subtle zipper/click artifacts on rapid drags).
   - `eq_modal.rs` Canvas draws a passive spline behind sliders rather than interactive draggable control points with logarithmic frequency axis markers.
5. **Multi-Source & Local Files (Phase 6):**
   - `AudioSource::LocalFile` plays files in `engine.rs`, but there is no local file picker/scanner, no local tag/artwork extraction, no local library view, and no graceful unavailable-file UI state.
6. **Playlist Import & Sync (Phase 7):**
   - No cancellation button for active imports/syncs.
   - No configurable Spotify matching confidence threshold, no unresolved-tracks summary/panel, no `created_at` or `sync_status` enum on `SyncedPlaylist`, and `id` uses a custom timestamp string rather than RFC 4122 UUID v4.
7. **Listen Together Backend & Client (Phases 8 & 9):**
   - Protocol is unversioned flat JSON rather than the versioned envelope `{ version: 1, id, type, timestamp, payload }` with full event set (`CREATE_ROOM`, `JOIN_ROOM`, `LEAVE_ROOM`, `SYNC_REQUEST`, `REQUEST_HOST`, `ROOM_CLOSED`, `PARTICIPANT_LIST`, `PLAYBACK_SYNC`, `HOST_CHANGED`, etc.).
   - `rooms-server` is a single 434-line `src/index.ts` instead of modular `index.ts`, `room.ts`, `protocol.ts`, `validation.ts`, `synchronization.ts`, and lacks Durable Object alarm-based room expiration/cleanup and revision numbering.
   - Rust client uses single-sample Ping/Pong offset (needs multi-sample rolling median/EMA clock estimator, drift correction cooldown to prevent seek loops, configurable threshold, exponential reconnect, and shared queue UI inside the Room panel).
8. **Windows Integrations & Performance (Phases 10 & 11):**
   - No global OS-level Windows hotkeys (only in-app Iced shortcuts).
   - `src/app/update.rs` (1,993 LOC) is becoming monolithic and should be split cleanly by domain.
   - Progress ticks run at 4 Hz (`250ms`) triggering full Iced `view()` rebuilds; keep `view()` lightweight and avoid unnecessary clones/allocations per tick.

### 5.3 Migration Risks
- **Legacy YTMD Config Loss:** Users upgrading from `ytmd` have config under `%APPDATA%\ytmd\ytmd\config\config.toml` (`directories::ProjectDirs::from("com", "ytmd", "ytmd")`) and RustyPipe cookies under `%LOCALAPPDATA%\ytmd\ytmd\cache\rustypipe`. Migration must read & preserve both without deleting legacy folders until verified.
- **`config.toml` Schema Evolution:** Moving EQ fields from `[playback]` into `[equalizer]` must retain backwards-compatible deserialization aliases/fallbacks so existing Sona `config.toml` files do not reset user EQ settings.
- **Protocol Cutover (`rooms-server`):** Switching from flat JSON to the versioned v1 envelope breaks older room clients; both `rooms-server` and `src/rooms/` must be updated together and documented in `docs/PROTOCOL.md`.
- **Audio Callback Real-Time Safety:** Adding parameter smoothing to `TenBandEq` must remain strictly allocation-free and lock-free inside `cpal`'s real-time audio callback.
