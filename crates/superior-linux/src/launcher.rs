use std::path::{Path, PathBuf};
use superior_core::models::LaunchTarget;
use superior_core::shelf::ShelfItem;

pub fn strip_exec_field_codes(exec: &str) -> String {
    exec.split_whitespace()
        .filter(|tok| {
            !matches!(
                *tok,
                "%f" | "%F"
                    | "%u"
                    | "%U"
                    | "%d"
                    | "%D"
                    | "%n"
                    | "%N"
                    | "%i"
                    | "%c"
                    | "%k"
                    | "%v"
                    | "%m"
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn parse_desktop_entry(content: &str, _source_path: &Path) -> Option<LaunchTarget> {
    let mut in_main_section = false;
    let mut name: Option<String> = None;
    let mut exec: Option<String> = None;
    let mut hidden = false;
    let mut entry_type: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_main_section = line == "[Desktop Entry]";
            continue;
        }
        if !in_main_section {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        match key {
            "Type" => entry_type = Some(val.to_owned()),
            "Name" if name.is_none() => name = Some(val.to_owned()),
            "Exec" => exec = Some(strip_exec_field_codes(val)),
            "NoDisplay" | "Hidden" if val.eq_ignore_ascii_case("true") => hidden = true,
            _ => {}
        }
    }

    if hidden || entry_type.as_deref() != Some("Application") {
        return None;
    }
    let title = name?.trim().to_owned();
    let target = exec?.trim().to_owned();
    if title.is_empty() || target.is_empty() {
        return None;
    }
    Some(LaunchTarget {
        title,
        subtitle: "Application".to_owned(),
        target,
        kind_badge: "APP",
    })
}

#[cfg(target_os = "linux")]
pub fn scan_desktop_applications() -> Vec<LaunchTarget> {
    let mut dirs = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share/applications"));
    }
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Ok(raw) = std::fs::read_to_string(&path) else {
                continue;
            };
            if let Some(app) = parse_desktop_entry(&raw, &path)
                && !seen
                    .iter()
                    .any(|s: &String| s.eq_ignore_ascii_case(&app.title))
            {
                seen.push(app.title.clone());
                out.push(app);
                if out.len() >= 200 {
                    return out;
                }
            }
        }
    }
    out.sort_by_key(|a| a.title.to_lowercase());
    out
}

#[cfg(not(target_os = "linux"))]
pub fn scan_desktop_applications() -> Vec<LaunchTarget> {
    Vec::new()
}

#[cfg(target_os = "linux")]
pub fn launch_target_command(target: &str) -> bool {
    let mut parts = target.split_whitespace();
    let Some(bin) = parts.next() else {
        return false;
    };
    std::process::Command::new(bin).args(parts).spawn().is_ok()
}

#[cfg(target_os = "linux")]
pub fn open_shelf_item(item: &ShelfItem) -> bool {
    match item {
        ShelfItem::File(path) => std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .is_ok(),
        ShelfItem::Snippet(text) => crate::clipboard::write_os_clipboard_text(text),
        ShelfItem::Shortcut { target, .. } => launch_target_command(target),
    }
}

#[cfg(target_os = "linux")]
pub fn pick_shelf_files() -> Vec<PathBuf> {
    if let Ok(out) = std::process::Command::new("zenity")
        .args(["--file-selection", "--multiple", "--separator=\n"])
        .output()
        && out.status.success()
    {
        return String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| PathBuf::from(l.trim()))
            .filter(|p| !p.as_os_str().is_empty())
            .collect();
    }
    if let Ok(out) = std::process::Command::new("kdialog")
        .args(["--getopenfilename", ".", "--multiple", "--separate-output"])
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

#[cfg(not(target_os = "linux"))]
pub fn launch_target_command(_target: &str) -> bool {
    false
}

#[cfg(not(target_os = "linux"))]
pub fn open_shelf_item(_item: &ShelfItem) -> bool {
    false
}

#[cfg(not(target_os = "linux"))]
pub fn pick_shelf_files() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::{parse_desktop_entry, strip_exec_field_codes};
    use std::path::Path;

    #[test]
    fn desktop_entry_parser_extracts_visible_apps_and_strips_field_codes() {
        assert_eq!(
            strip_exec_field_codes("/usr/bin/firefox %u --private"),
            "/usr/bin/firefox --private"
        );
        let desktop = "\
[Desktop Entry]
Type=Application
Name=Firefox Web Browser
Exec=/usr/bin/firefox %u
NoDisplay=false
[Desktop Action new-window]
Name=New Window
Exec=/usr/bin/firefox --new-window
";
        let app = parse_desktop_entry(
            desktop,
            Path::new("/usr/share/applications/firefox.desktop"),
        )
        .unwrap();
        assert_eq!(app.title, "Firefox Web Browser");
        assert_eq!(app.target, "/usr/bin/firefox");

        let hidden = "[Desktop Entry]\nType=Application\nName=Hidden Helper\nExec=/bin/true\nNoDisplay=true\n";
        assert!(parse_desktop_entry(hidden, Path::new("hidden.desktop")).is_none());
    }
}
