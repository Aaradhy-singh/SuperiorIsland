# SuperiorIsland Idle Benchmarks

Measured with [`scripts/measure-idle.ps1`](../scripts/measure-idle.ps1) against the final `target\release\superior-island.exe` (`v0.2.0`, unwind panics, `+crt-static`).

## Environment & Binary

- **OS:** Microsoft Windows 11 Home Single Language (Build `26300`, `64-bit`)
- **CPU:** `12th Gen Intel(R) Core(TM) i7-1255U` (`12` logical processors)
- **GPU:** `Intel(R) Iris(R) Xe Graphics`
- **Executable:** `target\release\superior-island.exe` (`2,188,800` bytes / `2.1 MiB`)
- **SHA-256:** `DCA7D7441D5C4CF8D0BC06951A0FD50CAE902279A66F958D31E97A1F4B4B8418`
- **Protocol:** Stop any running `superior-island` instance, park the cursor at `(640, 520)` away from the top-edge collapsed capsule before start and once per sample, warm up for `10 s`, then take `60` samples (`~1.0–1.35 s` per sample using actual elapsed `$dtWall`) of:
  - CPU%: `(delta_TotalProcessorTime / ($dtWall * 12)) * 100` (normalized by all 12 logical processors)
  - Primary memory: `PrivateMemorySize64` (Private Bytes median/peak) and `PeakPagedMemorySize64` (Peak Commit)
  - Working set (trim-affected): `WorkingSet64` (labeled trim-affected because OS page trimming and post-collapse `EmptyWorkingSet` alter resident working-set size without changing Private Bytes)
  - GPU%: sum of Windows performance counter `\GPU Engine(pid_<pid>*)\Utilization Percentage` across all active GPU engine instances for the process
- **Frame counts:** Measured in separate `70 s` runs with `SUPERIORISLAND_FRAME_STATS=1` (`t = 10..70 s`, after the `10 s` warmup window), logging `%LOCALAPPDATA%\SuperiorIsland\frame-stats.txt` every `10 s` so diagnostic file writes do not alter idle benchmark CPU/memory numbers.

---

## Scenario 1: Default `ActiveOnly` (`Liquid Glass`, Fresh `settings.json`)

Measured with `%LOCALAPPDATA%\SuperiorIsland\settings.json` deleted prior to each run (`theme.effect = LiquidGlass`, `animated_background = ActiveOnly`, `pill_mode = ClockMedia`, `spectrum_style = Bars`, `reduced_motion = false`, `target_fps = 60`, privacy toggles off; verified via `--selftest`).

| Run | Avg CPU (%) | Peak CPU (%) | Median Private (MiB) | Peak Private (MiB) | Peak Commit (MiB) | Median WS [trim-affected] (MiB) | Peak WS [trim-affected] (MiB) | Avg GPU (%) | Peak GPU (%) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Run 1 | `0.1098%` | `2.4111%` | `56.758` | `69.898` | `72.043` | `15.480` | `104.758` | `0.2433%` | `6.2578%` |
| Run 2 | `0.0423%` | `0.5051%` | `47.869` | `48.703` | `48.773` | `72.154` | `72.516` | `0.0783%` | `0.1639%` |
| Run 3 | `0.0422%` | `0.3799%` | `48.508` | `48.828` | `48.926` | `72.391` | `72.602` | `0.0776%` | `0.1505%` |

- **Frame counter (`t = 10.2..70.3 s`):** `60` frames presented (`+10` per `10 s`, `1.0 FPS`), `60` heartbeat ticks (`+10` per `10 s`), plus `20` startup/warmup frames (`9` heartbeat ticks) in `0..10.2 s`.

---

## Scenario 2: `Always` (`Liquid Glass`, `animated_background = "always"`)

Measured with `{"animated_background":"always","ui_version":6}` written BOM-free (defaults otherwise identical to Scenario 1; verified `animated_background: Always` via `--selftest`).

| Run | Avg CPU (%) | Peak CPU (%) | Median Private (MiB) | Peak Private (MiB) | Peak Commit (MiB) | Median WS [trim-affected] (MiB) | Peak WS [trim-affected] (MiB) | Avg GPU (%) | Peak GPU (%) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Run 1 | `0.9197%` | `1.3992%` | `48.273` | `48.910` | `49.012` | `72.449` | `72.793` | `3.5580%` | `4.1104%` |
| Run 2 | `0.9649%` | `1.6501%` | `48.629` | `48.863` | `48.906` | `72.598` | `72.680` | `3.5640%` | `3.8707%` |
| Run 3 | `0.9400%` | `1.6645%` | `48.277` | `48.523` | `48.879` | `72.486` | `72.715` | `3.5937%` | `3.8914%` |

- **Frame counter (`t = 10.2..70.3 s`):** `3,103` frames presented (`+505` to `+560` per `10 s`, `~51.6 FPS`), `0` heartbeat ticks, plus `516` frames in `0..10.2 s`.

---

## Scenario 3: `MicaFrost` (`settings.json`)

Measured with saved `%LOCALAPPDATA%\SuperiorIsland\settings.json` (`theme.effect = MicaFrost`, `animated_background = ActiveOnly`, `pill_mode = Weather`, `weather_enabled = true`, `weather_city = "Delhi"`, `clipboard_enabled = true`, `clipboard_images_enabled = true`, `bluetooth_enabled = true`).

| Run | Avg CPU (%) | Peak CPU (%) | Median Private (MiB) | Peak Private (MiB) | Peak Commit (MiB) | Median WS [trim-affected] (MiB) | Peak WS [trim-affected] (MiB) | Avg GPU (%) | Peak GPU (%) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Run 1 | `0.1826%` | `3.2872%` | `64.844` | `73.934` | `74.156` | `15.793` | `103.711` | `0.4538%` | `5.7042%` |
| Run 2 | `0.0359%` | `0.3808%` | `49.551` | `49.664` | `49.730` | `76.969` | `77.406` | `0.0000%` | `0.0000%` |
| Run 3 | `0.0935%` | `0.8746%` | `49.422` | `49.672` | `49.703` | `76.914` | `77.391` | `0.0000%` | `0.0000%` |

- **Frame counter (`t = 10.4..70.4 s`):** `1` frame presented (`13 -> 14` on the `60 s` weather refresh wakeup), `0` heartbeat ticks.

---

## Scenario 4: `ActiveOnly` with Media Playing While Collapsed

Measured with fresh default `settings.json` (`theme.effect = LiquidGlass`, `animated_background = ActiveOnly`, `pill_mode = ClockMedia`, `spectrum_style = Bars`) while a looped silent local PCM `.wav` stream (`Volume = 0.0`) plays through WinRT `Windows.Media.Playback.MediaPlayer`, verified via `--probe` (`availability: Ready, playback: Playing`). Because `spectrum_style = Bars` is active in `ClockMedia` mode, the collapsed `2 s` heartbeat media poll detects `Playing` and switches to `FrameDriveMode::Drive`.

| Run | Avg CPU (%) | Peak CPU (%) | Median Private (MiB) | Peak Private (MiB) | Peak Commit (MiB) | Median WS [trim-affected] (MiB) | Peak WS [trim-affected] (MiB) | Avg GPU (%) | Peak GPU (%) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Run 1 | `0.8715%` | `1.4073%` | `48.551` | `48.859` | `49.238` | `73.332` | `73.445` | `3.5387%` | `3.8138%` |
| Run 2 | `0.8041%` | `1.5365%` | `48.293` | `48.801` | `49.211` | `72.805` | `72.840` | `3.5670%` | `3.8870%` |
| Run 3 | `0.7872%` | `1.5154%` | `48.527` | `49.141` | `49.168` | `73.039` | `73.270` | `3.5474%` | `3.8071%` |

- **Frame counter (`t = 10.2..70.2 s`):** `heartbeat_ticks` stopped at `2` during `0..10.2 s` (right when the initial `2000 ms` `MEDIA_COLLAPSED_POLL_MS` check detected `Playing`), then presented **`2,991` frames (`+478` to `+510` per `10 s`, `~49.9 FPS`)** with `0` additional heartbeat ticks across `10.2..70.2 s`.

---

## Summary & Notes

- **Idle reduction (`Always` -> `ActiveOnly` default):** Freezing the animated `Liquid Glass` shader while collapsed and idle drops 60-second idle averages from `0.9197%–0.9649%` CPU and `3.5580%–3.5937%` GPU (`3,103` frames/60 s) down to **`0.0422%–0.1098%` CPU and `0.0776%–0.2433%` GPU** (`60` static `1 Hz` heartbeat frames/60 s), while `MicaFrost` idle Run 2–3 measured `0.0359%–0.0935%` CPU and `0.0000%` GPU (`1` frame/60 s; Run 1 saw `0.1826%` CPU / `0.4538%` GPU during startup settling/trim).
- **Memory figures:** Steady-state **Private Bytes** stayed around `47.869–56.758 MiB` (`47.775–49.551 MiB` in Scenarios 2, 4, and settled Scenario 3; Run 1 bursts peaked at `69.898–74.156 MiB` commit). Resident Working Set (`15.480–76.969 MiB` median, `104.758 MiB` peak) fluctuates due to OS memory-manager trimming and post-collapse `EmptyWorkingSet` ([`src/window.rs`](../src/window.rs)), so Private Bytes is the reliable memory metric.
- **Binary size:** Compiling with Rust default `panic = "unwind"` (so `std::panic::catch_unwind` works across workers and FFI callbacks) plus `+crt-static` and Round 3 hardening yields `2,188,800` bytes (`2.1 MiB`), compared to `1,608,192` bytes (`1.5 MiB`) prior to `v0.2.0`.
