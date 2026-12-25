pub mod audio;
pub mod autostart;
pub mod brightness;
pub mod clipboard;
pub mod controls;
#[cfg(target_os = "macos")]
pub mod instance;
pub mod launcher;
pub mod lookup;
pub mod lyrics;
pub mod media;
pub mod notifications;
#[cfg(target_os = "macos")]
pub mod shell;
pub mod system;
pub mod tools;
#[cfg(target_os = "macos")]
pub mod tray;
pub mod weather;

use std::path::Path;
use superior_core::controller::IslandController;
use superior_core::settings::{EdgePosition, Settings};
use superior_core::theme::Theme;
use superior_wgpu::{SkiaFontAtlas, render_controller_bmp};

/// Computes top-left screen coordinates while clearing macOS menu bars / MacBook notches.
pub fn compute_macos_overlay_origin(
    mon_origin: (i32, i32),
    mon_size: (i32, i32),
    menu_bar_px: i32,
    win_size: (i32, i32),
    pad: i32,
    gap: i32,
    edge: EdgePosition,
) -> (i32, i32) {
    let (mx, my) = mon_origin;
    let (mw, mh) = mon_size;
    let (ww, wh) = win_size;
    match edge {
        EdgePosition::Top => {
            let safe_top = gap.max(menu_bar_px.saturating_add(4));
            (mx + (mw - ww) / 2, my + safe_top - pad)
        }
        EdgePosition::Bottom => (mx + (mw - ww) / 2, my + mh - wh - gap + pad),
        EdgePosition::Left => (mx + gap - pad, my + (mh - wh) / 2),
        EdgePosition::Right => (mx + mw - ww - gap + pad, my + (mh - wh) / 2),
    }
}

/// Handles macOS CLI utilities (`--selftest`, `--probe`, `--screenshot`, `--theme`).
pub fn handle_cli_args(args: &[String]) -> bool {
    if args.iter().any(|a| a == "--selftest") {
        println!("SuperiorIsland macOS self-test");
        println!("Settings: {:?}", Settings::load());
        println!("Settings dir: {}", Settings::dir().display());
        println!("RESULT: self-test completed");
        return true;
    }
    if args.iter().any(|a| a == "--probe") {
        println!("SuperiorIsland macOS provider probe");
        println!(
            "Media (Apple Music/Spotify): {:?}",
            media::poll_macos_media(None)
        );
        println!(
            "Audio (CoreAudio AppleScript): {:?}",
            audio::poll_macos_audio()
        );
        println!("Brightness: {:?}", brightness::poll_macos_brightness());
        println!("Controls: {:?}", controls::poll_controls_snapshot(false));
        println!("DND: {:?}", controls::poll_dnd_status());
        println!(
            "Agents (passive metadata): {:?}",
            superior_core::agents::sample_local_agents(true)
        );
        println!("Lyrics cache dir: {}", lyrics::cache_dir().display());
        println!(
            "Notifications (OS API): {:?}",
            notifications::poll_macos_notification_access(true)
        );
        let mut sys = system::MacSystemSampler::new();
        println!("System: {:?}", sys.sample());
        println!(
            "Apps indexed: {}",
            launcher::scan_macos_applications().len()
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
        let collapsed = dir.join("macos_collapsed.bmp");
        let expanded = dir.join("macos_expanded.bmp");
        if let Err(e) = render_controller_bmp(&collapsed, &mut ctrl, &mut atlas, 192) {
            eprintln!("Screenshot failed: {e}");
            std::process::exit(1);
        }
        ctrl.set_expanded(true);
        for _ in 0..180 {
            if !ctrl.step_animation(0.016) {
                break;
            }
        }
        if let Err(e) = render_controller_bmp(&expanded, &mut ctrl, &mut atlas, 192) {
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

#[cfg(test)]
mod tests {
    use super::compute_macos_overlay_origin;
    use superior_core::settings::EdgePosition;

    #[test]
    fn macos_overlay_origin_clears_notch_and_docks_cleanly() {
        // Non-notched 1920x1080 display with 25px menu bar and small gap
        assert_eq!(
            compute_macos_overlay_origin(
                (0, 0),
                (1920, 1080),
                25,
                (228, 66),
                12,
                10,
                EdgePosition::Top
            ),
            (846, 17)
        );
        // Notched MacBook Pro 38pt menu bar pushes pill safely below notch
        assert_eq!(
            compute_macos_overlay_origin(
                (0, 0),
                (1512, 982),
                38,
                (228, 66),
                12,
                10,
                EdgePosition::Top
            ),
            (642, 30)
        );
        assert_eq!(
            compute_macos_overlay_origin(
                (0, 0),
                (1920, 1080),
                25,
                (228, 66),
                12,
                14,
                EdgePosition::Bottom
            ),
            (846, 1012)
        );
    }
}
