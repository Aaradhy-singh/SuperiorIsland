# SuperiorIsland Idle Benchmarks (Round 4 & Round 5 A/B)

Measured with [`scripts/measure-idle.ps1`](../scripts/measure-idle.ps1) against a **local build** of `target\release\superior-island.exe` (`commit ff86c18` before the `0.3.0` version bump, unwind panics, `+crt-static`). The `v0.3.0` tag differs from `ff86c18` only in the package version string and documentation (verified with `git diff --stat`).

## Environment & Binary

- **OS:** Microsoft Windows 11 Home Single Language (Build `26300`, `64-bit`)
- **CPU:** `12th Gen Intel(R) Core(TM) i7-1255U` (`12` logical processors)
- **GPU:** `Intel(R) Iris(R) Xe Graphics`
- **Local build executable (`ff86c18`):** `target\release\superior-island.exe` (`2,189,824` bytes / `2.1 MiB`, local build only — does not identify the published CI release asset)
- **Local build SHA-256 (`ff86c18`):** `BDEBE246202D6B6B93983CF2647140227718B8F3844D59408175BC28AA13125A` (local build only; verify published downloads with the `.sha256` file attached to each GitHub Release)
- **Protocol:** Stop any running `superior-island` instance, park the cursor at `(640, 520)` away from the top-edge collapsed capsule before start and once per sample, warm up for **`30 s`** (Run 1 kept in every table), then take `60` samples (`~1.0–1.35 s` per sample using actual elapsed `$dtWall`) of:
  - CPU%: `(delta_TotalProcessorTime / ($dtWall * 12)) * 100` (normalized by all 12 logical processors)
  - Primary memory: `PrivateMemorySize64` (Private Bytes median/peak) and `PeakPagedMemorySize64` (Peak Commit)
  - Working set (trim-affected): `WorkingSet64` (labeled trim-affected because OS page trimming and post-collapse `EmptyWorkingSet` alter resident working-set size without changing Private Bytes)
  - GPU%: sum of Windows performance counter `\GPU Engine(pid_<pid>*)\Utilization Percentage` across all active GPU engine instances for the process
- **Frame counts:** Measured separately with `SUPERIORISLAND_FRAME_STATS=1` (`t = 30..90 s` for Scenarios 1, 3, 4, 5 and `t = 30..330 s` for Scenario 2's 5-minute clock-rollover capture), logging `%LOCALAPPDATA%\SuperiorIsland\frame-stats.txt` every `10 s` so file writes do not perturb CPU/GPU runs.

---

## Scenario 1: `ActiveOnly` Default, Idle (`Liquid Glass`, Fresh `settings.json`)

Measured with `%LOCALAPPDATA%\SuperiorIsland\settings.json` deleted prior to each run (`theme.effect = LiquidGlass`, `animated_background = ActiveOnly`, `pill_mode = ClockMedia`, `spectrum_style = Bars`, `reduced_motion = false`, `target_fps = 60`, playback `Paused`; verified via `--selftest` and `--probe`).

| Run | Avg CPU (%) | Peak CPU (%) | Median Private (MiB) | Peak Private (MiB) | Peak Commit (MiB) | Median WS [trim-affected] (MiB) | Peak WS [trim-affected] (MiB) | Avg GPU (%) | Peak GPU (%) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Run 1 | `0.0276%` | `0.3823%` | `48.861` | `48.977` | `49.008` | `74.189` | `74.258` | `0.0761%` | `0.1151%` |
| Run 2 | `0.0361%` | `0.3847%` | `47.984` | `48.813` | `48.836` | `73.854` | `74.254` | `0.0768%` | `0.1408%` |
| Run 3 | `0.0465%` | `0.3815%` | `48.242` | `48.887` | `49.078` | `73.879` | `74.320` | `0.0744%` | `0.1098%` |

- **Frame counter (`t = 30.2..90.2 s`):** `60` frames presented (`42 -> 102`, `+10` per `10 s`, `1.0 FPS`), `60` heartbeat ticks (`29 -> 89`), plus `42` frames / `29` heartbeat ticks during `0..30.2 s` warmup.

---

## Scenario 2: Static Theme (`MicaFrost`), Pill `ClockMedia`, Idle (+ 5-Minute Clock Rollover Capture)

Measured with `obsidian-interface` static palette (`theme.effect = MicaFrost`, `animated_background = ActiveOnly`, `pill_mode = ClockMedia`, `spectrum_style = Bars`, `weather_enabled = false`, playback `Paused`).

| Run | Avg CPU (%) | Peak CPU (%) | Median Private (MiB) | Peak Private (MiB) | Peak Commit (MiB) | Median WS [trim-affected] (MiB) | Peak WS [trim-affected] (MiB) | Avg GPU (%) | Peak GPU (%) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Run 1 | `0.0138%` | `0.2568%` | `47.406` | `47.844` | `48.309` | `71.605` | `72.016` | `0.0012%` | `0.0720%` |
| Run 2 | `0.0255%` | `0.5062%` | `47.621` | `48.422` | `48.645` | `73.039` | `73.109` | `0.0013%` | `0.0759%` |
| Run 3 | `0.0149%` | `0.2578%` | `47.547` | `48.008` | `48.609` | `71.891` | `71.902` | `0.0015%` | `0.0891%` |

- **5-minute frame counter (`t = 30.2..330.4 s`, `300.2 s` window after `30 s` warmup):** **`5` frames presented (`12 -> 17`: `+1` every 60 s at `t=90.3 s`, `150.3 s`, `210.4 s`, `270.4 s`, and `330.4 s`), following `+1` at the `t=30.2 s` boundary (`11 -> 12`), `0` heartbeat ticks across all `330.4 s`** (`>= 5` verified).

---

## Scenario 3: `ActiveOnly`, Media Playing, Spectrum `Bars`, Pill `ClockMedia`

Measured with `theme.effect = LiquidGlass`, `animated_background = ActiveOnly`, `pill_mode = ClockMedia`, `spectrum_style = Bars`, while media playback is `Playing` (`--probe` verified). Runs 1–3 were captured during live `Comet` web playback; the uninterrupted `60 s` frame-stats run used a looped silent local WAV via `Windows.Media.Playback.MediaPlayer` (`Volume = 0.0`).

| Run | Avg CPU (%) | Peak CPU (%) | Median Private (MiB) | Peak Private (MiB) | Peak Commit (MiB) | Median WS [trim-affected] (MiB) | Peak WS [trim-affected] (MiB) | Avg GPU (%) | Peak GPU (%) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Run 1 | `1.5787%` | `2.4058%` | `50.895` | `51.598` | `51.664` | `76.711` | `77.152` | `3.2828%` | `3.5663%` |
| Run 2 | `1.6839%` | `2.2831%` | `50.746` | `51.031` | `51.723` | `77.145` | `77.211` | `3.3193%` | `3.6656%` |
| Run 3 | `1.6937%` | `2.2752%` | `50.570` | `51.477` | `51.668` | `76.648` | `77.320` | `3.2309%` | `3.5659%` |

- **Frame counter (`t = 30.2..90.3 s`):** **`3,064` frames presented (`1447 -> 4511`, `+509` to `+513` per `10 s`, `51.0 FPS`)**, `heartbeat_ticks` stopped at `2` during `0..10.2 s` once the initial `2000 ms` poll entered `Drive`. (For comparison, Round 3 `Always` without WASAPI audio capture ran `3,103` frames/60 s at `~51.6 FPS` and `0.9197%–0.9649%` CPU.)

---

## Scenario 4: `ActiveOnly`, Media Playing, Spectrum `Off`, Pill `ClockMedia`

Measured with `theme.effect = LiquidGlass`, `animated_background = ActiveOnly`, `pill_mode = ClockMedia`, `spectrum_style = Off` during live `Comet` (`Playing`) playback (`visualizer_visible == false` -> stays in `Heartbeat`).

| Run | Avg CPU (%) | Peak CPU (%) | Median Private (MiB) | Peak Private (MiB) | Peak Commit (MiB) | Median WS [trim-affected] (MiB) | Peak WS [trim-affected] (MiB) | Avg GPU (%) | Peak GPU (%) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Run 1 | `0.0673%` | `0.5057%` | `49.617` | `50.363` | `50.363` | `75.340` | `75.598` | `0.0612%` | `0.1686%` |
| Run 2 | `0.0633%` | `0.5054%` | `49.756` | `50.129` | `50.215` | `75.574` | `75.727` | `0.0593%` | `0.1838%` |
| Run 3 | `0.0737%` | `0.6333%` | `49.713` | `50.301` | `50.320` | `75.621` | `75.898` | `0.0605%` | `0.1662%` |

- **Frame counter (`t = 30.6..90.7 s`):** **`76` frames presented (`42 -> 118`)**, `60` heartbeat ticks (`29 -> 89`), `~1.27 FPS` (`+10` baseline heartbeat frames per `10 s`, plus `+8` event-driven frames in `t=70..90 s` when live track state updates fired `WM_PROVIDER_UPDATED` on `2 s` polls and immediately returned to `Heartbeat`).

---

## Scenario 5: `ActiveOnly`, Media Playing, Spectrum `Bars`, Pill `Weather` Mode

Measured with `theme.effect = LiquidGlass`, `animated_background = ActiveOnly`, `pill_mode = Weather`, `spectrum_style = Bars`, `weather_enabled = false` during live `Comet` (`Playing`) playback (`visualizer_visible == false` -> stays in `Heartbeat`).

| Run | Avg CPU (%) | Peak CPU (%) | Median Private (MiB) | Peak Private (MiB) | Peak Commit (MiB) | Median WS [trim-affected] (MiB) | Peak WS [trim-affected] (MiB) | Avg GPU (%) | Peak GPU (%) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Run 1 | `0.0506%` | `0.5075%` | `48.969` | `49.129` | `49.203` | `72.875` | `73.016` | `0.0484%` | `0.0869%` |
| Run 2 | `0.0611%` | `0.5061%` | `48.508` | `48.711` | `48.734` | `72.598` | `72.652` | `0.0533%` | `0.0986%` |
| Run 3 | `0.0484%` | `0.5068%` | `48.465` | `48.840` | `48.949` | `72.813` | `72.871` | `0.0527%` | `0.0979%` |

- **Frame counter (`t = 30.5..90.6 s`):** **`60` frames presented (`40 -> 100`, `+10` per `10 s`, `1.0 FPS`)**, `60` heartbeat ticks (`29 -> 89`).

---

## Round 5 Alternating A/B Check: `46921c7` (Round 3) vs `ff86c18` (Round 4, Silent Local WAV)

Measured in alternating execution order (`r3 -> r4 -> r3 -> r4 -> r3 -> r4`, `30 s` warmup, `60 s` samples per run) with identical `settings.json` (`theme.effect = LiquidGlass`, `animated_background = ActiveOnly`, `pill_mode = ClockMedia`, `spectrum_style = Bars`) while playing a single looped silent local PCM `.wav` (`Volume = 0.0`) started via WinRT `Windows.Media.Playback.MediaPlayer` (`--probe` verified `source_id: "powershell.exe"`, `playback: Playing`). Local build artifacts only: `46921c7` (`target-r3\release\superior-island.exe`, `2,188,800` bytes, local SHA-256 `267DBB2FCCFFA5816A02C4DB6121C2605DE2B194CC9B00F3ADBAB74611FB615E`) vs `ff86c18` (`target\release\superior-island.exe`, `2,189,824` bytes, local SHA-256 `BDEBE246202D6B6B93983CF2647140227718B8F3844D59408175BC28AA13125A`).

| Binary (Local Build) | Run | Avg CPU (%) | Peak CPU (%) | Median Private (MiB) | Peak Private (MiB) | Peak Commit (MiB) | Median WS [trim-affected] (MiB) | Peak WS [trim-affected] (MiB) | Avg GPU (%) | Peak GPU (%) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `46921c7` (`r3`) | Run 1 | `0.8110%` | `1.4082%` | `48.855` | `48.906` | `49.090` | `75.004` | `75.035` | `3.7512%` | `3.9417%` |
| `46921c7` (`r3`) | Run 2 | `0.6680%` | `1.2732%` | `48.652` | `49.281` | `49.328` | `73.363` | `73.480` | `3.6780%` | `4.0254%` |
| `46921c7` (`r3`) | Run 3 | `0.8136%` | `1.4057%` | `48.094` | `49.191` | `49.359` | `72.947` | `73.301` | `3.7770%` | `4.1611%` |
| **`46921c7` (`r3`)** | **Mean** | **`0.7642%`** | — | **`48.534`** | — | — | — | — | **`3.7354%`** | — |
| `ff86c18` (`r4`) | Run 1 | `0.5828%` | `1.2608%` | `48.648` | `48.738` | `49.156` | `73.215` | `73.387` | `3.6518%` | `4.0256%` |
| `ff86c18` (`r4`) | Run 2 | `0.8338%` | `1.3909%` | `48.119` | `48.496` | `49.074` | `73.064` | `73.309` | `3.7476%` | `4.1297%` |
| `ff86c18` (`r4`) | Run 3 | `0.7715%` | `1.3946%` | `47.891` | `49.016` | `49.035` | `72.805` | `73.266` | `3.6741%` | `3.9455%` |
| **`ff86c18` (`r4`)** | **Mean** | **`0.7294%`** | — | **`48.219`** | — | — | — | — | **`3.6912%`** | — |

- **Frame counters (`t = 30.4..90.5 s`):** `46921c7` presented **`3,093` frames** (`1437 -> 4530`, `~51.5 FPS`, `heartbeat_ticks` stopped at `2`); `ff86c18` presented **`3,081` frames** (`1454 -> 4535`, `~51.4 FPS`, `heartbeat_ticks` stopped at `2`).
- **Interpretation:** Under the controlled silent WAV source, the difference between the two means (`0.7642%` vs `0.7294%` avg CPU) is within run-to-run noise (individual runs ranged from `0.58%` to `0.83%`), not an improvement and not a code regression. The higher `1.58%–1.69%` avg CPU in Scenario 3 came from the live `Comet` browser session rather than code changes.

---

## Summary & Notes

- **Visualizer gating (`visualizer_visible`):** Even when media is actively playing, setting `spectrum_style = Off` (Scenario 4: `0.0633%–0.0737%` avg CPU, `0.0593%–0.0612%` GPU, `76` frames/60 s) or switching to a non-visualizer collapsed pill mode like `Weather` with `Bars` still configured (Scenario 5: `0.0484%–0.0611%` avg CPU, `0.0484%–0.0533%` GPU, `60` frames/60 s) remains in `1 Hz` `Heartbeat` instead of driving `~51.4 FPS` (`0.5828%–0.8338%` CPU silent WAV / `1.5787%–1.6937%` CPU live browser session).
- **`Stopped` clock rollover:** Static `MicaFrost` idle measured `0.0138%–0.0255%` avg CPU and `0.0012%–0.0015%` avg GPU across three `60 s` runs while waking once per minute boundary (`5` frames over `300.2 s` in `ClockMedia` mode via `CLOCK_ROLLOVER_TIMER_ID`, `0` heartbeat ticks).
- **Memory figures:** Steady-state **Private Bytes** stayed at `47.406–50.895 MiB` across Scenarios 1–5 (`47.891–48.855 MiB` in A/B runs; `48.309–51.723 MiB` peak commit). Resident Working Set (`71.605–77.145 MiB` median, `77.320 MiB` peak) is labeled trim-affected due to OS memory-manager trimming and post-collapse `EmptyWorkingSet` ([`src/window.rs`](../src/window.rs)).
- **Binary size (`ff86c18` local build):** `target\release\superior-island.exe` measured `2,189,824` bytes (`2.1 MiB`, local build only) with default unwind panics and `+crt-static`.
