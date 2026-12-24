use std::path::{Path, PathBuf};

const LAUNCH_AGENT_LABEL: &str = "com.aaradhysingh.superiorisland";

pub fn render_launch_agent_plist(exec_path: &Path) -> String {
    let escaped = exec_path
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>{LAUNCH_AGENT_LABEL}</string>\n  <key>ProgramArguments</key>\n  <array>\n    <string>{escaped}</string>\n  </array>\n  <key>RunAtLoad</key>\n  <true/>\n</dict>\n</plist>\n"
    )
}

pub fn launch_agent_path() -> PathBuf {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{LAUNCH_AGENT_LABEL}.plist"))
}

pub fn is_enabled() -> bool {
    launch_agent_path().exists()
}

pub fn set_enabled(enabled: bool) -> std::io::Result<()> {
    let path = launch_agent_path();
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
    std::fs::write(&path, render_launch_agent_plist(&exe))
}

#[cfg(test)]
mod tests {
    use super::render_launch_agent_plist;
    use std::path::Path;

    #[test]
    fn launch_agent_plist_contains_label_executable_and_run_at_load() {
        let plist = render_launch_agent_plist(Path::new(
            "/Applications/SuperiorIsland.app/Contents/MacOS/superior-island",
        ));
        assert!(plist.contains("com.aaradhysingh.superiorisland"));
        assert!(plist.contains("<key>RunAtLoad</key>"));
        assert!(plist.contains(
            "<string>/Applications/SuperiorIsland.app/Contents/MacOS/superior-island</string>"
        ));
    }
}
