<div align="center">

<img src="assets/sona-icon.png" alt="Sona Logo" width="84" height="84" />

# Sona

Native music player for **Windows** (Rust + Zero-WebView `iced`) and **Android** (Kotlin + Jetpack Compose + Media3) — 64-bit DSP, Liquid Glass, synced karaoke lyrics, Sona Connect & Listen Together.

<p>
  <a href="https://github.com/kyleusdev/sona/releases/latest">
    <img src="https://img.shields.io/github/v/release/kyleusdev/sona?style=flat-square&label=Release&color=18181b&labelColor=09090b" alt="Latest Release" />
  </a>
  <a href="https://github.com/kyleusdev/sona/actions/workflows/ci.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/kyleusdev/sona/ci.yml?branch=main&style=flat-square&label=CI&labelColor=09090b" alt="CI Status" />
  </a>
  <a href="https://www.rust-lang.org/">
    <img src="https://img.shields.io/badge/Rust-2024%20(1.95%2B)-18181b?style=flat-square&labelColor=09090b&logo=rust&logoColor=white" alt="Rust 2024" />
  </a>
  <img src="https://img.shields.io/badge/Android-9%2B%20(Kotlin%20%2B%20Compose)-18181b?style=flat-square&labelColor=09090b&logo=android&logoColor=white" alt="Android 9+ Kotlin Compose" />
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-18181b?style=flat-square&labelColor=09090b" alt="Windows 10/11 x64" />
  <a href="LICENSE">
    <img src="https://img.shields.io/github/license/kyleusdev/sona?style=flat-square&label=License&color=18181b&labelColor=09090b" alt="MIT License" />
  </a>
</p>

<p>
  <a href="https://github.com/kyleusdev/sona/releases/latest"><strong>Releases</strong></a>
  &nbsp;·&nbsp;
  <a href="https://kyleusdev.github.io/sona/">Website</a>
  &nbsp;·&nbsp;
  <a href="#sona-for-android">Android App</a>
  &nbsp;·&nbsp;
  <a href="docs/ARCHITECTURE.md">Architecture</a>
  &nbsp;·&nbsp;
  <a href="CHANGELOG.md">Changelog</a>
  &nbsp;·&nbsp;
  <a href="https://github.com/kyleusdev/sona/issues">Issues</a>
</p>

<br />

<img src="website/public/og-preview.png" alt="Sona Music Player Preview for Windows and Android" width="100%" />

</div>

## Performance (Windows)

Native `iced` UI on desktop (no Electron or WebView; bilingual Russian / English interface with instant live switching on both Windows and Android). Measured on Windows 11 x64 (`target\release\sona.exe`; [`docs/PERFORMANCE_BASELINE.md`](docs/PERFORMANCE_BASELINE.md)):

| Backend | Startup | Working set | Private | Idle CPU (5s) |
| :--- | :--- | :--- | :--- | :--- |
| `wgpu` (default) | 538 ms | 184 MB | 245 MB | 1.2% |
| `tiny-skia` (`ICED_BACKEND=tiny-skia`) | 61 ms | 62 MB | 31 MB | 1.3% |

The Windows audio decode thread blocks on `cmd_rx` when paused or stopped (0% decode-thread CPU).

## Sona for Windows

- **Pure-Rust audio decoding & WASAPI output**: Decodes FLAC, ALAC, WAV/PCM, AIFF (up to 24-bit/192 kHz), Opus, AAC, Vorbis, and MP3 via `symphonia` (`opt-simd`) and `symphonia-opus`, outputs via `cpal` WASAPI shared mode (`rtrb` lock-free ring buffer) requesting the native sample rate (`44.1/48/96/192 kHz`, `F32 > I32 > I24 > I16`), and resamples mismatched rates with a 32-tap Blackman-Harris windowed-sinc polyphase filter.
- **64-bit (`f64`) callback DSP**: 10-band peaking biquad EQ (`32 Hz` to `16 kHz`, preamp, 5 built-in + custom user presets, Catmull-Rom spline curve), `8D / 16D` circular spatial panner, stereo Freeverb (`Room / Hall / Atmosphere`), peak-safe EBU R128 / ITU-R BS.1770-4 loudness normalization (`-18` / `-14` / `-11 LUFS`), `-0.25 dBFS` stereo-linked soft-knee True-Peak Limiter, 1-LSB TPDF dither on 16-bit output, per-track sound memory, and a 512-point FFT spectrum / 96-point waveform visualizer.
- **Sub-second streaming & multi-source library**: Stage 0 native Rust InnerTube audio fast path (~330–650 ms resolution) with automatic `yt-dlp` fallback and disk audio cache (up to 5 GB / 2,500 files), SoundCloud, public Spotify playlist matching, automatic local lossless substitution, local folders, and taste-graph **My Wave** mixes across 12 moods.
- **Word-synced lyrics & customization studio**: RichSync word-level and line-level lyrics from Musixmatch, LRCLIB, and drag-and-drop `.lrc` files; 24 WCAG AA themes + live custom RGB editor + Cover-Adaptive mode; Dual-Kawase GPU glass blur; looping video backgrounds (Media Foundation / `ffmpeg`); inertial smooth scrolling; AlwaysOnTop mini-player; Windows 11 DWM rounded corners; SMTC (`souvlaki`); Discord RPC; system tray; single-instance lock; **Sona Connect** PC ⇄ Android handoff; and SHA-256 verified GitHub Releases self-updater.

## Sona for Android

Native Android 9+ (`minSdk 28`, `targetSdk 35`) client in [`android/`](android/) built with **Kotlin 2.3**, **Jetpack Compose**, Material 3, and **AndroidX Media3** (`ExoPlayer` + `MediaSessionService`).

- **Sona Connect & Zero-Config Wi-Fi Auto-Pairing**: Automatically discovers Sona on your Windows PC over the same Wi-Fi via `UDP 41877` broadcast + `239.255.77.77` multicast (no manual pair codes needed), backed by Cloudflare `ConnectHub` WebSockets for live remote control, volume sync, and instant mid-track playback handoff between phone and PC.
- **Liquid Glass UI & 24 Themes**: Real-time Android 13+ AGSL GPU backdrop blur, vibrancy, curved-edge lens refraction, and chromatic rim (`kyant0:backdrop`) on the floating bottom dock and mini-player, plus all 24 Sona themes ported 1:1 from desktop, custom image/video backdrops, and Russian / English UI.
- **64-bit ExoPlayer DSP (`SonaDspAudioProcessor`)**: Real-time `Double` audio processor implementing Sona's full desktop DSP chain — 10-band peaking biquad EQ (`31.25 Hz` to `16 kHz`, preamp, built-in + custom presets), `8D / 16D` circular spatial panner, stereo Schroeder reverb (`Room / Hall / Atmosphere`), `-0.25 dBFS` soft-knee True-Peak Limiter, `0.5x–2.0x` playback speed, per-track sound memory, and bit-exact zero-CPU passthrough when disabled.
- **120 Hz Karaoke Lyrics & SmartShuffle**: Word-by-word synced karaoke lyrics at 120 Hz (Musixmatch + LRCLIB), Martin Fiedler balanced artist-spread `SmartShuffle` (4-artist anti-clustering window so prolific artists never cluster), local device music scanning, and **Listen Together** rooms.
- **High-Speed Offline Downloads**: Sequential 1-by-1 FIFO offline manager using segmented HTTP `Range` requests (up to 4 parallel 512 KiB chunks per track) with pipelined next-track URL resolution and background cover art + synced lyrics caching.

## Installation

Download release builds from [GitHub Releases](https://github.com/kyleusdev/sona/releases/latest):

| Platform | File | Description |
| :--- | :--- | :--- |
| Windows | `sona-setup.exe` | Per-user Rust installer (`%LOCALAPPDATA%\Programs\Sona`, shortcuts, `--uninstall`, no UAC) |
| Windows | `sona.exe` | Portable binary (static CRT, Windows 10/11 x64) |
| Android | `android/` (APK) | Android 9+ (API 28+) Jetpack Compose app — build locally with Gradle below or grab from Releases |

On first run on Windows, Sona downloads `yt-dlp.exe` and `qjs.exe` (QuickJS-NG, if `deno`/`node` is absent) into `%APPDATA%\Sona\bin\` as a fallback for age-gated or challenge-only streams unless already on `PATH` or configured in Settings.

### Build Windows from source

Requires Windows 10/11 x64 and Rust `1.95+` (Edition 2024).

```powershell
git clone https://github.com/kyleusdev/sona.git
cd sona
cargo fmt --all -- --check
cargo test --workspace
cargo build --release --bin sona --bin sona-setup

.\target\release\sona.exe
# Software renderer (~62 MB working set / ~31 MB private):
$env:ICED_BACKEND = "tiny-skia"; .\target\release\sona.exe
```

### Build Android from source

Requires **JDK 21** and the **Android SDK** (`compileSdk 36`, `minSdk 28`).

```powershell
git clone https://github.com/kyleusdev/sona.git
cd sona/android
.\gradlew.bat testDebugUnitTest
.\gradlew.bat assembleRelease
# Output APK: android\app\build\outputs\apk\release\app-release.apk
```

On macOS / Linux, run `./gradlew testDebugUnitTest` and `./gradlew assembleRelease`.

## Keyboard shortcuts (Windows)

| Shortcut | Action |
| :--- | :--- |
| `Space` | Play / pause |
| `Ctrl+K` / `Ctrl+F` | Focus search |
| `←` / `→` | Seek `-5s` / `+5s` |
| `Shift+←` / `Shift+→` or `P` / `N` | Previous / next track |
| `↑` / `↓` | Volume up / down |
| `M` | Mute / unmute |
| `L` | Toggle fullscreen lyrics |
| `E` | Toggle equalizer |
| `Q` | Toggle queue |
| `S` / `R` | Toggle shuffle / cycle repeat |
| `Esc` | Close active overlay or modal |

Drag and drop audio files, music folders, or `.lrc` files onto the Windows app window.

## Self-hosting Listen Together & Sona Connect (`rooms-server/`)

Uses a hosted Cloudflare Worker by default, or deploy your own with Wrangler. Each client resolves its own audio; the server only syncs playback state, queue, chat, and Sona Connect handoff commands over WebSockets (Cloudflare Workers + SQLite Durable Objects).

```bash
cd rooms-server
npm install
npx tsc --noEmit
npx wrangler login
npx wrangler deploy
```

See [`rooms-server/README.md`](rooms-server/README.md) and [`docs/PROTOCOL.md`](docs/PROTOCOL.md).

## Project structure

```text
sona/
├── src/                  # Sona Windows desktop app (Rust + iced)
│   ├── app/              # Iced MVU state, messages, update loop, 24 themes
│   ├── audio/            # Symphonia decoder, WASAPI, 64-bit DSP, EQ, FFT
│   ├── ui/               # Views, shaders (Dual-Kawase glass), smooth scroll, DWM
│   ├── ytm/              # Native InnerTube fast path, yt-dlp, lyrics, wave
│   ├── playlists/        # Playlist store, Spotify/SoundCloud/YTM importer
│   ├── rooms/            # Listen Together + Sona Connect WS & LAN discovery
│   ├── integrations/     # SMTC, Discord RPC, tray, WebView2 Google login
│   ├── storage/          # config.toml, video/artwork cache, session restore
│   ├── updater.rs        # GitHub Releases self-updater
│   └── bin/sona-setup.rs # Native Windows installer / uninstaller
├── android/              # Sona Android app (Kotlin + Jetpack Compose + Media3)
│   └── app/src/main/kotlin/dev/kyleus/sona/
│       ├── audio/        # PlaybackController, SonaDspAudioProcessor, SmartShuffle
│       ├── data/         # LibraryStore, OfflineDownloadManager, TasteStore
│       ├── network/      # YtmClient, StreamResolver, LyricsClient, Connect & LAN
│       └── ui/           # Liquid Glass, 24 themes, 120Hz karaoke & screens
├── rooms-server/         # Cloudflare Workers + SQLite Durable Objects server
├── website/              # Landing page and live web preview (Vite + React)
├── tests/                # Audio, lyrics, animation, storage, resolver tests
└── docs/                 # Architecture, build, config, protocol, benchmarks
```

## Documentation

- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md): modules, data flow, concurrency
- [`docs/BUILD.md`](docs/BUILD.md): build setup, `%APPDATA%\Sona\` layout
- [`docs/CONFIGURATION.md`](docs/CONFIGURATION.md): `config.toml` schema, YTMD migration
- [`docs/PROTOCOL.md`](docs/PROTOCOL.md): Listen Together `v1` WebSocket protocol
- [`docs/PERFORMANCE_BASELINE.md`](docs/PERFORMANCE_BASELINE.md): startup, RAM, CPU measurements
- [`docs/ANIMATION_AUDIT.md`](docs/ANIMATION_AUDIT.md): motion architecture, frame budgets

## Privacy and security

- No telemetry or analytics on Windows or Android. Outbound traffic is limited to music/lyrics APIs, optional Listen Together / Sona Connect rooms, first-run Windows `yt-dlp`/`qjs` bootstrap, and GitHub Releases update checks.
- Config, playlists, offline downloads, caches, optional cookies, and logs stay strictly local (`%APPDATA%\Sona\` on Windows; app-private storage on Android).
- On Windows, optional Google sign-in runs in a separate `sona.exe --google-login` subprocess via Edge WebView2 (`%TEMP%\sona-google-login`), prints `.youtube.com` cookies to stdout, and exits. OAuth device-code login and manual cookie import are also available in Settings.

See [`SECURITY.md`](SECURITY.md) and [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Disclaimer

Sona is an independent open-source project and is not affiliated with, endorsed by, or sponsored by YouTube, Google, SoundCloud, Spotify, Musixmatch, or Discord.

## License

Licensed under the [MIT License](LICENSE).
