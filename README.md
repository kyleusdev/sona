# Sona

A fast, lightweight native Windows desktop music player written in Rust with `iced`, featuring YouTube Music, SoundCloud, Spotify public playlist matching, local audio playback, synced lyrics, a real-time 10-band biquad equalizer, and self-hostable Cloudflare Workers listening rooms.

## Highlights

- **Native Rust GUI (`iced 0.14`):** Frameless dark desktop interface (*Quiet Precision*), bundled `Inter` typography, 40 cached monochrome SVG icons, and optional `tiny-skia` software renderer (`~31 MB` private RAM at idle).
- **Pure-Rust Audio Engine:** `Symphonia` + `symphonia-opus` + `cpal` (WASAPI) with lock-free ring buffering (`rtrb`), logarithmic volume scaling, and a click-free **10-band peaking biquad EQ** (`32 Hz – 16 kHz`) with interactive frequency-curve canvas.
- **Multi-Source Library & Playlists:**
  - **YouTube Music:** Search, browse, stream resolution via `yt-dlp`, and optional Google account sign-in (one-shot ephemeral WebView2 login popup that exits immediately after sign-in, plus OAuth device code & manual cookie import).
  - **SoundCloud:** Public playlist import & stream playback via `yt-dlp`.
  - **Spotify (Metadata):** Import public playlists and automatically match tracks against YouTube Music / SoundCloud with configurable confidence thresholds (no Spotify Premium required).
  - **Local Audio Files:** Native metadata & duration scanning for FLAC, MP3, WAV, OGG, and Opus.
- **Fullscreen Player & Synced Lyrics:** Powered by [LRCLIB](https://lrclib.net/) with LRC timestamp synchronization, click-to-seek, bounded RAM + disk caching, and asynchronous blurred artwork backdrops.
- **Listen Together (`rooms-server/`):** Synchronized playback rooms, shared queue, host controls, and live chat powered by **Cloudflare Workers + SQLite Durable Objects** (Hibernation WebSocket API) with multi-sample RTT clock offset estimation and drift correction.
- **Windows Desktop Integrations:** System Media Transport Controls (SMTC via `souvlaki`), Discord Rich Presence, system tray controls, and rotating logs in `%APPDATA%\Sona\logs\sona.log`.

## Prerequisites (Windows 10 / 11 x64)

- **Rust `1.95+`** (Edition 2024)
- **[`yt-dlp`](https://github.com/yt-dlp/yt-dlp)** on `PATH` (or configured in **Settings → Stream Resolver**) for YouTube Music & SoundCloud stream resolution
- **Microsoft Edge WebView2 Runtime** (pre-installed on Windows 10/11) — only invoked ephemerally if you use the **Sign in with Google** button

## Quick Start

```powershell
# Verify formatting, build, and tests
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace

# Build optimized release binary
cargo build --release

# Run Sona
.\target\release\sona.exe
```

For minimal idle RAM (`~62 MB` working set / `~31 MB` private bytes):

```powershell
$env:ICED_BACKEND = "tiny-skia"
.\target\release\sona.exe
```

## Self-Hosting Listen Together (`rooms-server/`)

Sona ships with a standalone Cloudflare Workers + Durable Objects server in [`rooms-server/`](rooms-server/README.md). Audio is **never** proxied through the server—each client resolves its own stream while the room synchronizes state and chat over WebSockets.

```bash
cd rooms-server
npm install
npx tsc --noEmit
npx wrangler login
npx wrangler deploy
```

Paste your deployed `https://<worker>.workers.dev` URL into **Listen Together → Room Server URL** inside Sona.

## Documentation

- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — Module layout, data flow, and concurrency invariants
- [`docs/BUILD.md`](docs/BUILD.md) — Build instructions and runtime storage layout
- [`docs/CONFIGURATION.md`](docs/CONFIGURATION.md) — Typed `config.toml` schema and migration notes
- [`docs/PROTOCOL.md`](docs/PROTOCOL.md) — Versioned Listen Together WebSocket protocol (`v1`)
- [`docs/PERFORMANCE_BASELINE.md`](docs/PERFORMANCE_BASELINE.md) — Measured startup, memory, and CPU benchmarks

## Privacy & Security

- Zero telemetry, zero analytics, and no embedded credentials or API keys.
- All configuration, caches, playlists, and logs stay locally under `%APPDATA%\Sona\`.
- The optional Google sign-in window runs in an isolated temporary profile that is deleted immediately on close.

## Disclaimer

Sona is an independent open-source project and is not affiliated with, endorsed by, or sponsored by YouTube, Google, SoundCloud, Spotify, or Discord.

## License

Licensed under the [MIT License](LICENSE).
