use serde_json::Value;
use std::collections::VecDeque;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

pub const MAX_RECENT_LOOKUPS: usize = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LookupStatus {
    Idle,
    Loading,
    Found,
    NotFound,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LookupHistoryEntry {
    pub query: String,
    pub title: String,
    pub subtitle: String,
    pub definition: String,
    pub source: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LookupSnapshot {
    pub status: LookupStatus,
    pub query: String,
    pub title: String,
    pub subtitle: String,
    pub definition: String,
    pub example: String,
    pub source: String,
    pub recent: Vec<LookupHistoryEntry>,
}

impl Default for LookupSnapshot {
    fn default() -> Self {
        Self {
            status: LookupStatus::Idle,
            query: String::new(),
            title: String::new(),
            subtitle: String::new(),
            definition: String::new(),
            example: String::new(),
            source: String::new(),
            recent: Vec::new(),
        }
    }
}

enum WorkerCommand {
    Query(String),
    ClearHistory,
    ResetView,
    Shutdown,
}

pub struct LookupClient {
    sender: Sender<WorkerCommand>,
    snapshot: Arc<Mutex<LookupSnapshot>>,
}

impl LookupClient {
    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(LookupSnapshot::default()));
        let worker_snapshot = Arc::clone(&snapshot);

        let worker = crate::modules::spawn_isolated_worker(
            "lookup",
            "superior-lookup",
            notify_hwnd,
            notify_message,
            move || {
                let mut recent: VecDeque<LookupHistoryEntry> = VecDeque::new();

                while let Ok(cmd) = receiver.recv() {
                    match cmd {
                        WorkerCommand::ClearHistory => {
                            recent.clear();
                            crate::modules::publish_if_changed(
                                &worker_snapshot,
                                LookupSnapshot::default(),
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        WorkerCommand::ResetView => {
                            let next = LookupSnapshot {
                                recent: recent.iter().cloned().collect(),
                                ..LookupSnapshot::default()
                            };
                            crate::modules::publish_if_changed(
                                &worker_snapshot,
                                next,
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        WorkerCommand::Query(raw_query) => {
                            let query = normalize_query(&raw_query);
                            if query.is_empty() {
                                continue;
                            }

                            crate::modules::publish_if_changed(
                                &worker_snapshot,
                                LookupSnapshot {
                                    status: LookupStatus::Loading,
                                    query: query.clone(),
                                    recent: recent.iter().cloned().collect(),
                                    ..LookupSnapshot::default()
                                },
                                notify_hwnd,
                                notify_message,
                            );

                            let result = run_lookup(&query);
                            if result.status == LookupStatus::Found {
                                recent.retain(|item| !item.query.eq_ignore_ascii_case(&query));
                                if recent.len() >= MAX_RECENT_LOOKUPS {
                                    recent.pop_back();
                                }
                                recent.push_front(LookupHistoryEntry {
                                    query: query.clone(),
                                    title: result.title.clone(),
                                    subtitle: result.subtitle.clone(),
                                    definition: result.definition.clone(),
                                    source: result.source.clone(),
                                });
                            }

                            let mut published = result;
                            published.recent = recent.iter().cloned().collect();
                            crate::modules::publish_if_changed(
                                &worker_snapshot,
                                published,
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        WorkerCommand::Shutdown => break,
                    }
                }
            },
        );

        (Self { sender, snapshot }, worker)
    }

    /// Submits an explicit user query (no network call is ever made before this).
    pub fn lookup(&self, query: &str) {
        let normalized = normalize_query(query);
        if !normalized.is_empty() {
            let _ = self.sender.send(WorkerCommand::Query(normalized));
        }
    }

    pub fn clear_history(&self) {
        let _ = self.sender.send(WorkerCommand::ClearHistory);
    }

    pub fn reset_view(&self) {
        let _ = self.sender.send(WorkerCommand::ResetView);
    }

    pub fn snapshot(&self) -> LookupSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }
}

pub fn normalize_query(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_matches(|ch: char| ch.is_ascii_punctuation() && ch != '+' && ch != '#');
    let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(80).collect()
}

pub fn parse_dictionary_json(raw: &str, query: &str) -> Option<LookupSnapshot> {
    let root: Value = serde_json::from_str(raw).ok()?;
    let entry = root.as_array()?.first()?;
    let title = entry.get("word")?.as_str()?.trim().to_string();

    let phonetic = entry
        .get("phonetic")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            entry
                .get("phonetics")
                .and_then(Value::as_array)
                .and_then(|arr| {
                    arr.iter()
                        .filter_map(|p| p.get("text").and_then(Value::as_str))
                        .find(|s| !s.trim().is_empty())
                })
        })
        .unwrap_or("");

    let meaning = entry.get("meanings")?.as_array()?.first()?;
    let pos = meaning
        .get("partOfSpeech")
        .and_then(Value::as_str)
        .unwrap_or("");
    let def_obj = meaning.get("definitions")?.as_array()?.first()?;
    let definition = def_obj.get("definition")?.as_str()?.trim().to_string();
    let example = def_obj
        .get("example")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let subtitle = match (phonetic.is_empty(), pos.is_empty()) {
        (false, false) => format!("{phonetic} · {pos}"),
        (false, true) => phonetic.to_string(),
        (true, false) => pos.to_string(),
        (true, true) => String::new(),
    };

    Some(LookupSnapshot {
        status: LookupStatus::Found,
        query: query.to_string(),
        title,
        subtitle,
        definition,
        example,
        source: "Dictionary".to_string(),
        recent: Vec::new(),
    })
}

pub fn parse_wikipedia_json(raw: &str, query: &str) -> Option<LookupSnapshot> {
    let val: Value = serde_json::from_str(raw).ok()?;
    if val.get("type").and_then(Value::as_str)
        == Some("https://mediawiki.org/wiki/HyperSwitch/errors/not_found")
    {
        return None;
    }
    let title = val.get("title")?.as_str()?.trim().to_string();
    let extract = val.get("extract")?.as_str()?.trim().to_string();
    if title.is_empty() || extract.is_empty() {
        return None;
    }
    let subtitle = val
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    Some(LookupSnapshot {
        status: LookupStatus::Found,
        query: query.to_string(),
        title,
        subtitle,
        definition: extract,
        example: String::new(),
        source: "Wikipedia".to_string(),
        recent: Vec::new(),
    })
}

fn run_lookup(query: &str) -> LookupSnapshot {
    // Try dictionary first for single words.
    if !query.contains(' ') && query.len() <= 40 {
        let path = format!("/api/v2/entries/en/{}", crate::net::url_encode(query));
        if let Some(raw) = crate::net::https_get_json("api.dictionaryapi.dev", &path)
            && let Some(found) = parse_dictionary_json(&raw, query)
        {
            return found;
        }
    }

    let wiki_title = query.replace(' ', "_");
    let wiki_path = format!(
        "/api/rest_v1/page/summary/{}",
        crate::net::url_encode(&wiki_title)
    );
    if let Some(raw) = crate::net::https_get_json("en.wikipedia.org", &wiki_path)
        && let Some(found) = parse_wikipedia_json(&raw, query)
    {
        return found;
    }

    LookupSnapshot {
        status: LookupStatus::NotFound,
        query: query.to_string(),
        ..LookupSnapshot::default()
    }
}

#[cfg(test)]
mod tests {
    use super::{LookupStatus, normalize_query, parse_dictionary_json, parse_wikipedia_json};

    #[test]
    fn normalize_query_trims_punctuation_and_whitespace() {
        assert_eq!(normalize_query("  \"ephemeral,\"  "), "ephemeral");
        assert_eq!(normalize_query("Rust   programming"), "Rust programming");
        assert_eq!(normalize_query("..."), "");
    }

    #[test]
    fn dictionary_and_wikipedia_json_parse_expected_fields() {
        let dict_raw = r#"[{"word":"serendipity","phonetic":"/ˌsɛrənˈdɪpɪti/","meanings":[{"partOfSpeech":"noun","definitions":[{"definition":"Finding good things by chance.","example":"It was pure serendipity."}]}]}]"#;
        let dict = parse_dictionary_json(dict_raw, "serendipity").expect("dict");
        assert_eq!(dict.status, LookupStatus::Found);
        assert_eq!(dict.title, "serendipity");
        assert_eq!(dict.subtitle, "/ˌsɛrənˈdɪpɪti/ · noun");
        assert_eq!(dict.example, "It was pure serendipity.");
        assert_eq!(dict.source, "Dictionary");

        let wiki_raw = r#"{"title":"Rust (programming language)","description":"General-purpose programming language","extract":"Rust is a multi-paradigm systems language."}"#;
        let wiki = parse_wikipedia_json(wiki_raw, "Rust programming language").expect("wiki");
        assert_eq!(wiki.status, LookupStatus::Found);
        assert_eq!(wiki.source, "Wikipedia");
        assert_eq!(wiki.subtitle, "General-purpose programming language");
    }
}
