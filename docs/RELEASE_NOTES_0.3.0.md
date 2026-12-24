# SuperiorIsland v0.3.0 Release Notes

## Fixes

- **Effective panic isolation:** Switched release builds to default unwind panics (`panic = "unwind"`) so `std::panic::catch_unwind` across background worker watchdogs (`spawn_isolated_worker` in `src/modules.rs`) and `extern "system"` / `extern "C"` callbacks (`wnd_proc`, `foreground_event_proc`, COM volume/endpoint callbacks, timer/enum callbacks) traps panics safely, restarts isolated workers within the bounded watchdog budget, and logs locally to `%LOCALAPPDATA%\SuperiorIsland\panic.log` (capped at `256 KiB`, never uploaded).
- **Device-lost recovery:** Added `classify_present_error` (`DXGI_STATUS_OCCLUDED`, `D2DERR_RECREATE_TARGET`, `DXGI_ERROR_DEVICE_REMOVED`, `DXGI_ERROR_DEVICE_RESET`) with automatic GDI `UpdateLayeredWindow` fallback (`WS_EX_LAYERED` applied lazily only during fallback) and rate-limited (`3 / 30 s`) `GpuCompositor` rebuilds.
- **Explorer restart repaint (`TaskbarCreated`):** Re-adds the tray icon, invalidates cached monitor geometry, wakes from heartbeat, re-asserts topmost overlay position, and triggers a repaint after `TaskbarCreated`.
- **Collapsed hover glow:** `WM_MOUSEMOVE` and `WM_MOUSELEAVE` drive `kick_animation` on collapsed hover transitions and clear `ANIM_ACTIVE` once settled.
- **Dead UI toggle removed:** Removed the non-functional `AI AGENTS` UI toggle (`agents_enabled` remains serde-compatible for legacy `settings.json` files), and derived the tray `Themes (N)` label from `Theme::PRESET_NAMES.len()` (`16`).
- **Clock and media staleness fixed:**
  - In `Stopped` mode (`MicaFrost`, `reduced_motion`, or `ANIMATED BG: OFF`), `CLOCK_ROLLOVER_TIMER_ID` arms a one-shot timer aligned to the next minute boundary whenever visible `HH:MM` UI is rendered (`ClockMedia`, `Weather`, `Slim`, or expanded `Plan`) and is cancelled when hidden, locked, or suspended.
  - Media playback drives continuous VSync frames only when `visualizer_visible(inputs)` is `true` (collapsed `ClockMedia` with `spectrum_style != Off` or expanded `TAB_MEDIA`); playing media in `Weather` or other non-visualizer pill modes or with `SPECTRUM: OFF` stays in `Heartbeat` mode.

## Changes

- Added the `animated_background` setting (`ActiveOnly` default, `Always`, `Off`; exposed in `Style > Prefs` as `ANIMATED BG: ACTIVE / ALWAYS / OFF`) and opt-in `SUPERIORISLAND_FRAME_STATS=1` local frame diagnostics.
- Added cross-platform workspace support (`crates/superior-core`, `crates/superior-wgpu`, `crates/superior-linux`, `crates/superior-macos`) bringing feature parity for media controls + album art + seek, volume/brightness/system/privacy/tools/shelf tabs, and WGSL/Skia rendering to Linux and macOS alongside Windows (`feat/cross-platform`).
- Added opt-in phone-style collapsed pill notification banners (`304×42` DIP with Bell icon, `App · Title`, body, `"NEW"` badge, `6 s` auto-dismiss or click-to-dismiss, Focus/DND gating, and **`Style → Shell → NOTIFS`** toggle defaulting to `false`): Windows (`UserNotificationListener` + toast body extraction with zero polling when disabled or unpackaged), Linux (passive D-Bus `org.freedesktop.DBus.Monitoring.BecomeMonitor` filtering self-notifications), and macOS (honest `NOTIF: N/A OS` status without scraping, plus in-island timer/tool completion banners).
- The standalone portable executable is now about `2.1 MiB` (static CRT `+crt-static`) because Rust unwinding is enabled for panic isolation.

## Measured Results

All measurements are copied verbatim from [`docs/BENCHMARKS.md`](BENCHMARKS.md) (`30 s` warmup, `60 s` samples across 3 runs each on Windows 11 Build `26300`, `12th Gen Intel(R) Core(TM) i7-1255U`, `Intel(R) Iris(R) Xe Graphics`; Run 1 kept in every table):

- **Default `ActiveOnly` (`Liquid Glass`, idle, `ClockMedia`, `Bars`):** `0.0276%–0.0465%` avg CPU (`0.3815%–0.3847%` peak CPU), `0.0744%–0.0768%` avg GPU (`0.1098%–0.1408%` peak GPU), `47.984–48.861 MiB` median Private Bytes (`48.836–49.078 MiB` peak commit), `60` frames / `60 s` (`1.0 FPS`, `60` heartbeat ticks).
- **Static theme `MicaFrost` (`ClockMedia`, idle):** `0.0138%–0.0255%` avg CPU (`0.2568%–0.5062%` peak CPU), `0.0012%–0.0015%` avg GPU (`0.0720%–0.0891%` peak GPU), `47.406–47.621 MiB` median Private Bytes (`48.309–48.645 MiB` peak commit), `5` clock-rollover frames over `300.2 s` after warmup (`0` heartbeat ticks).
- **`ActiveOnly` with media playing + `Bars` visualizer (`ClockMedia`, controlled silent WAV A/B):** `0.7294%` mean avg CPU (`0.5828%–0.8338%` across 3 alternating runs), `3.6912%` mean avg GPU (`3.6518%–3.7476%`), `47.891–48.648 MiB` median Private Bytes (`48.219 MiB` mean), and `3,081` frames / `60 s` (`~51.4 FPS`).
- A real browser media session measured 1.58% to 1.69% average CPU at the same frame rate, so real-world cost depends on how often the player reports updates.
- **`ActiveOnly` with media playing + `Spectrum: Off` (`ClockMedia`):** `0.0633%–0.0737%` avg CPU (`0.5054%–0.6333%` peak CPU), `0.0593%–0.0612%` avg GPU (`0.1662%–0.1838%` peak GPU), `49.617–49.756 MiB` median Private Bytes (`50.215–50.363 MiB` peak commit), `76` frames / `60 s` (`60` heartbeat ticks + `2 s` track-state updates).
- **`ActiveOnly` with media playing + `Bars` visualizer (`Weather` pill mode):** `0.0484%–0.0611%` avg CPU (`0.5061%–0.5075%` peak CPU), `0.0484%–0.0533%` avg GPU (`0.0869%–0.0986%` peak GPU), `48.465–48.969 MiB` median Private Bytes (`48.734–49.203 MiB` peak commit), `60` frames / `60 s` (`1.0 FPS`, `60` heartbeat ticks).
- Resident Working Set (`71.605–77.145 MiB` median across Scenarios 1–5) is trim-affected due to OS memory-manager trimming and post-collapse `EmptyWorkingSet`, so Private Bytes is reported above.

## Known Limitations

- Playing media with a visible audio visualizer (`ClockMedia` with `Bars`/`Orb`/`Led` or expanded `Media` tab) returns to continuous VSync rendering at about `50 fps` (`51.0 FPS` measured).
- Incoming third-party notifications depend on OS API boundaries: Windows `UserNotificationListener` requires MSIX package identity ([`packaging/build-sparse-msix.ps1`](../packaging/build-sparse-msix.ps1)) and OS consent so unpackaged portable `.exe` builds show `NOTIF: MSIX ID` without scraping; Linux uses passive D-Bus `BecomeMonitor` where allowed by the session bus; macOS provides no public non-scraping API for reading other apps' Notification Center alerts (`NOTIF: N/A OS`, while internal timer/tool banners work).
- The standalone `.exe` is unsigned, so Windows Defender SmartScreen will display an "Unknown publisher" warning on first launch.
- Interactive hardware and physical desktop scenarios remain unverified on hardware/interactive sessions (fullscreen games, multi-monitor/unplugged displays, lock/unlock, sleep/resume, `Win+Ctrl+Shift+B` driver reset, Explorer restart, physical battery hardware, multi-player media controls, MSIX-packaged Windows toasts, and physical Linux/macOS desktop execution).
