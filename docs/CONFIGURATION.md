# Sona — Configuration, Storage Layout & Legacy Migration

## 1. Storage Root (`%APPDATA%\Sona`)

Sona resolves its application root using Windows native `FOLDERID_RoamingAppData` (`directories::BaseDirs::config_dir()`) + `Sona`:

```text
%APPDATA%\Sona\
├── config.toml              # Versioned typed user configuration (atomic write)
├── playlists.json           # Unified multi-platform & local playlists (atomic write)
├── migration_report.json    # Audit report written if legacy YTMD settings were migrated
├── cache\
│   ├── artwork\             # Compressed album cover bytes (FNV-1a keyed)
│   ├── blurred\             # Blurred backdrop cache directory
│   ├── audio\               # Audio cache directory
│   ├── lyrics\              # Lyrics cache directory
│   └── metadata\
│       └── rustypipe\       # RustyPipe InnerTube client & auth storage
├── logs\                    # Application log directory
└── data\
    ├── history.json         # Playback history storage path
    └── queue.json           # Playback queue storage path
```

All directories are created idempotently on startup via `AppConfig::ensure_storage_layout()`.

---

## 2. Configuration Schema (`config.toml`)

```toml
schema_version = 1

[general]
hide_to_tray_on_close = true
start_minimized = false
continue_where_left_off = true
# yt_dlp_path = "C:\\Tools\\yt-dlp.exe"

[equalizer]
enabled = false
preset = "Flat"
bands = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]

[playback]
volume = 0.75
muted = false
shuffle = false
repeat_mode = "Off"

[integrations]
discord_rpc_enabled = true
smtc_enabled = true
tray_enabled = true

[rooms]
server_url = "http://127.0.0.1:8787"
display_name = "Listener"
collaborative = true

[window]
width = 1280.0
height = 720.0
maximized = false
```

### Persistence & Validation Guarantees
- **Atomic writes:** Every save writes `config.toml.tmp` first and atomically renames it over `config.toml`.
- **Non-blocking:** Runtime UI saves run on `tokio::task::spawn_blocking`, never on the Iced GUI thread.
- **Sanitization:** Volume (`0.0..=1.0`), 10-band EQ gains (`-12.0..=12.0` dB, NaN/Inf guarded), window dimensions (`900x600` to `7680x4320`), and blank `yt_dlp_path` values are validated automatically on load.

---

## 3. Non-Destructive Legacy YTMD Migration

Implemented in `src/storage/migration.rs`. Runs automatically on first launch of Sona when `%APPDATA%\Sona\config.toml` does not yet exist and a legacy YTMD config is found at `%APPDATA%\ytmd\ytmd\config\config.toml`:

1. **Legacy Deserialization:** Reads the legacy TOML read-only into `LegacyYtmdConfig`, capturing both known fields and any unknown/incompatible keys (`#[serde(flatten)]`).
2. **Validation:** Clamps out-of-range numeric values (recording each adjustment in `warnings`) and records all unknown keys in `unrecognized_keys` so nothing is silently discarded.
3. **Conversion:** Maps all compatible settings into Sona's `AppConfig` (`schema_version = 1`) and non-destructively copies legacy RustyPipe session files from `%LOCALAPPDATA%\ytmd\ytmd\cache\rustypipe` into `%APPDATA%\Sona\cache\metadata\rustypipe`.
4. **Atomic Write:** Writes `%APPDATA%\Sona\config.toml` atomically.
5. **Verification:** Re-reads `%APPDATA%\Sona\config.toml` from disk via `AppConfig::load_from` and verifies exact equality before confirming success.
6. **Migration Report:** Atomically writes `%APPDATA%\Sona\migration_report.json` and surfaces a summary in **Settings -> About Sona**.

**Safety guarantee:** Legacy YTMD files are NEVER deleted or modified by Sona. If parsing or verification fails, migration aborts safely, leaves legacy data intact, and boots with defaults while surfacing a non-blocking notification.
