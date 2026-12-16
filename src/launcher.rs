//! Offline Start Menu & Windows Settings launcher (zero telemetry, zero network).

use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

const MAX_INDEXED_ENTRIES: usize = 250;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaunchTarget {
    pub title: String,
    pub subtitle: String,
    pub target: String,
    pub kind_badge: &'static str,
}

const BUILTIN_TARGETS: &[(&str, &str, &str, &str)] = &[
    (
        "Display Settings",
        "Windows Settings -> Display",
        "ms-settings:display",
        "SET",
    ),
    (
        "Sound Settings",
        "Windows Settings -> Sound",
        "ms-settings:sound",
        "SET",
    ),
    (
        "Bluetooth Settings",
        "Windows Settings -> Bluetooth",
        "ms-settings:bluetooth",
        "SET",
    ),
    (
        "Wi-Fi Settings",
        "Windows Settings -> Network",
        "ms-settings:network-wifi",
        "SET",
    ),
    (
        "Night Light Settings",
        "Windows Settings -> Night light",
        "ms-settings:nightlight",
        "SET",
    ),
    (
        "Focus Assist",
        "Windows Settings -> Focus",
        "ms-settings:quiethours",
        "SET",
    ),
    (
        "Battery & Power",
        "Windows Settings -> Power",
        "ms-settings:powersleep",
        "SET",
    ),
    (
        "Windows Update",
        "Windows Settings -> Update",
        "ms-settings:windowsupdate",
        "SET",
    ),
    (
        "Apps & Features",
        "Windows Settings -> Installed apps",
        "ms-settings:appsfeatures",
        "SET",
    ),
    (
        "Privacy & Security",
        "Windows Settings -> Privacy",
        "ms-settings:privacy",
        "SET",
    ),
    ("Task Manager", "System utility", "taskmgr.exe", "APP"),
    ("Windows Terminal", "Command shell", "wt.exe", "APP"),
    ("Command Prompt", "cmd.exe", "cmd.exe", "APP"),
    ("PowerShell", "powershell.exe", "powershell.exe", "APP"),
    ("Notepad", "Text editor", "notepad.exe", "APP"),
    ("Calculator", "calc.exe", "calc.exe", "APP"),
    ("File Explorer", "explorer.exe", "explorer.exe", "APP"),
];

pub fn build_launch_index() -> Vec<LaunchTarget> {
    let mut items: Vec<LaunchTarget> = BUILTIN_TARGETS
        .iter()
        .map(|(title, sub, target, badge)| LaunchTarget {
            title: (*title).to_owned(),
            subtitle: (*sub).to_owned(),
            target: (*target).to_owned(),
            kind_badge: badge,
        })
        .collect();

    for root in start_menu_roots() {
        scan_start_menu(&root, 0, &mut items);
        if items.len() >= MAX_INDEXED_ENTRIES {
            break;
        }
    }
    items
}

fn start_menu_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(app_data) = std::env::var_os("APPDATA") {
        roots.push(
            PathBuf::from(app_data)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Some(prog_data) = std::env::var_os("ProgramData") {
        roots.push(
            PathBuf::from(prog_data)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    roots
}

fn scan_start_menu(dir: &Path, depth: u8, out: &mut Vec<LaunchTarget>) {
    if depth > 3 || out.len() >= MAX_INDEXED_ENTRIES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_INDEXED_ENTRIES {
            break;
        }
        let path = entry.path();
        if path.is_dir() {
            scan_start_menu(&path, depth + 1, out);
            continue;
        }
        let Some(ext) = path.extension().and_then(OsStr::to_str) else {
            continue;
        };
        if !ext.eq_ignore_ascii_case("lnk") && !ext.eq_ignore_ascii_case("url") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(OsStr::to_str) else {
            continue;
        };
        let lower = stem.to_ascii_lowercase();
        if lower.contains("uninstall") || lower.contains("readme") || lower.contains("help") {
            continue;
        }
        if out.iter().any(|e| e.title.eq_ignore_ascii_case(stem)) {
            continue;
        }
        out.push(LaunchTarget {
            title: stem.to_owned(),
            subtitle: "Start Menu".to_owned(),
            target: path.to_string_lossy().into_owned(),
            kind_badge: "APP",
        });
    }
}

/// Ranks launcher targets against `query` cleanly (exact prefix > word match > substring).
pub fn search_targets(index: &[LaunchTarget], query: &str, limit: usize) -> Vec<LaunchTarget> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return index.iter().take(limit).cloned().collect();
    }
    let mut scored: Vec<(i32, &LaunchTarget)> = index
        .iter()
        .filter_map(|item| {
            let t = item.title.to_ascii_lowercase();
            let s = item.subtitle.to_ascii_lowercase();
            let score = if t == q {
                100
            } else if t.starts_with(&q) {
                80
            } else if t.contains(&q) {
                60
            } else if s.contains(&q) {
                35
            } else {
                return None;
            };
            Some((score, item))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, item)| item.clone())
        .collect()
}

pub fn execute_target(target: &str) -> bool {
    let wide: Vec<u16> = OsStr::new(target)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let res = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    (res.0 as usize) > 32
}

#[cfg(test)]
mod tests {
    use super::{LaunchTarget, build_launch_index, search_targets};

    #[test]
    fn launcher_ranks_prefix_matches_first_and_includes_windows_settings() {
        let index = build_launch_index();
        assert!(!index.is_empty());

        let synthetic = vec![
            LaunchTarget {
                title: "My Display Calibrator".to_owned(),
                subtitle: "Start Menu".to_owned(),
                target: "cal.exe".to_owned(),
                kind_badge: "APP",
            },
            LaunchTarget {
                title: "Display Settings".to_owned(),
                subtitle: "Windows Settings".to_owned(),
                target: "ms-settings:display".to_owned(),
                kind_badge: "SET",
            },
        ];
        let results = search_targets(&synthetic, "disp", 5);
        assert_eq!(results[0].title, "Display Settings");
        assert_eq!(results[1].title, "My Display Calibrator");
    }
}
