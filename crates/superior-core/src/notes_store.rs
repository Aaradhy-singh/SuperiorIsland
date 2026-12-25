use crate::settings::Settings;
use std::fs;
use std::path::{Path, PathBuf};

pub const MAX_NOTE_BYTES: usize = 8_192;
pub const MAX_NOTE_CHARS: usize = 4_096;
const SECTION_PREFIX: &str = "=== NOTE: ";
const SECTION_SUFFIX: &str = " ===";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NoteDocument {
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NotesStore {
    pub notes: Vec<NoteDocument>,
    pub load_error: bool,
}

pub fn notes_file_path() -> PathBuf {
    Settings::dir().join("notes.txt")
}

pub fn within_notes_limits(text: &str) -> bool {
    text.len() <= MAX_NOTE_BYTES && text.encode_utf16().count() <= MAX_NOTE_CHARS
}

pub fn parse_notes_text(raw: &str) -> Vec<NoteDocument> {
    let mut notes = Vec::new();
    let mut cur_title: Option<String> = None;
    let mut cur_lines: Vec<&str> = Vec::new();
    let mut saw_headers = false;

    for line in raw.lines() {
        let trimmed = line.trim_end_matches('\r');
        if let Some(rest) = trimmed.strip_prefix(SECTION_PREFIX)
            && let Some(title) = rest.strip_suffix(SECTION_SUFFIX)
        {
            if let Some(t) = cur_title.take() {
                notes.push(NoteDocument {
                    title: t,
                    body: cur_lines.join("\n").trim_end_matches('\n').to_owned(),
                });
            }
            cur_lines.clear();
            let clean = title.trim();
            cur_title = Some(if clean.is_empty() {
                "Note".to_owned()
            } else {
                clean.to_owned()
            });
            saw_headers = true;
        } else if cur_title.is_some() {
            cur_lines.push(trimmed);
        }
    }
    if let Some(t) = cur_title.take() {
        notes.push(NoteDocument {
            title: t,
            body: cur_lines.join("\n").trim_end_matches('\n').to_owned(),
        });
    }
    if saw_headers {
        return notes;
    }

    let plain = raw.trim_end_matches(['\r', '\n']);
    if plain.is_empty() {
        return Vec::new();
    }
    let first_line = plain.lines().next().unwrap_or("Quick Note").trim();
    let title: String = if first_line.is_empty() {
        "Quick Note".to_owned()
    } else {
        first_line.chars().take(28).collect()
    };
    vec![NoteDocument {
        title,
        body: plain.to_owned(),
    }]
}

pub fn serialize_notes(notes: &[NoteDocument]) -> String {
    if notes.is_empty() {
        return String::new();
    }
    let mut out = Vec::with_capacity(notes.len());
    for note in notes {
        let safe_title: String = note
            .title
            .replace(['\r', '\n'], " ")
            .trim()
            .chars()
            .take(40)
            .collect();
        let header_title = if safe_title.is_empty() {
            "Quick Note"
        } else {
            &safe_title
        };
        let body = note.body.trim_end_matches(['\r', '\n']);
        out.push(format!(
            "{SECTION_PREFIX}{header_title}{SECTION_SUFFIX}\n{body}"
        ));
    }
    out.join("\n\n")
}

impl NotesStore {
    pub fn load_default() -> Self {
        Self::load_from(&notes_file_path())
    }

    pub fn load_from(path: &Path) -> Self {
        match fs::read(path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(text) => Self {
                    notes: parse_notes_text(&text),
                    load_error: false,
                },
                Err(_) => Self {
                    notes: Vec::new(),
                    load_error: true,
                },
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self {
                notes: Vec::new(),
                load_error: false,
            },
            Err(_) => Self {
                notes: Vec::new(),
                load_error: true,
            },
        }
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if self.load_error {
            return Err("Refusing to overwrite notes after read error.".to_owned());
        }
        let text = serialize_notes(&self.notes);
        if !within_notes_limits(&text) {
            return Err("Notes exceed 4096 UTF-16 units / 8 KiB cap.".to_owned());
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(path, text.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn create_note(&mut self, title: &str, body: &str) -> Result<usize, &'static str> {
        let clean_body = body.trim();
        let clean_title = title.replace(['\r', '\n'], " ").trim().to_owned();
        if clean_title.is_empty() && clean_body.is_empty() {
            return Err("Enter note text first.");
        }
        let derived_title = if clean_title.is_empty() {
            clean_body
                .lines()
                .next()
                .unwrap_or("Quick Note")
                .trim()
                .chars()
                .take(28)
                .collect()
        } else {
            clean_title.chars().take(40).collect()
        };
        let mut next = self.notes.clone();
        next.insert(
            0,
            NoteDocument {
                title: derived_title,
                body: clean_body.to_owned(),
            },
        );
        let serialized = serialize_notes(&next);
        if !within_notes_limits(&serialized) {
            return Err("Notes exceed 4096 UTF-16 units / 8 KiB cap.");
        }
        self.notes = next;
        Ok(0)
    }

    pub fn update_note(&mut self, idx: usize, body: &str) -> Result<(), &'static str> {
        if idx >= self.notes.len() {
            return Err("Note index out of range.");
        }
        let mut next = self.notes.clone();
        let clean_body = body.trim_end_matches(['\r', '\n']).to_owned();
        next[idx].body = clean_body.clone();
        if let Some(first) = clean_body.lines().next().map(str::trim)
            && !first.is_empty()
        {
            next[idx].title = first.chars().take(28).collect();
        }
        let serialized = serialize_notes(&next);
        if !within_notes_limits(&serialized) {
            return Err("Notes exceed 4096 UTF-16 units / 8 KiB cap.");
        }
        self.notes = next;
        Ok(())
    }

    pub fn delete_note(&mut self, idx: usize) -> bool {
        if idx >= self.notes.len() {
            return false;
        }
        self.notes.remove(idx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{NotesStore, parse_notes_text, serialize_notes};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn notes_store_creates_edits_deletes_and_handles_legacy_plain_files() {
        let legacy = parse_notes_text("Grocery list\nMilk\nEggs\n");
        assert_eq!(legacy.len(), 1);
        assert_eq!(legacy[0].title, "Grocery list");
        assert_eq!(legacy[0].body, "Grocery list\nMilk\nEggs");

        let unique = format!(
            "superior_notes_test_{}_{}.txt",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let path = std::env::temp_dir().join(unique);
        let _ = fs::remove_file(&path);

        let mut store = NotesStore::load_from(&path);
        assert!(!store.load_error);
        assert!(store.notes.is_empty());
        assert!(store.create_note("", "   ").is_err());

        let idx = store
            .create_note("Design Ideas", "Blur glass\n30fps cap")
            .unwrap();
        assert_eq!(idx, 0);
        store.update_note(0, "Updated note\nLine 2").unwrap();
        store.save_to(&path).unwrap();

        let reloaded = NotesStore::load_from(&path);
        assert_eq!(reloaded.notes.len(), 1);
        assert_eq!(reloaded.notes[0].title, "Updated note");
        assert!(serialize_notes(&reloaded.notes).contains("=== NOTE: Updated note ==="));

        let mut rm = reloaded;
        assert!(rm.delete_note(0));
        rm.save_to(&path).unwrap();
        assert!(NotesStore::load_from(&path).notes.is_empty());
        let _ = fs::remove_file(&path);
    }
}
