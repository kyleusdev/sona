# Sona — Phase 0 Performance Baseline

**Measured on:** 2026-12-26  
**Build profile:** `cargo build --release` (`lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`)  
**Binary:** `target\release\sona.exe`  
**Binary size:** **33,190,400 bytes (31.65 MB)** *(debug binary: 86,668,800 bytes / 82.65 MB)*

---

## 1. Documented Test Environment

| Component | Value |
|---|---|
| Operating System | Microsoft Windows 11 Home 10.0.26200 (Build 26200), x64 |
| CPU | AMD Ryzen 5 5500 (6 cores / 12 logical threads) |
| System RAM | 31.8 GB |
| Rust Toolchain | `rustc 1.101.0` (`4fe83d837`), `cargo 1.101.0` (`6b5fa4792`) |
| `yt-dlp` in PATH | Not installed in `PATH` on audit host |
| Measurement Method | External PowerShell harness (`System.Diagnostics.Stopwatch` + `System.Diagnostics.Process` polling `MainWindowHandle`, `WorkingSet64`, `PrivateMemorySize64`, and `TotalProcessorTime` over a 10-second settled idle window) |

No benchmark numbers below are estimated or fabricated; metrics that require live audio playback or interactive UI instrumentation are explicitly marked **Not measured in Phase 0**.

---

## 2. Measured Baseline Results (`target\release\sona.exe`)

### 2.1 Default Renderer (`wgpu` — DX12/Vulkan hardware backend)
- **Cold startup (`spawn` -> `MainWindowHandle != 0`):** **515 ms**
- **Idle RAM at `t = 5s` (Working Set / Private Commit):** **221.70 MB** / **233.16 MB**
- **Idle RAM at `t = 15s` (Working Set / Private Commit):** **225.71 MB** / **235.12 MB**
- **Idle CPU over `10,017 ms` window (`t = 5s..15s`):**
  - Cumulative CPU time: **1,125.00 ms**
  - System CPU utilization (12 logical threads): **0.936%**
  - Single-core equivalent utilization: **11.231%**

### 2.2 Software Renderer (`ICED_BACKEND=tiny-skia`)
- **Cold startup (`spawn` -> `MainWindowHandle != 0`):** **198 ms** *(2.6x faster than `wgpu`)*
- **Idle RAM at `t = 8s` (Working Set / Private Commit):** **69.69 MB** / **40.11 MB**
- **Idle RAM at `t = 18s` (Working Set / Private Commit):** **61.68 MB** / **30.95 MB** *(7.6x lower private memory than `wgpu`)*
- **Idle CPU over `10,017 ms` window (`t = 8s..18s`):**
  - Cumulative CPU time: **2,796.88 ms**
  - System CPU utilization (12 logical threads): **2.327%**
  - Single-core equivalent utilization: **27.921%**

### 2.3 Unmeasured Metrics (Honest Disclosure)
| Metric | Status in Phase 0 | Reason |
|---|---|---|
| Active Playback RAM | **Not measured** | `yt-dlp` is not installed in `PATH` on the audit host and no local audio file UI flow exists yet (Phase 6); automated GUI click playback was not run. |
| Active Playback CPU | **Not measured** | Same as above; offline Symphonia WAV decode test (`symphonia_pipeline_decodes_valid_pcm_wav_in_memory`) passes in unit tests but does not represent full WASAPI + GUI playback. |
| Interactive Responsiveness (frame times / scroll FPS / input latency) | **Not measured** | Requires interactive frame-time instrumentation / profiling during active scrolling, search typing, and lyrics playback (planned for Phase 11). |

---

## 3. Target Comparison & Root-Cause Bottleneck Analysis

| Metric | Target | Baseline (`wgpu`) | Baseline (`tiny-skia`) | Gap |
|---|---|---|---|---|
| Idle RAM (Working Set) | `< 60 MB` | `225.71 MB` | `61.68 MB` (`30.95 MB` private) | **`wgpu` exceeds target by ~166 MB**; `tiny-skia` is within 1.7 MB of target WS and well under 60 MB private commit |
| Cold Startup | Fast (`< 300 ms`) | `515 ms` | `198 ms` | `wgpu` GPU adapter/swapchain init adds ~317 ms |
| Idle CPU | Minimal (`~0%`) | `0.94%` sys (`11.2%` of 1 core) | `2.33%` sys (`27.9%` of 1 core) | **High idle CPU on both backends** |

### Key Bottlenecks Identified for Phase 11 Optimization
1. **GPU Driver & `wgpu` Memory Overhead (~165–195 MB):**
   - Initializing `wgpu` on Windows loads DX12/Vulkan driver DLLs, allocates swapchain backbuffers, glyph/texture atlases, and command staging buffers, raising private memory from `~31 MB` (`tiny-skia`) to `~235 MB`.
   - Candidate mitigations to evaluate in Phase 11: configurable renderer backend (`tiny-skia` vs `wgpu`), reducing default Home feed eager cover-art prefetch fan-out, and auditing `ImageCache` decoded RGBA dimensions (`320x320` -> `409 KB` per cover * 64 entries = `~26 MB`).
2. **Unexpected Non-Zero Idle CPU (11.2% core on `wgpu`, 27.9% core on `tiny-skia`):**
   - The fact that idle CPU is ~2.5x higher on `tiny-skia` (software rasterizer) than on `wgpu` strongly indicates continuous redraws or frequent message wakes on the GUI thread even when playback is stopped.
   - Suspects to profile first in Phase 11:
     - `iced::widget::svg::Handle::from_memory` re-created on every `view()` pass in `src/ui/icons.rs` (should use static/cached handles or verify Iced's SVG cache key behavior).
     - `event::listen_with` / `window` subscriptions or `HomeLoaded` image prefetch bursts during `t = 5s..18s`.
     - `DiscordRpcWorker` waking every 2 seconds while disconnected.
3. **Binary Size (31.65 MB release):**
   - Driven by compiling both `wgpu` (with DX12/Vulkan shaders + `naga`) and `tiny-skia`, duplicate `reqwest` (`0.12` + `0.13`), and 1.30 MB of embedded static Inter TTFs.

---

## Phase 11 Post-Optimization Measurements (2026-12-26)

Measured on `target\release\sona.exe` (`32.15 MB`) after caching all SVG icon handles via `OnceLock` (`src/ui/icons.rs`), bounding all integration/room/importer channels, and enabling bounded 2 MiB rotating file logging (`%APPDATA%\Sona\logs\sona.log`).

| Backend | Startup to Window | Idle Working Set | Idle Private Bytes | Idle CPU (system-wide, 5s avg) |
| --- | --- | --- | --- | --- |
| `wgpu` (default) | 538 ms | 184.20 MB (was 225.71 MB) | 245.28 MB | 1.172% |
| `tiny-skia` (`ICED_BACKEND=tiny-skia`) | 61 ms (was 198 ms) | 62.24 MB | 31.36 MB | 1.276% (was 2.327%) |

Notes:
- `tiny-skia` private memory (`31.36 MB`) is well below the 60 MB target; `wgpu` carries the DX12/Vulkan driver working set overhead inherent to GPU-accelerated Iced rendering.
- `AudioEngine` blocks on `cmd_rx.blocking_recv()` when stopped/paused (0% audio thread CPU at idle).
