<div align="center">

<img src="assets/sona-icon.png" alt="Sona Logo" width="84" height="84" />

# Sona

Native Rust Windows music player (Zero-WebView `iced` UI, Symphonia, WASAPI, 64-bit DSP, synced lyrics, Listen Together).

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
  <img src="https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20x64-18181b?style=flat-square&labelColor=09090b" alt="Windows 10/11 x64" />
  <a href="LICENSE">
    <img src="https://img.shields.io/github/license/kyleusdev/sona?style=flat-square&label=License&color=18181b&labelColor=09090b" alt="MIT License" />
  </a>
</p>

<p>
  <a href="https://github.com/kyleusdev/sona/releases/latest"><strong>Download for Windows</strong></a>
  &nbsp;·&nbsp;
  <a href="https://kyleusdev.github.io/sona/">Website</a>
  &nbsp;·&nbsp;
  <a href="docs/ARCHITECTURE.md">Architecture</a>
  &nbsp;·&nbsp;
  <a href="CHANGELOG.md">Changelog</a>
  &nbsp;·&nbsp;
  <a href="https://github.com/kyleusdev/sona/issues">Issues</a>
</p>

<br />

<img src="website/public/og-preview.png" alt="Sona Music Player Preview" width="100%" />

</div>

## Performance

Native `iced` UI (no Electron or WebView; bilingual Russian / English interface with instant live switching). Measured on Windows 11 x64 (`target\release\sona.exe`; [`docs/PERFORMANCE_BASELINE.md`](docs/PERFORMANCE_BASELINE.md)):

| Backend | Startup | Working set | Private | Idle CPU (5s) |
| :--- | :--- | :--- | :--- | :--- |
| `wgpu` (default) | 538 ms | 184 MB | 245 MB | 1.2% |
| `tiny-skia` (`ICED_BACKEND=tiny-skia`) | 61 ms | 62 MB | 31 MB | 1.3% |

The audio decode thread blocks on `cmd_rx` when paused or stopped (0% decode-thread CPU).

## Features

- Decodes FLAC, ALAC, WAV/PCM, AIFF (up to 24-bit/192 kHz), Opus, AAC, Vorbis, and MP3 via `symphonia` (`opt-simd`) and `symphonia-opus`.
- Outputs to WASAPI shared mode (`cpal`, lock-free `rtrb` ring buffer), requesting the track sample rate (`44.1/48/96/192 kHz`, `F32 > I32 > I24 > I16`) with system-default fallback, and resamples mismatched rates with a 32-tap Blackman-Harris windowed-sinc polyphase filter (passthrough when rates match, linear option).
- Runs 64-bit (`f64`) callback DSP: 10-band peaking biquad EQ (`32 Hz` to `16 kHz`, preamp, 5 presets, drag curve), peak-safe EBU R128 / ITU-R BS.1770-4 loudness normalization (`-18` / `-14` / `-11 LUFS` targets, ReplayGain tags + background LUFS analyzer with persistent cache), stereo-linked soft-knee peak limiter (`-0.25 dBFS`), and 1-LSB TPDF dither on 16-bit output.
- Drives a 512-point FFT spectrum (32 log bars) and 96-point waveform from a lock-free PCM tap; supports `0.5x` to `2.0x` playback speed and single-slot pre-decoded gapless transitions.
- Upgrades remote tracks to verified local lossless files (FLAC, WAV, ALAC, AIFF) when matched in your library, forwards optional YTM cookies for 256 kbps AAC/Opus Premium streams, and shows the active format badge (`HI-RES 24/96`, `FLAC 16/44.1`, `OPUS 160k`).
- Syncs word-level (RichSync) and line-level lyrics from Musixmatch, LRCLIB, and drag-and-drop `.lrc` files against lock-free audio-callback telemetry (`AudioTelemetry`), with fullscreen auto-scroll, click-to-seek, ms offset, and cached blurred backdrops.
- Plays YouTube Music (`rustypipe` + auto-updating `yt-dlp` with configurable disk audio cache up to 5 GB / 2,500 files), SoundCloud, public Spotify playlists (matched to YTM), local folders (depth 4, 500 tracks/scan), local taste-graph "My Wave" mixes, and Listen Together (`rooms-server/`) on Cloudflare Workers + SQLite Durable Objects (WebSocket sync/chat only, no audio proxying).
- Supports Russian and English UI, 6 dark themes, 8 accents (including adaptive cover art), 5 seek bar styles, 4 wave backdrops, 3 corner presets, and floating or edge-to-edge dock; integrates with Windows 11 DWM rounded borders + 8-edge resize, SMTC (`souvlaki`), Discord RPC, tray, single-instance lock, session restore, Rust installer, and SHA-256 verified GitHub Releases updater.

## Installation

Download from [GitHub Releases](https://github.com/kyleusdev/sona/releases/latest):

| File | Description |
| :--- | :--- |
| `sona-setup.exe` | Per-user Rust installer (`%LOCALAPPDATA%\Programs\Sona`, shortcuts, `--uninstall`, no UAC) |
| `sona.exe` | Portable binary (static CRT, Windows 10/11 x64) |

On first run, Sona downloads `yt-dlp.exe` and `qjs.exe` (QuickJS-NG, if `deno`/`node` is absent) into `%APPDATA%\Sona\bin\` unless on `PATH` or set in Settings.

### Build from source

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

## Keyboard shortcuts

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

Drag and drop audio files, music folders, or `.lrc` files onto the window.

## Self-hosting Listen Together (`rooms-server/`)

Uses a hosted Cloudflare Worker by default, or deploy your own with Wrangler. Each client resolves its own audio; the server only syncs playback state, queue, and chat over WebSockets.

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
├── src/
│   ├── app/              # Iced MVU state, messages, update loop, themes
│   ├── audio/            # Symphonia decoder, WASAPI, DSP, EQ, FFT visualizer
│   ├── ui/               # Views, seek bar styles, animations, DWM frame
│   ├── ytm/              # InnerTube, yt-dlp resolver, lyrics, local scan, wave
│   ├── playlists/        # Playlist store, Spotify/SoundCloud/YTM importer
│   ├── rooms/            # Listen Together WS client, RTT clock, drift sync
│   ├── integrations/     # SMTC, Discord RPC, tray, WebView2 Google login
│   ├── storage/          # config.toml, artwork/blur cache, session restore
│   ├── updater.rs        # GitHub Releases self-updater
│   └── bin/sona-setup.rs # Native Windows installer / uninstaller
├── rooms-server/         # Cloudflare Workers + SQLite Durable Objects server
├── website/              # Landing page and web preview (Vite + React)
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

- No telemetry or analytics. Outbound traffic: music/lyrics APIs, optional rooms, first-run `yt-dlp`/`qjs` downloads, and GitHub Releases checks.
- Config, playlists, caches, optional cookies, and rotating logs stay in `%APPDATA%\Sona\`.
- Optional Google sign-in runs in a separate `sona.exe --google-login` subprocess via Edge WebView2 (`%TEMP%\sona-google-login`), prints `.youtube.com` cookies to stdout, and exits. OAuth device-code login and manual cookie import are also in Settings.

See [`SECURITY.md`](SECURITY.md) and [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Disclaimer

Sona is an independent open-source project and is not affiliated with, endorsed by, or sponsored by YouTube, Google, SoundCloud, Spotify, Musixmatch, or Discord.

## License

Licensed under the [MIT License](LICENSE).
