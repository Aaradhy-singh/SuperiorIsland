use std::path::{Path, PathBuf};

pub fn escape_desktop_exec_path(exec_path: &Path) -> String {
    let raw = exec_path.to_string_lossy();
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' | '"' | '$' | '`' => {
                out.push('\\');
                out.push(ch);
            }
            '%' => out.push_str("%%"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn render_desktop_autostart(exec_path: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=SuperiorIsland\nComment=Privacy-first Dynamic Island overlay\nExec=\"{}\"\nTerminal=false\nCategories=Utility;\nX-GNOME-Autostart-enabled=true\n",
        escape_desktop_exec_path(exec_path)
    )
}

pub fn desktop_entry_path() -> PathBuf {
    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|home| PathBuf::from(home).join(".config"))
        })
        .unwrap_or_else(std::env::temp_dir);
    config_home
        .join("autostart")
        .join("superior-island.desktop")
}

pub fn is_enabled() -> bool {
    desktop_entry_path().exists()
}

pub fn set_enabled(enabled: bool) -> std::io::Result<()> {
    let path = desktop_entry_path();
    if !enabled {
        match std::fs::remove_file(&path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        }
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("superior-island"));
    std::fs::write(&path, render_desktop_autostart(&exe))
}

#[cfg(test)]
mod tests {
    use super::render_desktop_autostart;
    use std::path::Path;

    #[test]
    fn renders_valid_xdg_autostart_desktop_entry() {
        let content = render_desktop_autostart(Path::new("/usr/local/bin/superior-island"));
        assert!(content.contains("[Desktop Entry]"));
        assert!(content.contains("Type=Application"));
        assert!(content.contains("Exec=\"/usr/local/bin/superior-island\""));

        let quoted = render_desktop_autostart(Path::new("/opt/My \"App\"/%dir/superior-island"));
        assert!(quoted.contains("Exec=\"/opt/My \\\"App\\\"/%%dir/superior-island\""));
    }
}
