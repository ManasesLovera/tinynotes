use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub body: String,
    pub created_at: DateTime<Local>,
    pub updated_at: DateTime<Local>,
}

impl Note {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        let now = Local::now();
        let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let id = format!("note-{}-{}", now.timestamp_millis(), seq);
        Self {
            id,
            title: title.into(),
            body: body.into(),
            created_at: now,
            updated_at: now,
        }
    }

    pub fn display_title(&self) -> &str {
        let trimmed = self.title.trim();
        if !trimmed.is_empty() {
            return trimmed;
        }
        for line in self.body.lines() {
            let l = line.trim();
            if !l.is_empty() {
                return l;
            }
        }
        "New Note"
    }

    pub fn preview(&self) -> String {
        let trimmed_title = self.title.trim();
        for line in self.body.lines() {
            let l = line.trim();
            if !l.is_empty() && (trimmed_title.is_empty() || l != trimmed_title) {
                let mut s: String = l.chars().take(72).collect();
                if l.chars().count() > 72 {
                    s.push('…');
                }
                return s;
            }
        }
        "No additional text".to_string()
    }

    pub fn word_count(&self) -> usize {
        self.body.split_whitespace().count()
    }

    pub fn char_count(&self) -> usize {
        self.body.chars().count()
    }

    pub fn formatted_time(&self) -> String {
        let now = Local::now();
        if self.updated_at.date_naive() == now.date_naive() {
            self.updated_at.format("%H:%M").to_string()
        } else if self.updated_at.year_eq(now) {
            self.updated_at.format("%b %d").to_string()
        } else {
            self.updated_at.format("%b %d, %Y").to_string()
        }
    }

    pub fn formatted_full_time(&self) -> String {
        self.updated_at.format("%B %d, %Y at %H:%M").to_string()
    }
}

trait YearEq {
    fn year_eq(&self, other: Self) -> bool;
}

impl YearEq for DateTime<Local> {
    fn year_eq(&self, other: Self) -> bool {
        use chrono::Datelike;
        self.year() == other.year()
    }
}

pub struct NotesStore {
    path: PathBuf,
}

impl NotesStore {
    pub fn default_store() -> Self {
        let base = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("tinynotes");
        let _ = fs::create_dir_all(&base);
        Self {
            path: base.join("notes.json"),
        }
    }

    #[cfg(test)]
    pub fn with_path(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load(&self) -> Vec<Note> {
        if let Ok(raw) = fs::read_to_string(&self.path) {
            if let Ok(mut notes) = serde_json::from_str::<Vec<Note>>(&raw) {
                if !notes.is_empty() {
                    notes.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
                    return notes;
                }
            }
        }
        vec![Note::new(
            "Welcome to TinyNotes",
            "Click the microphone button below to dictate directly into your note.\n\nSpeech recognition runs 100% locally on your machine using TinyASR — with real-time streaming preview, automatic punctuation, and paragraph formatting.\n\nTip: You can type and edit freely at any time, switch languages from the top bar, or create new notes from the sidebar.",
        )]
    }

    pub fn save(&self, notes: &[Note]) {
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(notes) {
            let tmp = self.path.with_extension("json.tmp");
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &self.path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_notes_store() {
        let dir = std::env::temp_dir().join(format!(
            "tinynotes-test-{}",
            Local::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let path = dir.join("notes.json");
        let store = NotesStore::with_path(path.clone());

        let n1 = Note::new("Shopping List", "Milk, bread, coffee beans");
        let n2 = Note::new("", "First line becomes title\nSecond line is preview");
        store.save(&[n1.clone(), n2.clone()]);

        let loaded = store.load();
        assert_eq!(loaded.len(), 2);
        assert_eq!(n1.display_title(), "Shopping List");
        assert_eq!(n2.display_title(), "First line becomes title");
        assert_eq!(n1.word_count(), 4);

        let _ = fs::remove_dir_all(&dir);
    }
}
