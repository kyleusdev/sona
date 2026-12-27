<div align="center">

<img src="assets/sona-logo.png" alt="Sona Logo" width="84" height="84" />

# Sona

**Just music. Nothing else.**

*A fast, zero-WebView native Windows music player built in Rust with `iced`, 64-bit audiophile DSP, word-by-word synced lyrics, full UI customization, and self-hostable Listen Together rooms.*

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

---

## Why Sona

Most desktop music clients wrap a full Chromium browser around a web page, burning hundreds of megabytes of RAM just to play audio. **Sona** is written end-to-end in native Rust — GUI, audio decoding, resampling, equalization, FFT analysis, lyrics sync, and OS integrations — delivering `~61 ms` cold starts, `~31 MB` private idle RAM (`tiny-skia`), and `0%` idle CPU when paused.

## Features

### Pure-Rust Audio Engine & 64-Bit DSP
- **Native Decoding (`Symphonia` + `symphonia-opus`):** Lossless **FLAC, ALAC, WAV/PCM, AIFF** (up to **24-bit / 192 kHz**) alongside **Opus, AAC, Vorbis, and MP3**.
- **WASAPI Native Sample Rate (`cpal`):** Opens your Windows DAC at the track's native sample rate (`44.1 / 48 / 96 / 192 kHz`, preferring `F32 → I32 → I24 → I16`) to bypass OS resampling whenever supported.
- **Studio-Grade Resampling & Limiting:** Zero-allocation **32-tap Blackman-Harris windowed-sinc polyphase resampler** (`> 92 dB` alias rejection), stereo-linked **64-bit True-Peak soft-knee limiter (`−0.25 dBFS`)**, and **1-LSB TPDF dither** for 16-bit DAC outputs.
- **10-Band Peaking Biquad Equalizer:** Direct-drag `32 Hz – 16 kHz` Catmull-Rom curve, preamp control, built-in presets, and a live **FFT spectrum / oscilloscope waveform** visualizer driven by real audio output.
- **Maximum Source Quality:** Automatically upgrades remote tracks to verified local Lossless copies when present in your library, prioritizes **256 kbps AAC/Opus** streams when signed in with YouTube Music Premium cookies, and shows the live signal chain (`HI-RES 24/96`, `FLAC 16/44.1`, `OPUS 160k`) in the player bar.

### Word-by-Word Synced Lyrics
- **Multi-Provider Accuracy:** Fetches word-level RichSync & line-level subtitles from **Musixmatch** and **LRCLIB** with strict artist, title, and duration verification, plus drag-and-drop local `.lrc` / enhanced LRC support.
- **Real-Clock Lock-Free Sync:** Reads playback position directly from the audio engine telemetry (never an independent drift-prone timer), keeping word highlighting locked across pauses, seeks, and playback speed changes (`0.5× – 2.0×`).
- **Fullscreen Mode:** Centered liquid word highlighting, smooth spring auto-scroll, manual millisecond offset controls, click-to-seek lines, and asynchronously blurred disk-cached artwork backdrops.

### Customization Studio & Quiet Precision UI
- **Native Windows 11 Chrome:** Hardware **DWM rounded window corners** with theme-matched hairline borders and frameless 8-edge resizing.
- **6 Dark Themes & 8 Accents:** `Obsidian`, `Midnight`, `Emerald`, `Amethyst`, `Carbon`, and `Crimson` paired with `Monochrome`, adaptive **Dynamic Cover Art**, or 6 curated accent hues.
- **5 Interactive Progress Bar Styles:** `Line`, `Capsule`, `Wavy` (live animated sine wave), `Waveform Bars` (per-track profile with energy pulse), and `Segmented` — live-previewed in Settings and shared across the dock and fullscreen player.
- **Flexible Layout:** 4 `"My Wave"` hero backdrops (`3D Mesh`, `Aurora Ribbons`, `Live FFT Spectrum`, `Minimal`), 3 corner roundness presets (`Sharp`, `Rounded`, `Pill`), and `Floating Dock` vs. `Edge-to-Edge` player bar.

### Multi-Source Library, Rooms & Integrations
- **YouTube Music, SoundCloud, Spotify & Local Files:** Personalized `"My Wave"` mixes, fast `~2.5s` no-JS `yt-dlp` resolution with automatic zero-config tool bootstrap, SoundCloud streaming, public Spotify playlist matching, and local folder scanning.
- **Listen Together (`rooms-server/`):** Synchronized playback rooms, shared queue, host controls, and live chat powered by **Cloudflare Workers + SQLite Durable Objects** (Hibernation WebSocket API).
- **Native Windows Integrations:** Windows SMTC (`souvlaki`), Discord Rich Presence, dark system tray menu, session restoration, and built-in one-click GitHub Releases auto-updater.

---

## Installation

### Option 1 — Prebuilt Windows Binaries (Recommended)

Download from [**GitHub Releases**](https://github.com/kyleusdev/sona/releases/latest):

| File | Description |
| :--- | :--- |
| **`sona-setup.exe`** | Native Windows installer (Start Menu / Desktop shortcuts, clean uninstall, zero dependencies) |
| **`sona.exe`** | Standalone portable executable (statically linked CRT — runs anywhere on Windows 10/11 x64) |

> On first launch, Sona automatically downloads managed `yt-dlp` and `qjs` helpers into `%APPDATA%\Sona\bin\` if they aren't already on your `PATH`.

### Option 2 — Build from Source

**Requirements:** Windows 10 / 11 x64, **Rust `1.95+`** (Edition 2024).

```powershell
# Clone the repository
git clone https://github.com/kyleusdev/sona.git
cd sona

# Run tests and formatting check
cargo fmt --all -- --check
cargo test --workspace

# Build optimized release binaries
cargo build --release --bin sona --bin sona-setup

# Launch Sona
.\target\release\sona.exe
```

For minimal idle RAM (`~31 MB` private bytes):

```powershell
$env:ICED_BACKEND = "tiny-skia"
.\target\release\sona.exe
```

---

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Space` | Play / Pause |
| `Ctrl+K` / `Ctrl+F` | Focus Search |
| `←` / `→` | Seek `−5s` / `+5s` |
| `Shift+←` / `Shift+→` or `P` / `N` | Previous / Next track |
| `↑` / `↓` | Volume up / down |
| `M` | Mute / Unmute |
| `L` | Toggle Fullscreen Lyrics |
| `E` | Toggle Equalizer |
| `Q` | Toggle Queue |
| `S` / `R` | Toggle Shuffle / Cycle Repeat |
| `Esc` | Close active overlay or modal |

> **Drag & Drop:** Drop audio files, music folders, or `.lrc` lyrics files straight onto the Sona window.

---

## Self-Hosting Listen Together (`rooms-server/`)

Sona connects out of the box to a lightweight Cloudflare Workers backend, or you can deploy your own instance in under a minute. Audio is **never** proxied through the server — each listener resolves their own stream while the room synchronizes playback clocks, queue state, and chat over WebSockets.

```bash
cd rooms-server
npm install
npx tsc --noEmit
npx wrangler login
npx wrangler deploy
```

See [`rooms-server/README.md`](rooms-server/README.md) and [`docs/PROTOCOL.md`](docs/PROTOCOL.md) for deployment options and the `v1` WebSocket protocol specification.

---

## Project Structure

```text
sona/
├── src/
│   ├── app/              # MVU state, messages, update loop, dynamic theme engine
│   ├── audio/            # Symphonia decoder, WASAPI output, 64-bit DSP, EQ, FFT visualizer
│   ├── ui/               # Iced views, custom multi-style seek bar, animations, Windows DWM frame
│   ├── ytm/              # YouTube Music client, fast yt-dlp resolver, Musixmatch/LRCLIB lyrics, local scanner
│   ├── playlists/        # Unified playlist store & Spotify/SoundCloud/YTM importer
│   ├── rooms/            # Listen Together WebSocket client, RTT clock & drift controller
│   ├── integrations/     # Windows SMTC, Discord Rich Presence, system tray, ephemeral Google login
│   ├── storage/          # Typed config.toml, L1/L2 artwork & blur caches, playback session persistence
│   ├── updater.rs        # Built-in GitHub Releases self-updater
│   └── bin/sona-setup.rs # Native Windows installer / uninstaller
├── rooms-server/         # Cloudflare Workers + SQLite Durable Objects listening-rooms backend
├── website/              # Landing page & interactive web preview (Vite + React + Tailwind)
├── tests/                # Audio, lyrics sync, animations, storage & resolver integration tests
└── docs/                 # Architecture, build, configuration, protocol & performance docs
```

---

## Documentation

- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — Module architecture, data flow, and concurrency invariants
- [`docs/BUILD.md`](docs/BUILD.md) — Build setup and `%APPDATA%\Sona\` runtime storage layout
- [`docs/CONFIGURATION.md`](docs/CONFIGURATION.md) — Typed `config.toml` schema and migration details
- [`docs/PROTOCOL.md`](docs/PROTOCOL.md) — Versioned Listen Together WebSocket protocol (`v1`)
- [`docs/PERFORMANCE_BASELINE.md`](docs/PERFORMANCE_BASELINE.md) — Measured startup, memory, and CPU benchmarks
- [`docs/ANIMATION_AUDIT.md`](docs/ANIMATION_AUDIT.md) — Motion architecture and frame-budget audit

---

## Privacy & Security

- **Zero telemetry & zero analytics** — Sona never phones home except for music/lyrics APIs, optional Listen Together rooms, and silent GitHub Release version checks.
- **Local-first storage** — All settings, playlists, caches, optional cookies, and rotating logs stay strictly under `%APPDATA%\Sona\`.
- **Isolated sign-in** — The optional Google login window uses an ephemeral WebView2 profile deleted immediately on close.

See [`SECURITY.md`](SECURITY.md) for vulnerability reporting and [`CONTRIBUTING.md`](CONTRIBUTING.md) if you'd like to contribute.

## Disclaimer

Sona is an independent open-source project and is not affiliated with, endorsed by, or sponsored by YouTube, Google, SoundCloud, Spotify, Musixmatch, or Discord.

## License

Licensed under the [MIT License](LICENSE).
