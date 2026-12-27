# SONA — Animation, Lyrics Synchronization & UX Audit (`ANIMATION_AUDIT.md`)

**Date:** 2026-12-27  
**Scope:** Full architectural audit of UI rendering, animation systems, lyrics pipeline, audio playback timing, artwork handling, equalizer/visualizer, and interaction correctness in Sona (`iced 0.14.0` + pure-Rust `symphonia`/`cpal`/`rtrb` audio engine).

---

## 1. Current Implementation Overview

### 1.1 Application & Rendering Architecture
- **Framework:** Native Elm/MVU desktop GUI using `iced 0.14.0` (`wgpu` default / `tiny-skia` software fallback) with embedded `Inter` fonts (`src/main.rs`, `src/app/theme.rs`).
- **Root State & Update Loop:** `AppState` (`src/app/state.rs`), `Message` (`src/app/message.rs`), `update()` (`src/app/update.rs`, 3,046 LOC), and `subscribe()` (`src/app/subscription.rs`).
- **Animation Primitives Currently Used:**
  - Five ad-hoc `iced::Animation<bool>` instances directly on `AppState`: `sidebar_anim`, `eq_anim`, `rooms_anim`, `playlist_modal_anim`, and `fs_panel_anim`.
  - Manual exponential interpolation inside `Message::Tick(Instant)` for `display_accent` (3 floats), `display_eq_bands` (10 floats), and `display_preamp_db` (1 float).
  - Three custom `iced::widget::Canvas` programs in `src/ui/animations.rs`:
    1. `HeroWaveMesh` — 36-layer, 76-step monochrome 3D wireframe mesh on Home.
    2. `PlayingBars` — 4-bar equalizer icon used in track rows, Home hero, Queue, and Fullscreen header.
    3. `FullscreenRibbons` — two silk ribbons plus 14 floating dust particles rendered behind Fullscreen mode.
  - One interactive `Canvas` in `src/ui/eq_modal.rs` (`EqSplineProgram`) drawing a 10-band Catmull-Rom EQ gain curve with draggable nodes.

### 1.2 Audio Playback & Position Tracking
- **Engine (`src/audio/engine.rs`):** Dedicated `sona-audio-engine` OS thread driving `SymphoniaCpalBackend` (`stream-download` + `symphonia 0.6` + `symphonia-opus` + `rtrb` lock-free ring buffer + `cpal` WASAPI output callback).
- **Audio DSP (`src/audio/eq.rs`):** Zero-allocation real-time 10-band stereo RBJ peaking biquad EQ + preamp with 15 ms coefficient/gain smoothing inside the `cpal` callback.
- **Position Calculation:** `SharedAudioState` tracks `base_position_us: AtomicU64` (updated on start/seek) and `played_frames: AtomicU64` (incremented inside the WASAPI callback per consumed output frame). `SymphoniaCpalBackend::position()` computes `base_position_us + played_frames * 1_000_000 / output_sample_rate`.
- **UI Delivery:** `run_engine_loop()` polls `backend.position()` every **`PROGRESS_TICK_INTERVAL = 250 ms` (4 Hz)** and sends `AudioEvent::Progress` over an `mpsc` channel to Iced.

### 1.3 Lyrics Pipeline
- **Data & Parsing (`src/ytm/lyrics.rs`):**
  - `LyricsData` enum (`Synced(Vec<LyricLine>)`, `Plain(Vec<String>)`, `Instrumental`, `NotFound`).
  - `LyricLine` holds only `{ timestamp_ms: u64, text: String }`.
  - `parse_lrc()` handles `[mm:ss.xx]`, `[mm:ss.xxx]`, multi-timestamp lines, and `[offset:ms]`.
  - Two-tier cache: L1 RAM `LruCache<String, LyricsData>` (cap 64) + L2 disk JSON in `%APPDATA%\Sona\cache\lyrics\`.
  - Remote fetcher queries `lrclib.net` (`/api/get` with album, without album, cleaned title, and `/api/search` scoring).
- **Synchronization & UI (`src/app/update.rs`, `src/ui/lyrics_view.rs`):**
  - `LyricsData::active_line_index(position)` adds a hardcoded `+150 ms` lookahead and runs `partition_point`.
  - Recomputed only when `AudioEvent::Progress` arrives (4 Hz) or on seek.
  - Auto-scroll calls `widget::operation::snap_to(lyrics_scrollable_id(), RelativeOffset { x: 0.0, y: idx / (len - 1) })`.
  - Active line jumps instantaneously from `21px SemiBold` to `28px Bold`.

### 1.4 Artwork & Background Cache
- **Cache (`src/storage/image_cache.rs`):** Two-tier L1 RAM LRU (`64` covers at max `320x320`, `16` blurred backdrops at `128x128` Gaussian sigma `14.0`, `64` extracted RGB accents) + L2 disk raw bytes (`%APPDATA%\Sona\cache\artwork\`).
- **Rendering (`src/ui/components.rs`, `src/ui/lyrics_view.rs`):** `cover_art()` immediately switches between a placeholder skeleton and `image(handle)`. `lyrics_view::view()` switches directly between `ambient_shell_container` and `image(blurred_handle)`.

---

## 2. Identified Problems

### 2.1 Lyrics Synchronization & Accuracy Bugs
1. **Coarse 250 ms Position Stepping:** Because the UI only learns playback position via 4 Hz `AudioEvent::Progress` messages, line transitions lag by up to 250 ms and word-level karaoke sync is impossible without reading the real audio sample clock directly.
2. **No Enhanced LRC / Word-Level Parsing:** Inline word timestamps (`<mm:ss.xx>` / `<mm:ss.xxx>`) are not parsed and appear verbatim as raw angle-bracket markup inside displayed lyric text.
3. **Empty Timestamped Lines Dropped:** `parse_lrc()` discards empty lines such as `[01:12.00]`, which in standard LRC mark the end of the preceding vocal phrase (instrumental break). As a result, the last lyric line stays highlighted across long instrumental interludes.
4. **Hardcoded Lookahead & Baked Offset:** `+150 ms` is hardcoded in `active_line_index()` and `[offset:ms]` is permanently subtracted during parse, preventing dynamic offset adjustment (`±ms`) without re-parsing and making offset inspection impossible.
5. **Stale Async Lyrics Error Race:** In `Message::LyricsLoaded` (`src/app/update.rs`), `Err(err)` unconditionally sets `state.lyrics_error = Some(err)` even if the user has already switched to another track.
6. **Abrupt Scroll Snapping & Misalignment:** `snap_to()` jumps instantaneously with zero smoothing, computes a naive linear `idx / (len - 1)` ratio (failing to center the active line when lines wrap or near list ends), and uses a fragile `(y - target).abs() < 0.035` heuristic that misfires on long songs.
7. **Layout Reflow Jump on Line Change:** Switching font size instantaneously from `21px` to `28px` shifts every subsequent line vertically on each lyric transition.

### 2.2 Fake Audio Visualizer & Design Violations
1. **Fake Equalizer Bars (`PlayingBars` in `src/ui/animations.rs`):** Uses synthetic sine waves (`(self.time * FREQS[i] + PHASES[i]).sin()`) completely disconnected from real audio output. Even silent audio causes animated bars to bounce.
2. **Random Floating Particles (`FullscreenRibbons` in `src/ui/animations.rs`):** Draws 14 drifting micro dust particles in fullscreen mode, conflicting with the **Quiet Precision** design direction and forcing continuous 60 FPS full-screen canvas redraws even while paused.
3. **No Real-Time Audio Analysis Pipeline:** The `cpal` audio callback processes real stereo PCM frames after EQ, yet exposes no lock-free spectrum/waveform/RMS telemetry for real visualizations.

### 2.3 UI Jumps, Flickers & Unfinished Interactions
1. **Fullscreen Background Flash on Track Change:** When switching tracks in fullscreen mode, `peek_blurred(new_url)` returns `None` until async blur completes, flashing the background to flat black before popping in the new backdrop. No crossfade exists between old and new backgrounds.
2. **Blurred Backdrops Not Persisted to Disk:** `SonaPaths::blurred_cache_dir()` is created at startup (`src/storage/config.rs`), yet `ImageCache::fetch_blurred()` never reads/writes cached blurred backdrops to disk, forcing repeated decode + Gaussian blur across restarts.
3. **Abrupt Artwork & Metadata Replacement:** Track changes immediately replace cover art, title, and artist in a single frame with no crossfade or coordinated entrance transition. Failed cover downloads remain permanently stuck on the generic skeleton with no failure distinction.
4. **Unanimated Fullscreen Open/Close, Context Menu, Route Transitions, and Toasts:**
   - Fullscreen mode (`state.lyrics_open`) hard-swaps the view tree with zero open/close transition.
   - `context_menu.rs` hardcodes `modal_backdrop_animated(0.55)` with zero entrance/exit animation.
   - `toast_overlay()` pops in/out instantly.
   - Route navigation has no subtle content transition or animated active sidebar indicator.
5. **Playback State Race Conditions on Rapid Track Switching:**
   - `dispatch_play_track()` does not immediately stop/flush the outgoing track in `AudioEngine` while the new track resolves, allowing stale `AudioEvent::Progress` events from the previous track to overwrite `state.player.position` and trigger wrong lyric lines on the new track!
   - `AudioEvent::Progress` and `AudioEvent::TrackEnded` carry no playback `generation` tag, so re-playing the same track or rapidly skipping can still process stale events.
   - `SymphoniaCpalBackend::seek()` only uses `SeekMode::Coarse` without attempting accurate seeking first.
6. **Placeholder / Incomplete Functionality:**
   - `continue_where_left_off` toggle exists in Settings and `SonaPaths::queue_file()` / `history_file()` exist, but queue/track/position restoration is never persisted or restored.
   - `rooms_view.rs` line 153 hardcodes `toggler(true)` for guest queue permission instead of binding to persisted/room state.
   - Sidebar Playlists section has no collapse/expand toggle.
   - Loading indicator (`icons::loading`) is a static 3-dot SVG with zero animation.

### 2.4 Performance & CPU Efficiency Issues
1. **Always-On 60 FPS Ticker When Idle (`needs_animation_frames()` in `src/app/state.rs`):**
   - Returns `true` unconditionally whenever `route == Route::Home`, `lyrics_open == true`, or `toast.is_some()`.
   - This directly explains the measured baseline idle CPU of **11.2% single-core (`wgpu`) / 27.9% single-core (`tiny-skia`)** in `docs/PERFORMANCE_BASELINE.md`!
2. **Uncached Canvas Geometry & Per-Frame Allocations:**
   - `HeroWaveMesh::draw()` allocates 36 `Path` objects (~2,772 vertices) on every 60 Hz frame even when playback is paused/stopped.
   - `EqSplineProgram::draw()` allocates `Vec<Point>` and rebuilds static grid/rail paths every draw without `canvas::Cache`.
3. **Unbounded Animation Coupling:** Every `Tick` runs through the root `update()` and rebuilds the full Iced widget tree (`view()`), so running `window::frames()` unnecessarily when animations have settled wastes both CPU and GPU bandwidth.

---

## 3. Missing Functionality

| Area | Missing Capability |
|---|---|
| **Lyrics Engine** | Enhanced LRC (`<mm:ss.xx>` / `<mm:ss.xxx>`) word-level parsing; colon centiseconds (`[mm:ss:xx]`) & hour timestamps (`[hh:mm:ss.xx]`); end-of-line duration inference & explicit interlude/empty-line markers; per-track & manual `offset_ms` adjustment; playback-speed-aware timing; local `.lrc` file loading & automatic sibling `.lrc` discovery for local audio files; alternative query fallback strategies; clear Synced (Word/Line) vs Plain mode metadata. |
| **Lyrics Sync & UI** | Sub-frame lock-free real audio clock reading; word-by-word karaoke highlighting with smooth intra-word progress & punctuation handling without line reset; smooth interpolated vertical scrolling centered on active line; animated active-line opacity/emphasis transitions; fullscreen open/close transition; offset controls (`-100ms` / `+100ms` / reset) & local `.lrc` loader right inside lyrics panel; optional word-highlight toggle. |
| **Global Animation System** | Unified `animation_presets` & `animation_manager` modules covering fade, slide, scale, hover, press, panel, modal, track, artwork, loading, and progress transitions with centralized settling checks (`is_any_animating()`). |
| **Artwork System** | Reusable `artwork_transition` component with GPU-accelerated crossfading (`Image::opacity`), loading shimmer/pulse, failure state tracking (no infinite retries), disk caching of blurred backdrops (`cache/blurred/`), and smooth backdrop crossfade without flashing. |
| **Real Audio Equalizer / Visualizer** | Lock-free real-time PCM tap from WASAPI audio callback -> Hann-windowed radix-2 FFT + logarithmic band energy + waveform ring buffer + natural exponential attack/decay; real spectrum & waveform visualization modes with smooth mode transitions; real-audio-driven `PlayingBars` indicators replacing fake sine waves. |
| **Playback Engine & Interactions** | Generation-tagged audio commands/events preventing stale progress/ended races; immediate stop/silence on track switch; playback speed control (`0.5x–2.0x`) synced with audio resampler & lyrics clock; persisted queue/track/position restoration (`continue_where_left_off`); coordinated player bar track transitions; collapsible sidebar playlists + active navigation indicator. |

---

## 4. Proposed Architecture & Improvements

To keep the codebase modular without rewriting working subsystems, we will evolve the existing modules cleanly:

```text
src/
├── audio/
│   ├── commands.rs          # Add generation IDs, SetPlaybackSpeed, real-time AudioTelemetry handle
│   ├── engine.rs            # Lock-free AudioTelemetry (exact played_us + speed + pause + audio tap)
│   │                        # Accurate->Coarse seek, speed-aware resampler, zero-alloc FFT sample tap
│   ├── visualizer.rs        # Real-time zero-alloc radix-2 FFT spectrum, waveform, RMS & decay engine
│   └── eq.rs                # Existing 10-band biquad EQ (preserved & tested)
├── ytm/
│   ├── lyrics_parser.rs     # Standard & Enhanced LRC parser (word timestamps, multi-ts, offsets, interludes)
│   ├── lyrics_sync.rs       # Real-clock LyricsSyncEngine (active line, active word, intra-word progress, seek/speed/offset)
│   └── lyrics.rs            # Two-tier cache, local .lrc loader/discovery, multi-strategy LRCLIB + fallback search
├── storage/
│   ├── image_cache.rs       # Add disk persistence for blurred backdrops (cache/blurred/) & failed-URL tracking
│   └── session.rs           # Atomic queue/history/track/position persistence for continue_where_left_off
└── ui/
    ├── animation_presets.rs # Quiet Precision timing tokens, easings, spring & interpolation helpers
    ├── animation_manager.rs # Centralized AnimationManager (modals, panels, fullscreen, track/artwork/backdrop crossfades,
    │                        # route transition, lyrics scroll spring, toast fade, active nav indicator, loading phase)
    ├── artwork_transition.rs# Reusable crossfading cover art & blurred backdrop presenter with loading/error/fallback
    ├── audio_visualizer.rs  # Reusable real-audio Spectrum / Waveform / Mini-Bars Canvas components (with canvas::Cache)
    ├── lyrics_renderer.rs   # Dedicated synced/word-karaoke/plain lyrics renderer, smooth centered scroll, offset/LRC toolbar
    ├── lyrics_view.rs       # Premium Fullscreen experience (crossfaded blurred backdrop, smooth open/close, accessible controls)
    ├── eq_modal.rs          # Upgraded EQ modal with live real-audio spectrum/waveform backdrop & mode switcher
    ├── player_bar.rs        # Coordinated artwork/metadata transitions, smooth real-clock seek bar, playback speed pill
    ├── sidebar.rs           # Animated active nav indicator, collapsible Playlists section, smooth width transition
    └── animations.rs        # Re-exports + refined playback-reactive HeroWaveMesh (particles removed)
```

---

## 5. Performance Considerations & Measurement Plan

1. **Zero-Idle-CPU Guarantee:**
   - Gate `window::frames()` strictly on `state.animation_manager.needs_frames(...) || (playing && visualizer_or_lyrics_visible)`.
   - Never run 60 FPS frames for static Home idle state, paused fullscreen mode, or toast TTL waiting (use async sleep `Task` for toast auto-dismiss + brief 220 ms fade-in/out).
2. **Zero-Allocation Real-Time Audio Callback:**
   - Audio visualizer tap writes stereo-mixed mono samples into a fixed-size lock-free `rtrb` ring buffer (or fixed atomic circular buffer) with **zero mutexes and zero heap allocations** on the WASAPI thread.
   - FFT (512-point radix-2 Cooley-Tukey) and smoothing operate on pre-allocated fixed arrays (`[f32; 512]`, `[f32; 32]`) in `AudioVisualizer` on the UI frame tick only when a visualizer is visible.
3. **Zero UI-Thread Blocking:**
   - All image decoding, Gaussian blurring, local `.lrc` file reading, session persistence, and network requests remain strictly off the GUI thread via Tokio / `spawn_blocking`.
   - Disk-cached blurred backdrops (`cache/blurred/*.blur`) eliminate repeat Gaussian blur CPU spikes across sessions.
4. **GPU-Native Crossfades & Canvas Caching:**
   - Use Iced 0.14 `Image::opacity()` for zero-CPU-blend artwork and backdrop crossfades.
   - Use `canvas::Cache` for static grid/axis geometry and idle wave states.
5. **Before / After Verification:**
   - Measure unit benchmark timings (LRC parsing, word-sync lookup, 512-pt FFT frame cost) and release process idle CPU / memory before and after implementation, ensuring no regressions relative to `docs/PERFORMANCE_BASELINE.md`.


---

## 6. Post-Implementation Verification & Measured Performance Results

**Measured on:** 2026-12-27 (`target\release\sona.exe`, `35.70 MB`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`)

### 6.1 Before vs. After Idle Performance Comparison

| Backend | Metric | Before (`docs/PERFORMANCE_BASELINE.md`) | After (Phases 1–7) | Delta |
|---|---|---|---|---|
| `wgpu` (default) | Startup to Window | `515 ms` | **`292 ms`** | **-43% (`1.76×` faster)** |
| `wgpu` (default) | Idle CPU (1-core equiv.) | `11.23%` (`0.936%` sys) | **`0.20%` (`0.016%` sys)** | **~56× reduction** |
| `wgpu` (default) | Idle Working Set | `225.71 MB` | **`196.81 MB`** | **-28.9 MB** |
| `tiny-skia` | Startup to Window | `198 ms` | **`26 ms`** | **-87% (`7.6×` faster)** |
| `tiny-skia` | Idle CPU (1-core equiv.) | `27.92%` (`2.327%` sys) | **`0.00%` (`0.000%` sys / `0.0 ms` over 8 s)** | **Eliminated to 0.00%** |
| `tiny-skia` | Idle Working Set / Private | `61.68 MB` / `30.95 MB` | **`77.53 MB` / `46.07 MB`** | Bounded LRU caches |

### 6.2 Critical Visual Rendering Fix Discovered During Testing
- **Root Cause:** In `iced_tiny_skia 0.14.1` (`engine.rs:142`), `draw_quad()` draws container `Shadow` pixmaps via `pixels.draw_pixmap(..., None)` **without passing `clip_mask`**. During partial-damage redraws (hovering controls, dragging EQ nodes, or seeking), the semi-transparent black shadow was alpha-blended unclipped over the entire parent container on every interaction, progressively darkening modals/panels toward solid black outside the tiny updated damage rect and burning software CPU on per-pixel SDF blur.
- **Resolution:** Removed all 6 `Shadow` blocks in `src/app/theme.rs` and `src/ui/components.rs` in favor of crisp 1px elevated borders and solid matte obsidian surfaces, cached idle `HeroWaveMesh` geometry via `canvas::Cache`, and strictly gated `window::frames()` on settled `AnimationManager` / `AudioVisualizerState` state.

### 6.3 Automated Test Suite Summary
- `cargo fmt`, `cargo check --all-targets`, `cargo test --no-fail-fast`, and `cargo build --release` all pass with **0 warnings** and **62 passing tests** (37 unit tests + 25 integration tests, including 8 dedicated tests in `tests/lyrics_and_animations.rs`).
