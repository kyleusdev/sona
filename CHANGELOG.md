# Changelog

All notable changes to **Sona** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.0.1] - 2027-01-01

### Added
- **Author Links in Settings**: Added clickable `GitHub (@kyleusdev)`, Repository, and Website links to the About section on both Windows and Android (`v1.2.3`).
- **Privacy-Preserving LAN Discovery (`sona-lan-v2`)**: Windows and Android now advertise a non-reversible 12-hex SHA-256 `pair_hint` instead of plaintext pair keys over Wi-Fi UDP.
- **Reconnect Authentication (`resume_token`)**: Listening Rooms and Sona Connect now issue per-session `resume_token`s to prevent host or session hijacking on reconnect.
- **Release Signing Support & CI Coverage**: Added optional release keystore configuration (`keystore.properties` / `SONA_KEYSTORE_*`) for Android, plus `rooms-server` integration tests and Android unit tests in GitHub Actions CI.

### Fixed
- **Windows Audio & DSP**: Fixed seeking during gapless drain tails, DAC sample-rate mismatches without duplicating WASAPI streams, `NaN`/`Inf` recovery across EQ/limiter/reverb/visualizer, and back-to-back artist repeats in the tail of `smart_shuffle_tracks`.
- **Windows Security, Updater & Installer**: Made SHA-256 verification fail-closed for both self-updates and managed `yt-dlp` downloads, eliminated shell/PowerShell injection in `sona-setup`, resolved OneDrive Desktop paths via `GetFolderPath`, added SSRF URL validation, and serialized atomic persistence for config, library, media, and playlists.
- **Windows Stability & Lyrics**: Fixed `clean_track_title` UTF-8 panic on non-ASCII uppercase characters, preserved `(Ooh)`/`(Chorus)`/`...` in Musixmatch plain lyrics, auto-detected free Google accounts to stay on the sub-second Stage 0 audio fast path, terminated `ffmpeg` cleanly on stop/exit, and added background artwork cache pruning.
- **Android (`v1.2.3`) Playback, Sync & Battery**: Wrapped ExoPlayer in `ForwardingPlayer` for Bluetooth/lock-screen Next/Prev controls, fixed `200 OK` streaming and offline downloads without `Content-Range`, scaled DSP reverb to sample rate with mono support and anti-click ramps, added 7s `PING`/`PONG` heartbeat and clock offset sync in `RoomsClient`, persisted `connectDeviceId`, excluded cookies/tokens/offline files from Android Auto Backup, moved JSON/Palette/cache I/O off the main thread, and paused background animations and `MulticastLock` when backgrounded.
- **Rooms Server**: Switched SQLite Durable Object schema initialization to lazy `ensureSchema()` (fixing rejoin crashes after `CLOSE_ROOM`), added Origin allowlists and rate/size limits, and fixed `ConnectHub` handoff position and `force_claim` edge cases.

## [1.0.0] - 2026-12-30

### Added
- **Sub-Second Native InnerTube Audio Fast Path & Idle Pre-Warming**
  - Stage 0 pure-Rust YouTube InnerTube (`VISIONOS` client + pooled IPv4 HTTP/2 chunked 1.5 MiB `Range` downloads) resolves and caches full 48 kHz Opus / AAC tracks in **~330–650 ms** instead of 8–11 s (eliminating PyInstaller `yt-dlp.exe` cold starts, per-track webpage fetches, and `tv_samsung`'s 4–5 s ad-wait sleeps), with automatic fallback to `yt-dlp` on age-gated or challenge-only tracks and a 3-failure circuit breaker.
  - Background `visitorData` warm-up on launch plus idle Track #1 pre-warming when **My Wave**, playlists, albums, synced playlists, or **Liked Songs** load so first Play starts nearly instantaneously.
- **Looping Video Backgrounds**
  - Native Windows Media Foundation (`IMFSourceReader` with `MF_MT_MINIMUM_DISPLAY_APERTURE` macroblock cropping) plus automatic `ffmpeg` fallback supporting `MP4`, `WebM`, `MOV`, `MKV`, `M4V`, `AVI`, and `WMV` up to 150 MB inside the Appearance Media Library and Dual-Kawase glass backdrop pipeline.
- **Inertial Smooth Scrolling & Text Motion Blur**
  - Kinetic wheel momentum glide with directional vertical motion blur on text during fast scroll flicks, settling cleanly back to 0% idle GPU/CPU.
- **Spring-Gliding Sidebar Selection & Floating Glass Navigation**
  - Redesigned floating glass icon rail and sidebar dock aligned pixel-for-pixel with the bottom floating player capsule, clean two-group layout, subtle monochrome account pill, and zero noisy corner dots.
  - Critically-damped spring rolling highlight pill with subtle liquid velocity stretch across `TopTabs`, `IconRail` (vertical & horizontal), and `FullSidebar`.
- **New Sona Brand Emblem & Uniform Iconsax Bold Oval Iconography**
  - Replaced Sona's monochrome 4-point star logo across the desktop app, `sona.exe` / `sona-setup.exe` PE icons, Windows system tray, taskbar, and website.
  - Upgraded all 61 UI icons to uniform-weight Iconsax Bold Oval SVGs and added bundled `Nunito Rounded` font support.

### Changed & Fixed
- **Windows 11 Taskbar `WM_SETICON(ICON_BIG)`**: Explicitly sets both `ICON_BIG` and `ICON_SMALL` from the embedded multi-resolution PE icon resource on window creation so the Windows taskbar and Alt+Tab switcher always display the live binary's icon rather than stale Explorer shortcut caches.
- **Settings Scroll Preservation**: Kept `workspace` and `window_frame` 100% widget-tree-invariant across navigation position, dock style, and maximize changes so toggling settings never jumps Settings back to the top.
- **UI & Visual Polish**: Redesigned Settings & Custom studio layout, removed bright white modal border on the Sound Panel, removed the circular avatar overlay from Discord Rich Presence, aligned 3D Cover Carousel prev/next titles, centered lyrics interlude dots, and added smooth transitions across Library, Settings, Queue, Fullscreen, and Detail views.

## [0.3.0] - 2026-12-29

### Added
- **Unified Token-Driven Design System & 24 Built-In Themes**
  - Centralized `ThemeTokens` & `ThemeDefinition` schema (v1) with 24 WCAG AA-verified built-in themes (16 dark/tinted + 8 light), a live Custom Theme RGB editor with real-time WCAG contrast checks, Cover-Adaptive theme mode, and an always-legible 1-click Appearance Reset button.
  - Flexible 3-mode × 4-position navigation (`Full Sidebar`, `Icon Rail`, `Top Tabs` anchored `Left / Right / Top / Bottom`).
- **Redesigned Home, Library, Player & Fullscreen Lyrics**
  - **Home**: two-tone bold hero with a GPU WGSL halftone dot-matrix morphing blob shader (`DotBlob` default, `3D Mesh` preserved), 4 vertical-strip halftone collage cards (`Для вас`, `Открытия`, `Новые имена`, `Вкус по треку`), and a 3-column `Недавнее` grid with live mini-EQ.
  - **12 Wave Moods & Track Language Filter**: 3×4 `"Какое настроение?"` tile grid (`Стандарт`, `Чилл`, `Радость`, `Сон`, `Хайп`, `Ночь`, `Меланхолия`, `Ярость`, `Фокус`, `Лето`, `Ниша`, `Айсберг`) plus `Любой / Русский / English` language preference wired end-to-end into wave retrieval and ranking.
  - **Library**: large borderless tabs (`Все / Плейлисты / Альбомы / Исполнители`), icon toolbar, wrapping square card grid with pinned `Любимые` & `Скачанные` tiles.
  - **Unified Player & Queue**: real decoded audio Waveform scrubber with disk cache and cursor hover timestamps, 3 player styles (`Классика / Минимал / Старый`), 4 cover shapes (`Квадрат / Скруглённый / Круг / Винил`), drag-and-drop queue reordering, configurable queue position (`Снизу / Слева / Справа`), optional 3D Cover Carousel mode, and transparent/floating bottom player bar.
  - **Fullscreen Player & Lyrics**: two-column layout with drifting blurred cover backdrop, centered collapse chevron, auto-hiding service controls, 30 px bold typography with 100%/55%/25% hierarchy, top/bottom fade masks, and smooth letter-by-letter luminous wipe for word-synced lyrics.
- **Deep Customization Studio, Shaders & AlwaysOnTop Mini-Player**
  - **GPU Dual Kawase Glass Blur**: offscreen multi-pass WGPU blur recalculated only on backdrop/radius changes (`0` blur passes on steady frames), paired with solid, cover-color, or image/GIF backdrops.
  - **Live Font Switching**: embedded `Inter` and Cyrillic `Pixelify Sans`, installed OS font picker, and custom `.ttf / .otf` loader applied live without restarting.
  - **Appearance Media Library & Custom Cursor**: import static images or animated GIFs by URL or file (10 MB limit, magic-byte validation, bounded GIF decode) and assign to Background, Cover Art, Visualizer, Particles, or Custom Cursor overlay.
  - **Appearance Presets**: selective category capture, export, and untrusted `.json` import with strict path-traversal and bounds sanitization.
  - **Effects & Mini-Player**: WGSL ambient particles (`Rain / Snow / Dust` + custom sprites + cursor parallax), `Bars / Wave / GIF` visualizers with cover-art overlay option, and an AlwaysOnTop frameless Mini-Player powered by `iced::daemon`.
- **Sound Panel & Real-Time Spatial / Reverb DSP**
  - Zero-allocation WASAPI callback `CircularSpatialPanner` (`8D / 16D` azimuth LFO + fixed ITD delay + head-shadow LPF) and `StereoFreeverb` (`Room / Hall / Atmosphere` with denormal flushing), transparent bit-exact bypass when disabled, protected by `TruePeakLimiter`.
  - Redesigned Sound Panel with `Slowed / Default / Speed` presets + fine speed slider, vertical capsule EQ sliders (with 1-click toggle to Sona's Catmull-Rom Spline + live FFT Graph), user-saved custom EQ presets, horizontal Boost/Preamp capsule, and per-track `"Запомнить для трека"` sound memory (`track_sound.json`).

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

[1.0.0]: https://github.com/kyleusdev/sona/compare/v0.3.0...v1.0.0
[0.3.0]: https://github.com/kyleusdev/sona/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/kyleusdev/sona/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/kyleusdev/sona/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/kyleusdev/sona/releases/tag/v0.1.0
