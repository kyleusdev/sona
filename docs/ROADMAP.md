# Sona — Engineering Roadmap (12-Phase Execution Plan)

Each phase ends with formatting (`cargo fmt --all -- --check`), `cargo check`, relevant unit/integration tests, TypeScript checks when `rooms-server/` changes, documentation updates, a factual summary + limitations report, and an explicit **STOP** for approval.

---

## Phase 0 — Repository Audit *(Current Phase)*
- Inspect entire codebase, dependencies, audio pipeline, UI state, integrations, and reference sources without modifying application code.
- Measure real release build baseline (binary size, cold startup, idle RAM, idle CPU).
- Deliver `docs/AUDIT.md`, `docs/ARCHITECTURE.md`, `docs/ROADMAP.md`, and `docs/PERFORMANCE_BASELINE.md`.

## Phase 1 — Branding & Configuration Migration
- Complete Sona rebranding across every remaining user-facing string, Settings **About** section, logs, and `rooms-server` metadata.
- Establish `%APPDATA%\Sona` directory hierarchy (`config.toml`, `playlists.json`, `cache/{artwork,blurred,audio,lyrics,metadata}`, `logs/`, `data/{history.json,queue.json}`).
- Implement non-destructive legacy YTMD -> Sona configuration & RustyPipe cookie migrator (`src/storage/migration.rs`): deserialize legacy config -> validate -> convert -> atomic write -> verify -> generate migration report while keeping legacy data intact.
- Remove the single production `.unwrap()` in `src/main.rs:219`.
- Create `docs/CONFIGURATION.md`.

## Phase 2 — Complete GUI Redesign (Quiet Precision Tokens)
- Align `src/app/theme.rs` strictly with the Master Spec Quiet Precision color tokens (`#09090B`, `#0E0E11`, `#131317`, `#19191F`, `#22222A`, `#30303A`, `#F4F4F5`, `#A1A1AA`, `#71717A`, `#E4E4E7`, `#4ADE80`, `#FBBF24`, `#F87171`) and eliminate all inline color literals across `src/ui/`.
- Add dedicated `Listen Together` sidebar navigation item and dedicated `Fullscreen` button in `player_bar.rs`.
- Polish artwork-rich cards, compact modals, and empty/loading/error states across Home, Search, Library, Playlists, Queue, and Settings.

## Phase 3 — Native Window Behavior
- Harden frameless (`decorations: false`) Windows 10/11 window ergonomics: reliable native drag + double-click maximize without button interference, edge/corner `window::drag_resize` handles when windowed, accurate maximize/restore icon state, and clean window geometry persistence across restarts.

## Phase 4 — Fullscreen Player & Synchronized Lyrics
- Upgrade `LyricLine` to `timestamp_ms: u64`, add bounded RAM LRU (`64`) + disk cache (`%APPDATA%\Sona\cache\lyrics\`).
- Implement manual-scroll detection with auto-scroll pause and a subtle "Resume auto-scroll" pill in `lyrics_view.rs`.
- Ensure blurred backdrop pipeline caches cleanly and never recalculates blur for unchanged artwork.

## Phase 5 — Ten-Band Equalizer & Smooth Real-Time DSP
- Add click-free per-frame coefficient/gain ramping inside `TenBandEq` (zero allocations, zero locks in `cpal` callback).
- Upgrade `eq_modal.rs` `Canvas` to draw logarithmic frequency axis markers, gain axis, center line, smooth frequency response curve, and **interactive draggable control points**.
- Persist EQ under typed `[equalizer]` section in `config.toml` (with backwards-compatible fallback from `[playback]`).

## Phase 6 — Multi-Source Music Architecture & Local Files
- Add local audio file support (`src/ytm/local.rs`): file/folder picker or path importer, native metadata/duration probing via Symphonia, artwork extraction where available, stable local IDs, local library section, and graceful handling of moved/deleted files.
- Enforce bounded capacity cap (`256` entries + 4h TTL) on `StreamResolver` and cancellation-safe prefetching.

## Phase 7 — Playlist Import & Synchronization Enhancements
- Add RFC 4122 UUID v4 playlist IDs, `created_at`, `sync_status`, configurable Spotify matching confidence threshold, unresolved-track reporting in `playlist_view.rs`, and a Cancel button for active imports/syncs using cancellation tokens.
- Replace unbounded `ImportEvent` channel with a bounded channel.

## Phase 8 — Listen Together Backend (Cloudflare Workers + Durable Objects)
- Refactor `rooms-server/` into modular TypeScript files (`index.ts`, `room.ts`, `protocol.ts`, `validation.ts`, `synchronization.ts`) branded for Sona.
- Implement versioned v1 envelope protocol (`{ version: 1, id, type, timestamp, payload }`), full command/event set, server-side host/guest permission enforcement, revision counter, host transfer, `CLOSE_ROOM`, and Durable Object `alarm()` empty-room cleanup/expiration.
- Verify with `npx tsc --noEmit`.

## Phase 9 — Listen Together Client & Synchronization
- Refactor `src/integrations/rooms.rs` into `src/rooms/{protocol,clock,synchronization,client}.rs` with bounded channels (`mpsc::channel`), automatic reconnection backoff, multi-sample smoothed Ping/Pong clock estimation, configurable `drift_threshold_ms` (default 1500 ms), drift correction cooldown to prevent seek loops, and shared queue management in `rooms_view.rs`.
- Document exact wire schema in `docs/PROTOCOL.md`.

## Phase 10 — Windows Integrations
- Convert SMTC and Tray channels to bounded channels.
- Add configurable global/in-app shortcut management (`src/integrations/hotkeys.rs`) with conflict-safe registration.
- Ensure every subprocess uses `CREATE_NO_WINDOW`, explicit argv, timeout, and cancellation.

## Phase 11 — Reliability, Caching & Performance
- Split monolithic `src/app/update.rs` (1,993 LOC) into domain handlers.
- Add bounded disk/memory eviction across all caches, rotating file logging under `%APPDATA%\Sona\logs\`, and optional queue/history persistence under `data/`.
- Profile memory & CPU against `docs/PERFORMANCE_BASELINE.md` and optimize hot paths toward the < 60 MB idle RAM target without sacrificing correctness.

## Phase 12 — Final QA, Testing & Release
- Expand unit & integration test suite across all 16 specified test areas (playback, queue, models, LRC, lyrics sync, EQ coefficients, playlist import, Spotify matching, cache expiration, `yt-dlp` failures, room protocol, clock offset, drift correction, reconnection, config migration, SMTC state).
- Verify `cargo fmt --all -- --check`, `cargo check --workspace`, `cargo test --workspace`, `cargo build --release`, and `rooms-server` `npx tsc --noEmit`.
- Write `docs/BUILD.md` and complete final release verification.
