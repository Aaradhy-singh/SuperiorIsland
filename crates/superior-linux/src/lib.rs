pub mod audio;
pub mod autostart;
pub mod brightness;
pub mod clipboard;
pub mod controls;
#[cfg(target_os = "linux")]
pub mod instance;
pub mod launcher;
pub mod lookup;
pub mod lyrics;
pub mod media;
pub mod notifications;
#[cfg(target_os = "linux")]
pub mod shell;
pub mod spectrum;
pub mod system;
pub mod tools;
#[cfg(target_os = "linux")]
pub mod tray;
pub mod weather;

use std::path::Path;
use superior_core::controller::IslandController;
use superior_core::settings::Settings;
use superior_core::theme::Theme;
use superior_wgpu::{SkiaFontAtlas, render_controller_bmp};

/// Handles Linux CLI utilities (`--selftest`, `--probe`, `--screenshot`, `--theme`).
pub fn handle_cli_args(args: &[String]) -> bool {
    if args.iter().any(|a| a == "--selftest") {
        println!("SuperiorIsland Linux self-test");
        println!("Settings: {:?}", Settings::load());
        println!("Settings dir: {}", Settings::dir().display());
        println!("RESULT: self-test completed");
        return true;
    }
    if args.iter().any(|a| a == "--probe") {
        println!("SuperiorIsland Linux provider probe");
        println!("Media (MPRIS): {:?}", media::poll_mpris_snapshot(None));
        println!("Audio (PipeWire/Pulse): {:?}", audio::poll_audio_snapshot());
        println!("Brightness: {:?}", brightness::poll_brightness_snapshot());
        println!("Controls: {:?}", controls::poll_controls_snapshot(false));
        println!("Privacy: {:?}", controls::poll_privacy_snapshot());
        println!("DND: {:?}", controls::poll_dnd_status());
        println!(
            "Agents (passive metadata): {:?}",
            superior_core::agents::sample_local_agents(true)
        );
        println!("Lyrics cache dir: {}", lyrics::cache_dir().display());
        println!(
            "Notifications (D-Bus BecomeMonitor): {:?}",
            notifications::probe_dbus_monitor_access()
        );
        let mut sys = system::LinuxSystemSampler::new();
        let _ = sys.sample();
        std::thread::sleep(std::time::Duration::from_millis(120));
        println!("System: {:?}", sys.sample());
        println!(
            "Apps indexed: {}",
            launcher::scan_desktop_applications().len()
        );
        return true;
    }
    if let Some(index) = args.iter().position(|a| a == "--screenshot") {
        let dir = Path::new(
            args.get(index + 1)
                .map(String::as_str)
                .unwrap_or("screenshots"),
        );
        let mut atlas = SkiaFontAtlas::new();
        let mut ctrl = IslandController::new(Settings::load(), Vec::new(), false);
        let collapsed = dir.join("linux_collapsed.bmp");
        let expanded = dir.join("linux_expanded.bmp");
        if let Err(e) = render_controller_bmp(&collapsed, &mut ctrl, &mut atlas, 96) {
            eprintln!("Screenshot failed: {e}");
            std::process::exit(1);
        }
        ctrl.set_expanded(true);
        for _ in 0..180 {
            if !ctrl.step_animation(0.016) {
                break;
            }
        }
        if let Err(e) = render_controller_bmp(&expanded, &mut ctrl, &mut atlas, 144) {
            eprintln!("Screenshot failed: {e}");
            std::process::exit(1);
        }
        println!("Screenshot selftest succeeded in {}", dir.display());
        return true;
    }
    if let Some(index) = args.iter().position(|a| a == "--theme") {
        let Some(name) = args.get(index + 1) else {
            eprintln!(
                "Usage: superior-island --theme <{}>",
                Theme::PRESET_NAMES.join("|")
            );
            return true;
        };
        let Some(theme) = Theme::named(name) else {
            eprintln!(
                "Unknown theme '{name}'. Choose one of: {}.",
                Theme::PRESET_NAMES.join(", ")
            );
            return true;
        };
        let mut settings = Settings::load();
        settings.theme = theme;
        if let Err(e) = settings.save() {
            eprintln!("Could not save theme: {e}");
        } else {
            println!("Saved the {name} theme.");
        }
        return true;
    }
    false
}
