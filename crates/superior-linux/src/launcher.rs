use std::path::{Path, PathBuf};
use superior_core::models::LaunchTarget;
use superior_core::shelf::ShelfItem;

pub fn tokenize_desktop_exec(exec: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_tok = false;
    let mut quote: Option<char> = None;
    let mut chars = exec.chars().peekable();

    while let Some(ch) = chars.next() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                } else if q == '"'
                    && ch == '\\'
                    && let Some(&next) = chars.peek()
                {
                    chars.next();
                    cur.push(next);
                } else {
                    cur.push(ch);
                }
            }
            None => {
                if ch.is_whitespace() {
                    if in_tok {
                        tokens.push(std::mem::take(&mut cur));
                        in_tok = false;
                    }
                } else if ch == '"' || ch == '\'' {
                    quote = Some(ch);
                    in_tok = true;
                } else if ch == '\\'
                    && let Some(&next) = chars.peek()
                {
                    chars.next();
                    cur.push(next);
                    in_tok = true;
                } else {
                    cur.push(ch);
                    in_tok = true;
                }
            }
        }
    }
    if in_tok {
        tokens.push(cur);
    }
    tokens
}

pub fn strip_exec_field_codes(exec: &str) -> String {
    tokenize_desktop_exec(exec)
        .into_iter()
        .filter(|tok| {
            !matches!(
                tok.as_str(),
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
        .map(|tok| {
            let unescaped = tok.replace("%%", "%");
            if unescaped.chars().any(char::is_whitespace) || unescaped.contains('"') {
                format!(
                    "\"{}\"",
                    unescaped.replace('\\', "\\\\").replace('"', "\\\"")
                )
            } else {
                unescaped
            }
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
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let h = PathBuf::from(&home);
        dirs.push(h.join(".local/share/applications"));
        dirs.push(h.join(".local/share/flatpak/exports/share/applications"));
    }
    if let Some(xdg_home) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(xdg_home).join("applications"));
    }
    if let Some(xdg_dirs) = std::env::var_os("XDG_DATA_DIRS").filter(|v| !v.is_empty()) {
        for base in std::env::split_paths(&xdg_dirs) {
            dirs.push(base.join("applications"));
        }
    }
    for fixed in [
        "/usr/share/applications",
        "/usr/local/share/applications",
        "/var/lib/flatpak/exports/share/applications",
        "/var/lib/snapd/desktop/applications",
    ] {
        let p = PathBuf::from(fixed);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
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
            }
        }
    }
    out.sort_by_key(|a| a.title.to_lowercase());
    out.truncate(200);
    out
}

#[cfg(not(target_os = "linux"))]
pub fn scan_desktop_applications() -> Vec<LaunchTarget> {
    Vec::new()
}

#[cfg(target_os = "linux")]
pub fn launch_target_command(target: &str) -> bool {
    let tokens = tokenize_desktop_exec(target);
    let Some(bin) = tokens.first() else {
        return false;
    };
    let mut args = tokens[1..].iter();
    if bin == "env" || bin.ends_with("/env") {
        let mut cmd_args = Vec::new();
        let mut envs = Vec::new();
        let mut found_bin: Option<&str> = None;
        for tok in args {
            if found_bin.is_none()
                && let Some((k, v)) = tok.split_once('=')
                && !k.is_empty()
            {
                envs.push((k, v));
                continue;
            }
            if found_bin.is_none() {
                found_bin = Some(tok.as_str());
            } else {
                cmd_args.push(tok.as_str());
            }
        }
        let Some(real_bin) = found_bin else {
            return false;
        };
        let mut cmd = std::process::Command::new(real_bin);
        for (k, v) in envs {
            cmd.env(k, v);
        }
        return cmd.args(cmd_args).spawn().is_ok();
    }
    std::process::Command::new(bin)
        .args(args.by_ref())
        .spawn()
        .is_ok()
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
    use super::{parse_desktop_entry, strip_exec_field_codes, tokenize_desktop_exec};
    use std::path::Path;

    #[test]
    fn desktop_entry_parser_extracts_visible_apps_and_strips_field_codes() {
        assert_eq!(
            strip_exec_field_codes("/usr/bin/firefox %u --private"),
            "/usr/bin/firefox --private"
        );
        let quoted = strip_exec_field_codes("\"/opt/My App/app\" --flag=\"a b\" %U");
        assert_eq!(
            tokenize_desktop_exec(&quoted),
            vec!["/opt/My App/app", "--flag=a b"]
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
