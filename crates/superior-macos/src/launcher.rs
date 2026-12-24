use std::path::{Path, PathBuf};
use superior_core::models::LaunchTarget;
use superior_core::shelf::ShelfItem;

pub fn strip_app_bundle_name(path: &Path) -> Option<String> {
    if path.extension().and_then(|e| e.to_str()) != Some("app") {
        return None;
    }
    let stem = path.file_stem()?.to_str()?.trim();
    if stem.is_empty() {
        None
    } else {
        Some(stem.to_owned())
    }
}

#[cfg(target_os = "macos")]
pub fn scan_macos_applications() -> Vec<LaunchTarget> {
    let mut dirs = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/Applications/Utilities"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Applications/Utilities"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join("Applications"));
    }
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(title) = strip_app_bundle_name(&path)
                && !seen.iter().any(|s: &String| s.eq_ignore_ascii_case(&title))
            {
                seen.push(title.clone());
                out.push(LaunchTarget {
                    title,
                    subtitle: "macOS Application".to_owned(),
                    target: path.to_string_lossy().into_owned(),
                    kind_badge: "APP",
                });
            }
        }
    }
    out.sort_by_key(|a| a.title.to_lowercase());
    out.truncate(200);
    out
}

#[cfg(not(target_os = "macos"))]
pub fn scan_macos_applications() -> Vec<LaunchTarget> {
    Vec::new()
}

#[cfg(target_os = "macos")]
pub fn launch_target_command(target: &str) -> bool {
    std::process::Command::new("open")
        .arg(target)
        .spawn()
        .is_ok()
}

#[cfg(target_os = "macos")]
pub fn open_shelf_item(item: &ShelfItem) -> bool {
    match item {
        ShelfItem::File(path) => std::process::Command::new("open").arg(path).spawn().is_ok(),
        ShelfItem::Snippet(text) => crate::clipboard::write_os_clipboard_text(text),
        ShelfItem::Shortcut { target, .. } => launch_target_command(target),
    }
}

#[cfg(target_os = "macos")]
pub fn pick_shelf_files() -> Vec<PathBuf> {
    let script = "set chosen to choose file with multiple selections allowed\nset out to \"\"\nrepeat with f in chosen\nset out to out & POSIX path of f & linefeed\nend repeat\nreturn out";
    if let Ok(out) = std::process::Command::new("osascript")
        .args(["-e", script])
        .output()
        && out.status.success()
    {
        return String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| PathBuf::from(l.trim()))
            .filter(|p| !p.as_os_str().is_empty())
            .collect();
    }
    Vec::new()
}

#[cfg(not(target_os = "macos"))]
pub fn launch_target_command(_target: &str) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn open_shelf_item(_item: &ShelfItem) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn pick_shelf_files() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::strip_app_bundle_name;
    use std::path::Path;

    #[test]
    fn app_bundle_stem_extractor_handles_valid_and_non_app_paths() {
        assert_eq!(
            strip_app_bundle_name(Path::new("/Applications/Visual Studio Code.app")).as_deref(),
            Some("Visual Studio Code")
        );
        assert_eq!(
            strip_app_bundle_name(Path::new("/Applications/Utilities")),
            None
        );
    }
}
