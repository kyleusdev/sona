# Contributing to Sona

Thanks for taking the time to contribute to Sona!

## Development Setup

- **OS:** Windows 10 / 11 x64 (primary target)
- **Rust:** `1.95+` (Edition 2024) with `rustfmt`
- **Node.js (optional):** `22+` if modifying `rooms-server/` or `website/`

## Running Locally

```powershell
# Format check
cargo fmt --all -- --check

# Compile all targets (player, installer, tests)
cargo check --all-targets

# Run full unit & integration test suite
cargo test --workspace

# Run player in debug or release mode
cargo run --bin sona
cargo build --release --bin sona --bin sona-setup
```

If you touch `rooms-server/`:

```bash
cd rooms-server
npm ci
npx tsc --noEmit
```

## Engineering Invariants

Please keep these core Sona principles intact when submitting changes:

1. **Zero blocking work on the UI thread:** Network requests, image decoding/blurring, file scanning, `yt-dlp` execution, and config saves must run asynchronously or in `tokio::task::spawn_blocking`.
2. **Real audio & real state:** Visualizers must consume actual audio samples from `AudioTelemetry::analysis_tap()`, lyrics must synchronize to real playback telemetry (never an independent timer), and format badges must reflect real decoded stream parameters.
3. **0% idle GUI CPU:** Animations must settle cleanly and stop requesting frames when idle or paused (`AppState::needs_animation_frames()`).
4. **No `iced::Shadow`:** Avoid non-transparent `iced::Shadow` in `src/ui/` and `src/app/theme.rs` (triggers an upstream `iced_tiny_skia 0.14.1` rendering blackout on interactive widgets).
5. **Animated controls:** New switches in Settings/modals should use `ui::animated_controls::animated_toggle` wired through `ToggleTargets` / `ToggleAnimations`.
6. **Zero telemetry & no hardcoded secrets:** Never add analytics, tracking pixels, or committed API tokens/cookies.

## Submitting a Pull Request

1. Fork the repository and create a descriptive feature or fix branch.
2. Add or update unit/integration tests for any non-trivial logic change.
3. Verify `cargo fmt --all -- --check` and `cargo test --workspace` pass cleanly with zero warnings.
4. Open a pull request describing what changed, why, and how it was tested.
