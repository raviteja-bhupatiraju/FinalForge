//! The assistant's chats, kept in the settings folder (`assistant-chats`,
//! one JSON file per chat), never in a project.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::usage::Usage;

/// One chat.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Chat {
    /// Unique, also its file name (`20261022-153012-1`).
    pub id: String,
    pub title: String,
    /// The history (OpenAI style; the system message is not kept: it is
    /// made again for each request).
    pub messages: Vec<Value>,
    /// What the transcript showed (older chats; newer ones keep entries).
    #[serde(default)]
    pub transcript: String,
    /// What the pane shows: questions, answers, tool calls, notes.
    #[serde(default)]
    pub entries: Vec<super::transcript::Entry>,
    #[serde(default)]
    pub usage: Usage,
    /// The model of the last answer (for the cost).
    #[serde(default)]
    pub model: String,
    /// The project it was about.
    #[serde(default)]
    pub project: String,
    /// Seconds since 1970.
    #[serde(default)]
    pub updated: u64,
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl Chat {
    pub fn new(id: String) -> Self {
        Chat {
            id,
            title: "New chat".into(),
            updated: now(),
            ..Default::default()
        }
    }

    /// A title from the first question: its first line, cut at 48
    /// characters.
    pub fn title_from(question: &str) -> String {
        let line = question
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("New chat")
            .trim();
        let t: String = line.chars().take(48).collect();
        if line.chars().count() > 48 {
            format!("{t}…")
        } else {
            t
        }
    }
}

/// What the chat list needs of a chat.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChatHead {
    pub id: String,
    pub title: String,
    pub updated: u64,
    pub project: String,
}

impl ChatHead {
    fn of(c: &Chat) -> Self {
        ChatHead {
            id: c.id.clone(),
            title: c.title.clone(),
            updated: c.updated,
            project: c.project.clone(),
        }
    }
}

/// The index file of the chats folder.
const INDEX: &str = "index.json";

/// The chats of a folder.
#[derive(Clone, Debug)]
pub struct ChatStore {
    pub dir: PathBuf,
}

/// The write-behind queue of `save_later` (MCP-23), one for the process so that a reader on
/// any store handle waits for every pending write.  The newest unsaved snapshot, and whether
/// a worker is writing.
struct Later {
    state: std::sync::Mutex<LaterState>,
    idle: std::sync::Condvar,
}

struct LaterState {
    pending: Vec<(PathBuf, Chat)>,
    writing: bool,
}

static LATER: Later = Later {
    state: std::sync::Mutex::new(LaterState {
        pending: Vec::new(),
        writing: false,
    }),
    idle: std::sync::Condvar::new(),
};

impl ChatStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        ChatStore { dir: dir.into() }
    }

    /// Saves on a worker thread: only the newest snapshot of a quick series is written (a save
    /// in flight marks the chat dirty and the next one takes the latest).  Every reader of the
    /// store (and `flush`, called at exit) waits for the queue first, so nothing is lost or
    /// read stale (MCP-23).
    pub fn save_later(&self, chat: Chat) {
        let start = {
            let mut st = LATER
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // One slot per chat: the newest snapshot of it replaces an older one waiting.
            st.pending
                .retain(|(d, c)| !(*d == self.dir && c.id == chat.id));
            st.pending.push((self.dir.clone(), chat));
            !std::mem::replace(&mut st.writing, true)
        };
        if !start {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("chat-save".into())
            .spawn(move || {
                loop {
                    let next = {
                        let mut st = LATER
                            .state
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if st.pending.is_empty() {
                            st.writing = false;
                            LATER.idle.notify_all();
                            return;
                        }
                        st.pending.remove(0)
                    };
                    let _ = ChatStore::new(next.0).save_inner(&next.1);
                }
            });
        if spawned.is_err() {
            let mut st = LATER
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            st.writing = false;
            let all = std::mem::take(&mut st.pending);
            drop(st);
            for (dir, c) in all {
                let _ = ChatStore::new(dir).save_inner(&c);
            }
        }
    }

    /// Waits until every `save_later` is on disk.
    pub fn flush(&self) {
        let mut st = LATER
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while st.writing {
            st = LATER
                .idle
                .wait(st)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    /// `<settings folder>/assistant-chats`.
    pub fn default_dir(settings_file: &Path) -> PathBuf {
        settings_file.with_file_name("assistant-chats")
    }

    fn file(&self, id: &str) -> PathBuf {
        let safe: String = id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        self.dir.join(format!("{safe}.json"))
    }

    /// A new unique id.
    pub fn new_id(&self) -> String {
        self.flush();
        let t = now();
        let mut n = 1;
        loop {
            let id = format!("{t}-{n}");
            if !self.file(&id).exists() {
                return id;
            }
            n += 1;
        }
    }

    pub fn save(&self, chat: &Chat) -> std::io::Result<()> {
        self.flush();
        self.save_inner(chat)
    }

    /// `save` for the write-behind worker, which must not wait for itself.
    fn save_inner(&self, chat: &Chat) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let text = serde_json::to_string(chat).map_err(std::io::Error::other)?;
        // A temporary file, then a rename: a crash while saving keeps the chat as it was.
        let file = self.file(&chat.id);
        Self::write_atomic(&file, &text)?;
        let mut heads = self.index_inner();
        heads.retain(|h| h.id != chat.id);
        heads.push(ChatHead::of(chat));
        Self::sort_heads(&mut heads);
        let _ = self.write_index(&heads);
        Ok(())
    }

    fn write_atomic(file: &Path, text: &str) -> std::io::Result<()> {
        ccl::fsutil::write_atomic(file, text.as_bytes())
    }

    pub fn load(&self, id: &str) -> Option<Chat> {
        self.flush();
        serde_json::from_str(&std::fs::read_to_string(self.file(id)).ok()?).ok()
    }

    pub fn delete(&self, id: &str) {
        self.flush();
        let _ = std::fs::remove_file(self.file(id));
        let mut heads = self.index();
        let before = heads.len();
        heads.retain(|h| h.id != id);
        if heads.len() != before {
            let _ = self.write_index(&heads);
        }
    }

    fn sort_heads(heads: &mut [ChatHead]) {
        heads.sort_by(|a, b| b.updated.cmp(&a.updated).then(b.id.cmp(&a.id)));
    }

    fn write_index(&self, heads: &[ChatHead]) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let text = serde_json::to_string(heads).map_err(std::io::Error::other)?;
        Self::write_atomic(&self.dir.join(INDEX), &text)
    }

    /// The chats' heads (id, title, time, project), the newest first, from a small index file
    /// that `save` and `delete` keep: the chats themselves (each holds every message) are not
    /// read.  Made from the chat files when it is missing or unreadable (MCP-23).
    pub fn index(&self) -> Vec<ChatHead> {
        self.flush();
        self.index_inner()
    }

    fn index_inner(&self) -> Vec<ChatHead> {
        if let Some(h) = std::fs::read_to_string(self.dir.join(INDEX))
            .ok()
            .and_then(|t| serde_json::from_str::<Vec<ChatHead>>(&t).ok())
        {
            return h;
        }
        if !self.dir.is_dir() {
            return Vec::new();
        }
        let heads: Vec<ChatHead> = self.list_inner().iter().map(ChatHead::of).collect();
        let _ = self.write_index(&heads);
        heads
    }

    /// Deletes the oldest chats beyond `max_chats` or beyond `max_bytes` of files together.
    pub fn prune(&self, max_chats: usize, max_bytes: u64) {
        let mut total = 0u64;
        for (i, h) in self.index().iter().enumerate() {
            total += std::fs::metadata(self.file(&h.id)).map_or(0, |m| m.len());
            if i >= max_chats || total > max_bytes {
                self.delete(&h.id);
            }
        }
    }

    /// Every chat, the newest first.
    pub fn list(&self) -> Vec<Chat> {
        self.flush();
        self.list_inner()
    }

    fn list_inner(&self) -> Vec<Chat> {
        let mut out: Vec<Chat> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter(|e| e.file_name() != INDEX)
            .filter_map(|e| {
                serde_json::from_str::<Chat>(&std::fs::read_to_string(e.path()).ok()?).ok()
            })
            .collect();
        out.sort_by(|a, b| b.updated.cmp(&a.updated).then(b.id.cmp(&a.id)));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chats_save_list_rename_and_delete() {
        let d = std::env::temp_dir().join(format!("rs_ai_chats_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let s = ChatStore::new(&d);
        let mut a = Chat::new(s.new_id());
        a.messages.push(json!({"role": "user", "content": "hi"}));
        a.updated = 10;
        s.save(&a).unwrap();
        let mut b = Chat::new(s.new_id());
        assert_ne!(a.id, b.id);
        b.updated = 20;
        b.title = Chat::title_from(
            "\n  Explain this function please, with all the details you can find\n",
        );
        s.save(&b).unwrap();
        let l = s.list();
        assert_eq!(
            l.iter().map(|c| c.id.clone()).collect::<Vec<_>>(),
            [b.id.clone(), a.id.clone()]
        );
        assert!(l[0].title.ends_with('…') && l[0].title.starts_with("Explain this"));
        assert_eq!(s.load(&a.id).unwrap().messages, a.messages);
        s.delete(&a.id);
        assert_eq!(s.list().len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_index_lists_without_reading_chats() {
        // MCP-23
        let d = std::env::temp_dir().join(format!("rs_ai_chats_idx_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let s = ChatStore::new(&d);
        let mut a = Chat::new(s.new_id());
        a.title = "Alpha".into();
        a.updated = 5;
        s.save(&a).unwrap();
        let mut b = Chat::new(s.new_id());
        b.title = "Beta".into();
        b.updated = 9;
        s.save(&b).unwrap();
        // One chat file is damaged: the index still lists it, loading it gives nothing.
        std::fs::write(d.join(format!("{}.json", a.id)), "{ not json").unwrap();
        let heads = s.index();
        assert_eq!(
            heads.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(),
            ["Beta", "Alpha"]
        );
        assert!(s.load(&a.id).is_none());
        // Deleting updates it.
        s.delete(&b.id);
        assert_eq!(s.index().len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_index_is_rebuilt_when_missing() {
        let d = std::env::temp_dir().join(format!("rs_ai_chats_rb_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let s = ChatStore::new(&d);
        let mut a = Chat::new(s.new_id());
        a.title = "Alpha".into();
        s.save(&a).unwrap();
        std::fs::remove_file(d.join(INDEX)).unwrap();
        assert_eq!(s.index().len(), 1);
        std::fs::write(d.join(INDEX), "garbage").unwrap();
        assert_eq!(s.index()[0].title, "Alpha");
        // The oldest go first when there are too many.
        let mut b = Chat::new(s.new_id());
        b.updated = a.updated + 100;
        s.save(&b).unwrap();
        s.prune(1, u64::MAX);
        assert_eq!(
            s.index().iter().map(|h| h.id.clone()).collect::<Vec<_>>(),
            [b.id.clone()]
        );
        assert!(s.load(&a.id).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn saves_written_behind_are_on_disk_for_every_reader() {
        // MCP-23: a burst of saves, two chats; readers wait for the worker.
        let d = std::env::temp_dir().join(format!("rs_ai_chats_wb_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let s = ChatStore::new(&d);
        let a = s.new_id();
        let b = format!("{a}-b");
        for n in 0..20 {
            let mut c = Chat::new(a.clone());
            c.title = format!("A{n}");
            s.save_later(c);
        }
        let mut c = Chat::new(b.clone());
        c.title = "B".into();
        s.save_later(c);
        // Another handle on the same folder sees it all.
        let other = ChatStore::new(&d);
        assert_eq!(other.load(&a).unwrap().title, "A19");
        assert_eq!(other.load(&b).unwrap().title, "B");
        assert_eq!(other.index().len(), 2);
        let _ = std::fs::remove_dir_all(&d);
    }
}
