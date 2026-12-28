# Changelog

All notable changes to **Sona** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-28

### Added
- **Next-Gen Personal Wave Recommendation Engine**
  - Persistent multi-horizon `TasteProfile` (`taste_profile.json`) combining short-term mood decay (3.5d) and evergreen taste memory (45d), time-of-day buckets, play frequency, repeat plays, skips vs. completions, playlist/favorite signals, and throwback resurgence detection.
  - Directed artist-similarity graph and local track co-occurrence graph for 1-hop unheard artist discovery and multi-seed collaborative consensus across all 5 wave modes (`Personal`, `Discovery`, `Energy`, `Chill`, `Focus`).
  - Real-time `SessionContext` adaptation with immediate active-queue re-ranking on early skips or `"Less like this"` (`DislikeTrack`) feedback, canonical remaster/version deduplication, and transition-coherent sequencing with artist/album spacing.
- **Real-Time Listening Rooms Overhaul**
  - Synchronous SQLite Durable Object storage (`ListeningRoom`) with automatic legacy KV migration, single-RTT WebSocket handshake hydration (`room_name`, permissions, members, playback state, queue, and last 50 chat messages), and `GET /api/rooms/:roomCode` preview endpoint.
  - Zero-ghost reconnection via stable `client_id` deduplication preserving member identity and host ownership, 25s stale-member eviction, rich live presence (`playing` / `buffering` / `paused` / `idle` + RTT), live host transfer (`TRANSFER_HOST`), and ephemeral rate-limited reactions (`REACTION`).
  - Conflict-free atomic room queue operations (`QUEUE_ADD`, `QUEUE_PLAY_NEXT`, `QUEUE_REMOVE`, `QUEUE_MOVE`, `QUEUE_CLEAR`, `QUEUE_PLAY_NOW`, `QUEUE_ADVANCE`) with stable per-item IDs and track attribution (`added_by_name`).
  - Two-stage 1 Hz client playback sync: inaudible micro-speed nudge (`0.97×` / `1.03×`) for 85–650 ms drift and lead-compensated hard seek for larger jumps, backed by a 3-burst NTP clock calibration and pre-warmed HTTP/TLS pool.
- **Gapless Audio Engine & End-to-End Preloading**
  - Bounded single-slot next-track pre-decoding (`PrepareNext`, ~150 ms startup PCM) with sample-accurate gapless EOF chaining (`AudioEvent::GaplessTransition`) and instant manual skip activation without `Loading` flicker.
  - Synchronous zero-hop local/disk-cache lookup (`peek_cached_file`) with LRU touch, startup orphan temp-file cleanup, parallel 3-track audio prefetch with immediate head-ready notification, and bounded TTL metadata caching (`YtmMetadataCache`).

## [0.1.1] - 2026-12-27

### Added
- **Windows Single-Instance Lock:** Launching Sona while already running now brings the existing window (including when hidden in the tray) straight to the foreground instead of spawning a duplicate instance.

### Fixed
- **Native Win32 Tray Hide / Restore:** Switched tray minimize/restore to native `ShowWindow` + `SetForegroundWindow` calls on Windows for reliable instant show/hide behavior.
- **Faster Listen Together Sync:** Listening Rooms Durable Object now broadcasts `PLAYBACK_STATE` updates before awaiting storage `persist()`, reducing playback sync latency across room members.

## [0.1.0] - 2026-12-27

### Added
- **Pure-Rust Audiophile Audio Engine & 64-Bit DSP**
  - Native Symphonia decoding for FLAC, ALAC, WAV/PCM, AIFF (up to 24-bit / 192 kHz), Opus, AAC, Vorbis, and MP3.
  - WASAPI Native Sample Rate negotiation (`44.1 / 48 / 96 / 192 kHz`, preferring `F32 → I32 → I24 → I16`).
  - 32-tap Blackman-Harris windowed-sinc polyphase resampler (`> 92 dB` stopband rejection, bit-exact passthrough when rates match).
  - Stereo-linked 64-bit True-Peak soft-knee limiter (`−0.25 dBFS`) and 1-LSB TPDF dither for 16-bit DACs.
  - 10-band peaking biquad equalizer (`32 Hz – 16 kHz`) with interactive Catmull-Rom curve, preamp control, and real-time FFT spectrum / oscilloscope waveform visualization.
  - Automatic verified local Lossless substitution and optional 256 kbps YouTube Music Premium cookie support (`ytm_cookies.txt`).
  - Live format & signal-chain badge in the player dock, fullscreen mode, and Settings.
- **Word-by-Word Synced Lyrics**
  - Musixmatch RichSync + LRCLIB + local `.lrc` / enhanced LRC drag-and-drop with strict artist/title/duration verification.
  - Lock-free telemetry clock sync across seeks, pauses, and playback speed changes (`0.5× – 2.0×`).
  - Fullscreen lyrics with liquid word spotlight, smooth spring auto-scroll, manual millisecond offset controls, and disk-cached blurred artwork backdrops.
- **Customization Studio & Windows 11 Chrome**
  - Native Windows 11 DWM rounded window corners and theme-matched hairline border.
  - 6 dark color themes (`Obsidian`, `Midnight`, `Emerald`, `Amethyst`, `Carbon`, `Crimson`) and 8 accents (including adaptive `Dynamic Cover Art`).
  - 5 interactive seek bar styles (`Line`, `Capsule`, `Wavy`, `Waveform Bars`, `Segmented`) with live previews in Settings.
  - 4 `"My Wave"` hero backdrop styles (`3D Mesh`, `Aurora Ribbons`, `Live FFT Spectrum`, `Minimal`), 3 corner roundness presets, and `Floating` vs. `Edge-to-Edge` dock modes.
- **Quiet Precision Motion System**
  - Centralized `AnimationManager` with critically damped springs, smooth toggle switches, gliding pill indicators, crossfaded artwork/backdrops, and `0%` idle GUI CPU when settled.
- **Multi-Source Playback, Rooms & Packaging**
  - Fast `~2.5s` no-JS YouTube stream resolution with automatic fallback and managed `yt-dlp` / `qjs` bootstrap.
  - SoundCloud streaming, public Spotify playlist matching, and local folder library scanning.
  - Cloudflare Workers + SQLite Durable Objects **Listen Together** rooms with RTT clock sync and drift correction.
  - Native Windows installer (`sona-setup.exe`), statically linked portable `sona.exe`, and built-in GitHub Releases auto-updater.
  - Windows SMTC, Discord Rich Presence, dark system tray menu, and persistent playback session restoration.

[0.2.0]: https://github.com/kyleusdev/sona/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/kyleusdev/sona/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/kyleusdev/sona/releases/tag/v0.1.0
