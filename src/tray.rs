use crate::settings::{
    AnimationStyle, BackdropMaterial, CollapsedPillMode, EdgePosition, OverlayShape, SCALE_PRESETS,
    TOP_GAP_PRESETS,
};
use crate::state::*;
use crate::{effective_pill_mode, settings_snapshot, theme, wstr};
use std::mem::size_of;
use std::sync::atomic::Ordering;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, GetSystemMetrics, HICON, HMENU,
    IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED, LoadIconW, LoadImageW, MF_CHECKED,
    MF_POPUP, MF_SEPARATOR, MF_STRING, PostMessageW, SM_CXICON, SM_CXSMICON, SM_CYICON,
    SM_CYSMICON, SetForegroundWindow, TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL,
};
use windows::core::PCWSTR;

pub(crate) fn load_app_icon(small: bool) -> std::result::Result<HICON, windows::core::Error> {
    let instance = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let (cx, cy) = unsafe {
        if small {
            (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON))
        } else {
            (GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON))
        }
    };
    if let Ok(handle) = unsafe {
        LoadImageW(
            instance,
            PCWSTR::from_raw(std::ptr::without_provenance(1)),
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR | LR_SHARED,
        )
    } && !handle.is_invalid()
    {
        return Ok(HICON(handle.0));
    }
    unsafe { LoadIconW(None, IDI_APPLICATION) }
}

pub(crate) fn add_tray_icon(hwnd: HWND) -> bool {
    let icon = match load_app_icon(true) {
        Ok(icon) => icon,
        Err(error) => {
            eprintln!("Could not load the tray icon: {error}");
            return false;
        }
    };
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY_CALLBACK,
        hIcon: icon,
        ..Default::default()
    };
    let tip = wstr("SuperiorIsland");
    data.szTip[..tip.len()].copy_from_slice(&tip);
    let added = unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool();
    TRAY_ICON_ADDED.store(added, Ordering::SeqCst);
    if !added {
        eprintln!("Could not add the SuperiorIsland notification-area icon.");
    }
    added
}

pub(crate) fn remove_tray_icon(hwnd: HWND) {
    if !TRAY_ICON_ADDED.swap(false, Ordering::SeqCst) {
        return;
    }
    let data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    };
    if !unsafe { Shell_NotifyIconW(NIM_DELETE, &data) }.as_bool() {
        eprintln!("Could not remove the SuperiorIsland notification-area icon.");
    }
}

pub(crate) unsafe fn show_tray_menu(hwnd: HWND) {
    MENU_OPEN.store(true, Ordering::SeqCst);
    let settings = settings_snapshot().unwrap_or_default();
    let expanded = EXPANDED.load(Ordering::SeqCst);
    let pinned = PINNED_EXPANDED.load(Ordering::SeqCst);
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            MENU_OPEN.store(false, Ordering::SeqCst);
            return;
        };

        let append_item = |target: HMENU, checked: bool, cmd: usize, title: &str| -> bool {
            let w = wstr(title);
            let flags = if checked {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            AppendMenuW(target, flags, cmd, PCWSTR(w.as_ptr())).is_ok()
        };
        let append_sub = |target: HMENU, sub: HMENU, title: &str| -> bool {
            let w = wstr(title);
            AppendMenuW(target, MF_POPUP, sub.0 as usize, PCWSTR(w.as_ptr())).is_ok()
        };

        let _ = append_item(
            menu,
            expanded,
            TRAY_FOCUS_COMMAND,
            if expanded {
                "Expand / Keep Open"
            } else {
                "Expand Island"
            },
        );
        let _ = append_item(menu, pinned, TRAY_PIN_COMMAND, "Pin Expanded (Stay Open)");
        let _ = append_item(
            menu,
            settings.hover_open,
            TRAY_HOVER_COMMAND,
            "Auto-Expand on Hover",
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        if let Ok(size_menu) = CreatePopupMenu() {
            for (idx, pct) in SCALE_PRESETS.iter().enumerate() {
                let tag = match pct {
                    85 => "Compact (85%)",
                    100 => "Standard (100%)",
                    115 => "Large (115%)",
                    _ => "Extra Large (130%)",
                };
                let _ = append_item(
                    size_menu,
                    settings.scale_percent == *pct,
                    MENU_SCALE_BASE + idx,
                    tag,
                );
            }
            let _ = append_sub(menu, size_menu, "Size");
        }

        if let Ok(theme_menu) = CreatePopupMenu() {
            let cur_preset = settings.theme.preset_name();
            for (idx, name) in theme::Theme::PRESET_NAMES.iter().enumerate() {
                let _ = append_item(
                    theme_menu,
                    cur_preset == Some(*name),
                    MENU_THEME_BASE + idx,
                    theme::Theme::display_label(name),
                );
            }
            let _ = append_sub(
                menu,
                theme_menu,
                &format!("Themes ({})", theme::Theme::PRESET_NAMES.len()),
            );
        }

        if let Ok(pill_menu) = CreatePopupMenu() {
            let active_mode = effective_pill_mode(&settings);
            for (idx, mode) in CollapsedPillMode::ALL.iter().enumerate() {
                let _ = append_item(
                    pill_menu,
                    active_mode == *mode,
                    MENU_PILL_MODE_BASE + idx,
                    mode.label(),
                );
            }
            let _ = append_sub(menu, pill_menu, "Collapsed Pill View");
        }

        if let Ok(gap_menu) = CreatePopupMenu() {
            for (idx, gap) in TOP_GAP_PRESETS.iter().enumerate() {
                let _ = append_item(
                    gap_menu,
                    settings.top_gap_dip == *gap,
                    MENU_TOP_GAP_BASE + idx,
                    &format!("{gap} DIP Space"),
                );
            }
            let _ = append_sub(menu, gap_menu, "Top Edge Spacing");
        }

        if let Ok(shape_menu) = CreatePopupMenu() {
            let shapes = [
                (OverlayShape::Pill, "Pill"),
                (OverlayShape::Rounded, "Rounded"),
                (OverlayShape::Floating, "Floating"),
                (OverlayShape::Notch, "Notch"),
                (OverlayShape::Square, "Square"),
            ];
            for (idx, (sh, label)) in shapes.iter().enumerate() {
                let _ = append_item(
                    shape_menu,
                    settings.shape == *sh,
                    MENU_SHAPE_BASE + idx,
                    label,
                );
            }
            let _ = append_sub(menu, shape_menu, "Shape");
        }

        if let Ok(mat_menu) = CreatePopupMenu() {
            let mats = [
                (BackdropMaterial::None, "Layered Glass"),
                (BackdropMaterial::Blur, "Frosted Blur"),
                (BackdropMaterial::Acrylic, "Acrylic"),
            ];
            for (idx, (m, label)) in mats.iter().enumerate() {
                let _ = append_item(
                    mat_menu,
                    settings.backdrop_material == *m,
                    MENU_BACKDROP_BASE + idx,
                    label,
                );
            }
            let _ = append_sub(menu, mat_menu, "Backdrop");
        }

        if let Ok(anim_menu) = CreatePopupMenu() {
            let styles = [
                (AnimationStyle::Fluid, "Fluid"),
                (AnimationStyle::Bouncy, "Bouncy"),
                (AnimationStyle::Snappy, "Snappy"),
                (AnimationStyle::Minimal, "Minimal"),
            ];
            for (idx, (st, label)) in styles.iter().enumerate() {
                let _ = append_item(
                    anim_menu,
                    settings.animation_style == *st,
                    MENU_ANIM_BASE + idx,
                    label,
                );
            }
            let _ = append_sub(menu, anim_menu, "Animation");
        }

        if let Ok(edge_menu) = CreatePopupMenu() {
            let edges = [
                (EdgePosition::Top, "Top Edge"),
                (EdgePosition::Bottom, "Bottom Edge"),
                (EdgePosition::Left, "Left Edge"),
                (EdgePosition::Right, "Right Edge"),
            ];
            for (idx, (ed, label)) in edges.iter().enumerate() {
                let _ = append_item(edge_menu, settings.edge == *ed, MENU_EDGE_BASE + idx, label);
            }
            let _ = append_sub(menu, edge_menu, "Dock Position");
        }

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = append_item(menu, false, TRAY_NOTES_COMMAND, "Notes & Tasks Editor...");
        let _ = append_item(
            menu,
            settings.water_reminder_enabled,
            TRAY_WATER_COMMAND,
            "Water Reminder (Hourly)",
        );
        let _ = append_item(
            menu,
            false,
            TRAY_LOOKUP_COMMAND,
            "Command & Lookup (Ctrl+Alt+Space)",
        );
        let _ = append_item(
            menu,
            settings.game_overlay_enabled,
            TRAY_GAME_HUD_COMMAND,
            "Game HUD Strip (Ctrl+Alt+G)",
        );
        let _ = append_item(
            menu,
            settings.click_through_collapsed,
            TRAY_CLICK_THROUGH_COMMAND,
            "Click-Through When Collapsed",
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = append_item(
            menu,
            false,
            TRAY_HIDE_ONLY_COMMAND,
            "Hide Island (Ctrl+Alt+D)",
        );
        let _ = append_item(
            menu,
            false,
            TRAY_REMOVE_STARTUP_QUIT_COMMAND,
            "Remove from Startup & Quit",
        );
        let _ = append_item(menu, false, TRAY_EXIT_COMMAND, "Quit SuperiorIsland");

        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, point.x, point.y, 0, hwnd, None);
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
    }
    MENU_OPEN.store(false, Ordering::SeqCst);
}
