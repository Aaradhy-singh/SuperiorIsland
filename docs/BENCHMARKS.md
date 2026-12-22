# SuperiorIsland Idle Benchmarks

Measured with [`scripts/measure-idle.ps1`](../scripts/measure-idle.ps1) against the final `target\release\superior-island.exe` (`v0.2.0`, unwind panics, `+crt-static`).

## Environment & Binary

- **OS:** Microsoft Windows 11 Home Single Language (Build `26300`, `64-bit`)
- **CPU:** `12th Gen Intel(R) Core(TM) i7-1255U` (`12` logical processors)
- **GPU:** `Intel(R) Iris(R) Xe Graphics`
- **Executable:** `target\release\superior-island.exe` (`2,171,904` bytes / `2.1 MiB`)
- **SHA-256:** `423A37809160B7ADBEAF53CE153EBD46F6A93EC21E0FF33042D26CEE5057C08D`
- **Protocol:** Stop any running `superior-island` process, park the cursor at `(640, 520)` away from the top-edge collapsed capsule before start and once per second during sampling, warm up for `10 s`, sample `TotalProcessorTime` delta (`delta_cpu / (dt * 12) * 100`) and `WorkingSet64` (`1 MiB = 1,048,576 bytes`) once per second for `60 s`, then terminate the process.

---

## Configuration 1: Default `Liquid Glass` (Fresh `settings.json`)

Measured with `%LOCALAPPDATA%\SuperiorIsland\settings.json` deleted before each run so the app launches on true defaults (`theme.effect = LiquidGlass`, `pill_mode = ClockMedia`, `reduced_motion = false`, `target_fps = 60`, `clipboard_enabled = false`, `weather_enabled = false`, `notifications_enabled = false`). Verified via `--selftest` under identical missing-file conditions.

| Run | Avg CPU (%) | Peak 1s CPU (%) | Median Working Set (MiB) | Peak Working Set (MiB) |
| --- | ---: | ---: | ---: | ---: |
| Run 1 | `0.7505%` | `1.5459%` | `16.316` | `95.199` |
| Run 2 | `0.7573%` | `1.5400%` | `72.408` | `72.645` |
| Run 3 | `0.7740%` | `1.5393%` | `16.010` | `89.000` |

## Configuration 2: `MicaFrost` (`settings.json`)

Measured with the saved `%LOCALAPPDATA%\SuperiorIsland\settings.json` (`theme.effect = MicaFrost`, `pill_mode = Weather`, `weather_enabled = true`, `weather_city = "Delhi"`, `clipboard_enabled = true`, `clipboard_images_enabled = true`, `bluetooth_enabled = true`, `reduced_motion = false`, `target_fps = 60`, `notifications_enabled = false`).

| Run | Avg CPU (%) | Peak 1s CPU (%) | Median Working Set (MiB) | Peak Working Set (MiB) |
| --- | ---: | ---: | ---: | ---: |
| Run 1 | `0.0299%` | `0.7699%` | `77.031` | `77.281` |
| Run 2 | `0.0085%` | `0.1282%` | `76.535` | `76.992` |
| Run 3 | `0.0170%` | `0.3829%` | `76.516` | `77.098` |

---

## Analysis & Top Idle-CPU Suspects (`Liquid Glass` vs `MicaFrost`)

- **Theme dependence:** Under the default `Liquid Glass` preset (`0.7505%–0.7740%` avg CPU, `1.5393%–1.5459%` peak), idle CPU is **25×–91× higher** than under the static `MicaFrost` preset (`0.0085%–0.0299%` avg CPU, `0.1282%–0.7699%` peak). Near-zero (`< 0.03%`) idle CPU is therefore achieved only with a non-animated shader (`MicaFrost`) or when `reduced_motion` is enabled.
- **Top suspects keeping default `Liquid Glass` active while collapsed (`file:line`):**
  1. `ShaderEffect::is_animated` ([`src/theme.rs:33-45`](../src/theme.rs#L33-L45)) & `Theme::default` ([`src/theme.rs:78-94`](../src/theme.rs#L78-L94)): `Theme::default()` uses `ShaderEffect::LiquidGlass`, and 8 of the 9 shaders (`LiquidGlass`, `Aurora`, `CyberGrid`, `Nebula`, `Prism`, `Caustics`, `SolarGlow`, `Snowfall`) return `true` from `is_animated()`. Only `MicaFrost` returns `false`.
  2. `should_drive_vsync_frames` ([`src/window.rs:420-434`](../src/window.rs#L420-L434)): Returns `true` whenever `!settings.reduced_motion && settings.theme.effect.is_animated()` (`src/window.rs:424-426`), even when the pill is collapsed and hovering is inactive.
  3. Continuous 60 Hz frame pacing loop ([`src/main.rs:777-835`](../src/main.rs#L777-L835)): When `vsync_now` is `true` while visible, `main()` enables the high-resolution system timer (`set_high_res_timer(true)` at `src/main.rs:783`, `src/window.rs:400`), waits on the DXGI swapchain waitable handle (`WaitForSingleObjectEx(wh, 16, false)` at `src/main.rs:802-804`), calls `step_expand_animation(hwnd)` (`src/main.rs:805`) at `target_fps.min(60)` (`src/main.rs:789-791`), and sleeps only up to `remain_ms` (`1–16 ms`) in `MsgWaitForMultipleObjectsEx` (`src/main.rs:823-828`) rather than blocking with `INFINITE` (`src/main.rs:834`).
  4. Full D3D11/HLSL + Direct2D pass on every idle tick ([`src/window.rs:581-588,951`](../src/window.rs#L581-L588), [`src/gpu.rs:468-505`](../src/gpu.rs#L468-L505), [`src/shader.hlsl:55,106-120`](../src/shader.hlsl#L106-L120)): Each frame computes `shader_time_seconds()` (`src/window.rs:413-418,553`), calls `GpuCompositor::render_and_present`, re-evaluates `ps_main` (`mode == 0`), binds a fresh backbuffer `ID3D11RenderTargetView` + Direct2D `IDXGISurface` redraw, and presents via `swap_chain.Present(1, ...)`.
- **Working-set variance:** Under `MicaFrost`, median working set stayed consistent at `76.516–77.031 MiB` (`76.992–77.281 MiB` peak). Under fresh-default `Liquid Glass`, Runs 1 & 3 dropped to `16.316 MiB` and `16.010 MiB` median after `89.000–95.199 MiB` startup/warmup peaks, whereas Run 2 stayed at `72.408 MiB` (`72.645 MiB` peak); note that `EmptyWorkingSet` (`src/window.rs:879,1823-1826`) only arms `TRIM_RAM_TIMER_ID` after a collapse transition rather than automatically on cold startup.
- **Binary size:** Compiling with Rust default `panic = "unwind"` (replacing `panic = "abort"` so `std::panic::catch_unwind` in `src/modules.rs` and FFI/COM callbacks is effective) plus `+crt-static` and Round 2 fixes produces `2,171,904` bytes (`2.1 MiB`), compared to `1,608,192` bytes (`1.5 MiB`) prior to `v0.2.0`.
