# SuperiorIsland Idle Benchmarks

Measured with [scripts/measure-idle.ps1](../scripts/measure-idle.ps1) against `target\release\superior-island.exe` (`v0.2.0`, unwind panics, `+crt-static`).

## Environment & Binary

- **OS:** Microsoft Windows 11 Home Single Language (`10.0.26300` build `26300`)
- **CPU:** 12th Gen Intel(R) Core(TM) i7-1255U (`12` logical processors)
- **GPU:** Intel(R) Iris(R) Xe Graphics
- **Executable:** `target\release\superior-island.exe` (`2,173,440` bytes / `2.07 MiB`)
- **SHA-256:** `116DE158DE2A7642B5B21D61DDD3F25B8C02535E0C6F891B6D90CF3F6028BEC5`
- **Protocol:** Single-instance launch after stopping any existing instance, cursor parked at `(640, 520)` away from the top-edge collapsed pill for the entire run, `10 s` warmup, then `60` samples taken once every `1 s` of `TotalProcessorTime` delta (`delta_cpu / (dt * 12) * 100`) and `WorkingSet64` (`1 MiB = 1,048,576 bytes`), followed by process termination. Active configuration loaded from `%LOCALAPPDATA%\SuperiorIsland\settings.json` (`theme.effect = MicaFrost`, `pill_mode = Weather`, `weather_enabled = true`, `bluetooth_enabled = true`).

## Raw Run Results (3 Runs × 60 Samples)

| Run | Avg CPU (%) | Peak 1s CPU (%) | Median Working Set (MiB) | Peak Working Set (MiB) |
| --- | --- | --- | --- | --- |
| Run 1 | `0.0235%` | `0.5150%` | `77.887` | `78.453` |
| Run 2 | `0.0193%` | `0.3855%` | `76.676` | `77.266` |
| Run 3 | `0.0278%` | `0.5131%` | `76.723` | `77.410` |

## Notes

- **Idle CPU:** Across all three runs, average idle CPU over 60 seconds stayed between `0.0193%` and `0.0278%` (with isolated 1-second peaks up to `0.5150%`), confirming genuinely near-zero idle CPU when collapsed under a non-animated shader (`MicaFrost`). Selecting an animated shader preset (`LiquidGlass`, `Snowfall`, `Aurora`, etc.) runs frame animation pacing while visible.
- **Memory footprint:** Median working set under the Direct3D 11 + DirectComposition + Direct2D + DirectWrite compositor settled between `76.676 MiB` and `77.887 MiB` (`78.453 MiB` peak) during the 60-second idle window.
- **Binary size:** Compiling with Rust default unwind panics (`panic = "unwind"`, replacing `panic = "abort"` so `std::panic::catch_unwind` in `src/modules.rs` and FFI boundaries works) plus `+crt-static` brings `superior-island.exe` to `2,173,440` bytes (`2.07 MiB`), compared to `1,608,192` bytes (`1.53 MiB`) prior to Phase 0.
