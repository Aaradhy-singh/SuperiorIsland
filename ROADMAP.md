# Roadmap

## Phase 1: stable native shell

- [x] Direct3D 11 + DirectComposition + HLSL pixel shader glass compositor with Direct2D/DirectWrite UI overlay, DXGI frame-latency waitable swapchain VSync pacing, and automatic `UpdateLayeredWindow` + GDI fallback
- [x] layered/composited click-through window (collapsed click-through toggle & switchable Collapsed Pill modes: Time & Media, Telemetry HUD, Net Speed, Weather, Battery)
- [x] foreground-monitor positioning, dynamic idle sizing, `14` DIP default top-edge spacing (`10/14/18/24` presets), and per-monitor DPI scaling
- [x] foreground fullscreen suppression
- [x] lock/unlock suppression via Windows session notifications
- [x] VSYNC waitable swapchain frame pacing (`MsgWaitForMultipleObjectsEx` + `timeBeginPeriod(1)`; blocks `INFINITE` for static `MicaFrost`/`reduced_motion` at `0.0085%–0.0299%` avg idle CPU, or paces up to 60 Hz while visible under animated shaders such as default `Liquid Glass` at `0.7505%–0.7740%` avg idle CPU; see [docs/BENCHMARKS.md](docs/BENCHMARKS.md))
- [x] settings persistence
- [x] per-user startup toggle
- [x] notification-area tray menu and Explorer restart recovery
- [x] single-instance mutex (checked prior to GPU/window creation) with existing-window activation on relaunch

The shell now includes a `204x42` logical-pixel collapsed pill (expanding dynamically up to `280x42` for weather/DND, switchable across `Time & Media`, `Net Speed`, `CPU / GPU / RAM`, `Time & Weather`, and `Battery` modes, or shrinking to `144x30` in optional Slim-on-Maximized mode) and a `496x304` icon-first expanded panel (live scalable `85%`–`130%`, morphing smoothly with cross-fade and hover tooltips) across nine tabs (`Media`, `Volume`, `Clipboard`, `Timer`, `System`, `Plan`, `Shelf`, overflow `Tools`, `Style`), 16 scrollable theme presets across 9 HLSL shader modes (including `Liquid Glass`, `Snowfall`, and `Pitch Dark`), privacy-safe opt-in defaults, hover-to-expand by default, custom embedded app/tray branding (`assets/superior-island.ico`), direct island right-click/header Hide, Pin, & Power Quit controls, and headless `--selftest` / `--probe` / `--screenshot` modes. The Media panel uses Windows GSMTC for current track metadata, WIC album artwork, interactive seek scrubbing, multi-source session switching, and playback controls, refreshing only while active, expanded, and visible (plus event-driven updates). It runs on a background COM worker and was probed against a live desktop session, while full multi-player interactive verification remains open.
Launching the executable again signals the existing instance and reveals its
overlay instead of silently starting another copy.
Master volume/mute, per-app WASAPI audio session mixing, microphone mute, and 5% adjustment/mute controls use Core Audio on a separate worker.
The window follows the foreground app's or cursor's monitor, docks cleanly on Top/Bottom/Left/Right edges, scales layout dimensions on
`WM_DPICHANGED`, and suppresses itself when the foreground client area covers the
monitor. Explorer desktop and shell windows are excluded from fullscreen
detection, and fullscreen comparison uses the foreground client area, so the
overlay remains visible on the desktop. Those monitor/fullscreen behaviors
have geometry unit tests but still need physical multi-monitor and
fullscreen integration testing. Lock/unlock notifications also suppress and
restore the overlay; a locked-desktop test remains outstanding. Clipboard is an explicit opt-in bounded
in-memory history in its own tab with delete/clear/pin controls, password-manager exclusion filters, and separate opt-in DIB image thumbnails; capture is disabled
by default, clipboard contents are never persisted or logged, and live interactive desktop verification remains open. CPU, GPU, disk, network throughput, and battery
status are available in the System tab with live sparklines. Sampling runs on a worker and
is requested once per second only while that tab is visible; CPU and network counters require two samples.
Battery status has not been verified on physical battery hardware.
The file shelf accepts up to six items (`MAX_SHELF_ITEMS = 6`) across dropped paths, pasted text snippets, desktop/Start Menu apps, and Store/UWP (`shell:AppsFolder\...`) apps with live Windows shell icons (`src/icons.rs`), opens or drags items via native OLE drag-out (`DoDragDrop`), and defaults to memory-only (with optional `shelf.json` persistence).

## Phase 2: core utility

- [x] Windows media sessions, WIC album artwork, dynamic contrast accenting, timeline scrubber seek, multi-source dock, and transport controls
- [x] gated WASAPI loopback audio spectrum visualizer (`Bars` / `Orb` / `Led` / `Off`, gated off when idle or set to `Off`)
- [ ] opt-in synced LRC & plain lyrics (`lrclib.net`): `src/lyrics.rs` is compiled only under `cfg(test)`; the `lyrics_*` settings fields and the `LyricsModule` descriptor exist as placeholders with no runtime effect
- [x] Core Audio master volume/mute state and user controls
- [x] Bluetooth connected device & PnP battery watcher with connect/disconnect alerts
- [x] CPU, memory, GPU 3D engine %, Disk %, battery, and aggregate network throughput panel + compact `Ctrl+Alt+G` Telemetry / Game HUD strip toggle
- [x] Focus Assist / Do Not Disturb awareness (`SHQueryUserNotificationState`)
- [x] interactive monthly calendar & opt-in Open-Meteo weather
- [ ] calendar highlights for scheduled tasks (`calendar::open_task_days_in_month` exists but nothing calls it)
- [x] explicit `Ctrl+Alt+Space` Quick Lookup card (Dictionary + Wikipedia REST summary)
- [x] countdown timer with presets, pause/resume, adjustment, and restart
- [x] stopwatch with pause/resume and reset
- [x] Pomodoro focus and break cycles
- [x] opt-in system sound on countdown completion and focus/break transitions
- [ ] opt-in session-only hourly water reminder with tray notification (`timer::WaterReminder` exists in `src/timer.rs` and unit tests, with zero callers in `src/main.rs`)
- [x] immediate volume/device event notifications (Core Audio `IAudioEndpointVolumeCallback` & `IMMNotificationClient`)
- [x] refresh active volume/brightness providers on device-change messages
- [x] monitor brightness controls where supported by Windows
- [x] device events (audio endpoint connect/disconnect/default-change alerts)
- [x] opt-in clipboard text history (bounded and memory-only)
- [x] clipboard image history (separate opt-in, bounded DIB thumbnails, memory-only)
- [x] bounded local file shelf with drag-in and click-to-open
- [ ] notification opt-in listener overlay UI (`NotificationClient` and sparse MSIX kit in `packaging/` exist and run under `--probe`, but no listener thread starts in normal runs and `NotificationSnapshot` has no GUI display)
- [x] privacy camera/microphone indicators (event-driven `CapabilityAccessManager` registry watcher in `src/privacy.rs`)

## Phase 3: polish

- [x] in-app scrollable palette picker with 16 themes across 9 HLSL shader modes (`Liquid Glass` default, `Snowfall`, `Pitch Dark`, `Midnight Obsidian`, `Tokyo Night`, `Nord`, `Midnight Slate`, `Obsidian Gold`, `Obsidian Interface`, `GitHub Dark`, `Night Owl`, `Everforest`, `Gruvbox`, `Monokai`, `One Dark`, `Solarized Dark`)
- [x] custom accent color picker
- [x] colors/options/prefs/shell subpages in Style settings + live scaling (`85%`/`100%`/`115%`/`130%`), top-edge gap presets (`10/14/18/24` px), collapsed pill mode switching, and right-click/header Hide, Pin, & Power Quit controls
- [x] selectable pill, rounded-rectangle, square, notch, and floating overlay shapes
- [x] 2nd-order physics spring animations (`Fluid`, `Bouncy`, `Snappy`, `Minimal`) with morphing cross-fade, directional tab slides & sliding tab indicator
- [x] reduced-motion setting
- [x] multi-monitor follow cursor and per-monitor memory
- [x] hover-to-expand (`20` ms dwell / `110` ms leave collapse) enabled by default with legacy settings migration
- [x] keyboard navigation (tray Focus command, mouse-wheel tab cycling, hotkeys, and arrow/digit/Space/Escape keys)
- [x] localization (`en`, `es`, `fr`, `de`)
- [x] screenshot/diagnostic self-test (`--screenshot`, `--selftest`, `--probe`)
- [x] enhanced file shelf (clipboard paste, text snippets, per-item remove, and opt-in `shelf.json` persistence)

## Phase 4: reliability

- [x] provider watchdogs (bounded automatic restart budget & isolation)
- [x] device-loss recovery (Direct2D `D2DERR_RECREATE_TARGET` + GDI fallback + Core Audio endpoint rebind)
- [x] high-DPI screenshot tests (automated 144-DPI BMP render test + `--screenshot`)
- [ ] fullscreen integration tests (requires physical interactive desktop session)
- [ ] unplugged monitor tests (requires physical multi-display hardware)
- [x] sleep/resume handler (`WM_POWERBROADCAST` suspend/resume recovery; physical hardware check pending)
- [x] crash and module-failure isolation (`catch_unwind` worker boundary)
- [ ] reduce default `Liquid Glass` idle CPU (`0.7505%–0.7740%` avg vs `0.0085%–0.0299%` for `MicaFrost`): top suspects are `ShaderEffect::is_animated` (`src/theme.rs:33-45`) returning `true` for `Theme::default()` (`src/theme.rs:78-94`), `should_drive_vsync_frames` (`src/window.rs:420-434`) driving 60 Hz wakeups while collapsed, `main()`'s `set_high_res_timer(true)` + `WaitForSingleObjectEx` + `MsgWaitForMultipleObjectsEx(..., remain_ms)` loop (`src/main.rs:777-835`), and per-tick `GpuCompositor::render_and_present` (`src/window.rs:581-588`, `src/gpu.rs:468-505`, `src/shader.hlsl:55,106-120`)

## Phase 5: feature suite

The reference projects combine many distinct utilities. Add them as focused,
opt-in modules while keeping the island compact and the shared shell responsive:

- [ ] session-only hourly water reminder (`timer::WaterReminder` exists in `src/timer.rs` with zero runtime callers in `src/main.rs`)
- [ ] bounded local notes and plain-text checklist editor (`src/notes.rs` is not declared as a module in `main.rs`, so it is not compiled)
- [ ] explicit UTC due-time task reminders through the notification-area icon (`src/tasks.rs` is compiled only under `cfg(test)`; `TasksModule` and `TaskReminderModule` descriptors exist as placeholders with no runtime effect)
- [x] device status/events
- [x] event-driven volume/device alerts
- [ ] lock-key status in System tab (`privacy::read_lock_keys` exists in `src/privacy.rs` and `--probe` output, with no System tab UI yet)
- [ ] Windows notification listener overlay feed with explicit privacy controls (`NotificationClient` runs only under `--probe`, with sparse MSIX kit in `packaging/` and no GUI display yet)
- [x] clipboard images/snippets with explicit opt-in, limits, and clear controls
- [x] onboarding, comprehensive settings center, and keyboard navigation
- [x] reduced-motion option and per-monitor placement
- [x] per-app WASAPI audio session mixer, mic mute hotkey (`Ctrl+Alt+M`), Wi-Fi/Bluetooth radio toggles, reversible `SetDeviceGammaRamp` Night Tint, and Focus Mode alert queue
- [x] password-manager clipboard filter and pinned clips (`CLIP`)
- [ ] clipboard history search UI (`clipboard::filter_clips` exists under `#[cfg(test)]` only)
- [x] offline power tools (`TLS`): `11x11` loupe color picker, lossless PNG region capture, `Windows.Media.Ocr`, and ISO 18004 QR generator
- [x] unified `Ctrl+Alt+Space` command/launcher palette (`=`, `>`, `@city`, Dictionary/Wiki)
- [x] File Shelf OLE drag-out and pinned desktop/Store app shortcuts with live Windows shell icons (`src/icons.rs`)
- [x] hover-open dwell/leave, Slim-on-Maximized mode, multi-edge docking, post-collapse RAM trim, telemetry sparklines, and stopwatch laps
- [ ] full interactive physical desktop verification (live media players, multi-monitor unplugging, fullscreen games, physical Wi-Fi/BT hardware toggles, OCR language packs)

The Windows notification listener worker (`src/notifications.rs`) and sparse MSIX
kit (`packaging/`) compile and report status under `--probe`, but the listener thread
is not started in normal interactive runs, captured notifications have no overlay UI,
and Microsoft's API requires a manifest capability and user permission while portable
builds have no package identity. See [PACKAGING_SPIKE.md](PACKAGING_SPIKE.md) for the
evaluated sparse/full MSIX path and signing requirements; do not silently scrape
notification contents from other applications.

Do not copy source code or assets from reference projects. Preserve the MIT
license of SuperiorIsland and review third-party licenses before any reuse.
