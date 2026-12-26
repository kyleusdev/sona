# Building Sona

## Prerequisites

- **OS:** Windows 10 or Windows 11 (x64)
- **Rust:** `1.95+` (Edition 2024) via [rustup](https://rustup.rs/)
- **Optional Runtime:** [`yt-dlp`](https://github.com/yt-dlp/yt-dlp) on `PATH` (or configured in **Settings → Stream Resolver**) for YouTube Music & SoundCloud stream resolution.
- **Optional (Rooms Backend):** Node.js 18+ & npm for deploying `rooms-server/` to Cloudflare Workers.

> No CMake, NASM, Electron, WebView2, or Chromium dependencies are required. Sona uses Windows SChannel (`native-tls`) and native `iced` rendering.

## Desktop Client Commands

```powershell
# Format check
cargo fmt --all -- --check

# Type & borrow check
cargo check --workspace

# Run unit & integration test suite
cargo test --workspace

# Build optimized release binary (target\release\sona.exe)
cargo build --release

# Run CLI probe (searches YTM, fetches playlist, checks yt-dlp)
cargo run -- probe "Daft Punk Instant Crush"
```

### Minimal RAM Backend Option

By default Sona uses `wgpu` for GPU-accelerated rendering. To run with minimal idle RAM (~62 MB Working Set / ~31 MB Private Bytes):

```powershell
$env:ICED_BACKEND = "tiny-skia"
.\target\release\sona.exe
```

## Runtime Data & Logs

All user data lives under `%APPDATA%\Sona\`:

- `config.toml` — typed application settings (atomic writes)
- `playlists.json` — local & synced playlists
- `migration_report.json` — non-destructive legacy YTMD migration report (when migrated)
- `cache\` — bounded LRU caches (`artwork`, `blurred`, `audio`, `lyrics`, `metadata\rustypipe`)
- `logs\sona.log` — rotating log file (2 MiB max, single backup `sona.log.1`)
- `data\` — optional playback data directory

## Listen Together Backend (`rooms-server/`)

```powershell
cd rooms-server
npm install
npx tsc --noEmit
npx wrangler deploy
```

Set the deployed `https://<worker>.workers.dev` URL in **Listen Together → Room Server URL** inside Sona.
See `docs/PROTOCOL.md` for the v1 WebSocket JSON protocol specification.
