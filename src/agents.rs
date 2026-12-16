use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const ACTIVE_WINDOW_SECS: u64 = 120;
const IDLE_WINDOW_SECS: u64 = 1_800;
const MAX_SCAN_ENTRIES: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AgentStatus {
    Active,
    Idle,
    Inactive,
}

impl AgentStatus {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Idle => "IDLE",
            Self::Inactive => "OFF",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AgentEntry {
    pub name: String,
    pub status: AgentStatus,
    pub age_label: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AgentsSnapshot {
    pub enabled: bool,
    pub entries: Vec<AgentEntry>,
}

/// Passive metadata-only sampler for local AI coding tools (`~/.claude`, `~/.codex`).
/// Disabled by default; never opens prompts or transcript contents and makes zero network calls.
pub fn sample_local_agents(enabled: bool) -> AgentsSnapshot {
    if !enabled {
        return AgentsSnapshot::default();
    }
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let Some(home) = home else {
        return AgentsSnapshot {
            enabled: true,
            entries: Vec::new(),
        };
    };
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let roots = [
        ("Claude Code", home.join(".claude")),
        ("Codex CLI", home.join(".codex")),
    ];
    let entries = roots
        .into_iter()
        .filter_map(|(label, root)| scan_agent_root(label, &root, now_unix))
        .collect();

    AgentsSnapshot {
        enabled: true,
        entries,
    }
}

pub fn classify_agent_activity(age_secs: Option<u64>) -> (AgentStatus, String) {
    match age_secs {
        None => (AgentStatus::Inactive, "--".to_owned()),
        Some(secs) if secs <= ACTIVE_WINDOW_SECS => {
            let age = if secs < 60 {
                format!("{secs}s")
            } else {
                format!("{}m", secs / 60)
            };
            (AgentStatus::Active, age)
        }
        Some(secs) if secs <= IDLE_WINDOW_SECS => (AgentStatus::Idle, format!("{}m", secs / 60)),
        Some(secs) if secs < 86_400 => (AgentStatus::Inactive, format!("{}h", secs / 3_600)),
        Some(secs) => (AgentStatus::Inactive, format!("{}d", secs / 86_400)),
    }
}

fn scan_agent_root(label: &str, root: &Path, now_unix: u64) -> Option<AgentEntry> {
    if !root.exists() {
        return None;
    }
    let latest_secs = latest_modified_unix(root, 0)?;
    let age_secs = now_unix.saturating_sub(latest_secs);
    let (status, age_label) = classify_agent_activity(Some(age_secs));
    Some(AgentEntry {
        name: label.to_owned(),
        status,
        age_label,
    })
}

fn latest_modified_unix(dir: &Path, depth: u8) -> Option<u64> {
    let mut best = dir
        .metadata()
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs());

    if depth >= 2 {
        return best;
    }

    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.take(MAX_SCAN_ENTRIES).flatten() {
        let path = entry.path();
        let candidate = if path.is_dir() {
            latest_modified_unix(&path, depth + 1)
        } else {
            entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
        };
        if let Some(secs) = candidate {
            best = Some(best.map_or(secs, |cur| cur.max(secs)));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::{AgentStatus, classify_agent_activity, sample_local_agents, scan_agent_root};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn disabled_agents_monitor_returns_empty_without_scanning() {
        let snap = sample_local_agents(false);
        assert!(!snap.enabled);
        assert!(snap.entries.is_empty());
    }

    #[test]
    fn activity_classifier_distinguishes_active_idle_and_inactive() {
        assert_eq!(classify_agent_activity(Some(25)).0, AgentStatus::Active);
        assert_eq!(classify_agent_activity(Some(600)).0, AgentStatus::Idle);
        assert_eq!(
            classify_agent_activity(Some(7_200)).0,
            AgentStatus::Inactive
        );
        assert_eq!(classify_agent_activity(None).0, AgentStatus::Inactive);
    }

    #[test]
    fn directory_timestamp_scan_detects_recent_activity_safely() {
        let unique = format!(
            "superior_agents_test_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("state.json"), b"{}").unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let entry = scan_agent_root("Test Agent", &dir, now).unwrap();
        assert_eq!(entry.name, "Test Agent");
        assert_eq!(entry.status, AgentStatus::Active);

        let _ = fs::remove_dir_all(&dir);
    }
}
