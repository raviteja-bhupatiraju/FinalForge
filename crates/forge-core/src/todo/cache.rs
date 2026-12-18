//! The scan's cache: for each file of a root its size and modification time and the TODOs found,
//! in one small text file, so that opening the project again reads the index and rescans only the
//! files that changed.  A different configuration (tags, regex) makes the index void.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::{Config, Item};

const MAGIC: &str = "RSTODO1";

/// A file's identity: when it was modified (nanoseconds since the epoch) and its size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stamp {
    pub mtime: u64,
    pub size: u64,
}

impl Stamp {
    /// The stamp of the file at `path`.
    pub fn of(path: &Path) -> Option<Stamp> {
        let m = std::fs::metadata(path).ok()?;
        Some(Stamp::from_metadata(&m))
    }

    pub fn from_metadata(m: &std::fs::Metadata) -> Stamp {
        let mtime = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos() as u64);
        Stamp {
            mtime,
            size: m.len(),
        }
    }
}

/// What the cache knows of one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub stamp: Stamp,
    pub items: Vec<Item>,
}

/// The index of one root: files by their path relative to it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    pub files: HashMap<String, Entry>,
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\t' => o.push_str("\\t"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            c => o.push(c),
        }
    }
    o
}

fn unesc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('t') => o.push('\t'),
            Some('n') => o.push('\n'),
            Some('r') => o.push('\r'),
            Some(x) => o.push(x),
            None => {}
        }
    }
    o
}

impl Index {
    /// The text of the index file.
    pub fn to_text(&self, cfg: &Config) -> String {
        let mut o = format!("{MAGIC} {:016x}\n", cfg.key());
        let mut keys: Vec<&String> = self.files.keys().collect();
        keys.sort();
        for k in keys {
            let e = &self.files[k];
            o.push_str(&format!(
                "F\t{}\t{}\t{}\n",
                e.stamp.mtime,
                e.stamp.size,
                esc(k)
            ));
            for i in &e.items {
                o.push_str(&format!(
                    "I\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                    i.line,
                    i.col,
                    i.end_line,
                    i.priority,
                    esc(&i.tag),
                    esc(i.author.as_deref().unwrap_or("")),
                    esc(&i.message)
                ));
            }
        }
        o
    }

    /// The index in `text`; `None` when it is not one, or was made for another configuration.
    pub fn from_text(text: &str, cfg: &Config) -> Option<Index> {
        let mut lines = text.lines();
        let head = lines.next()?;
        if head != format!("{MAGIC} {:016x}", cfg.key()) {
            return None;
        }
        let mut files: HashMap<String, Entry> = HashMap::new();
        let mut cur: Option<String> = None;
        for l in lines {
            let f: Vec<&str> = l.split('\t').collect();
            match f.first().copied() {
                Some("F") if f.len() == 4 => {
                    let key = unesc(f[3]);
                    files.insert(
                        key.clone(),
                        Entry {
                            stamp: Stamp {
                                mtime: f[1].parse().ok()?,
                                size: f[2].parse().ok()?,
                            },
                            items: Vec::new(),
                        },
                    );
                    cur = Some(key);
                }
                Some("I") if f.len() == 8 => {
                    let e = files.get_mut(cur.as_ref()?)?;
                    let author = unesc(f[6]);
                    e.items.push(Item {
                        line: f[1].parse().ok()?,
                        col: f[2].parse().ok()?,
                        end_line: f[3].parse().ok()?,
                        priority: f[4].parse().ok()?,
                        tag: unesc(f[5]),
                        author: (!author.is_empty()).then_some(author),
                        message: unesc(f[7]),
                    });
                }
                _ => return None,
            }
        }
        Some(Index { files })
    }

    pub fn load(file: &Path, cfg: &Config) -> Option<Index> {
        Index::from_text(&std::fs::read_to_string(file).ok()?, cfg)
    }

    /// Writes the index (to a temporary file first, so a crash leaves the old one).
    pub fn save(&self, file: &Path, cfg: &Config) -> std::io::Result<()> {
        if let Some(d) = file.parent() {
            std::fs::create_dir_all(d)?;
        }
        ccl::fsutil::write_atomic(file, self.to_text(cfg).as_bytes())
    }
}

/// The index file of `root` in the cache folder `dir`.
pub fn file_for(dir: &Path, root: &Path) -> PathBuf {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in root.to_string_lossy().bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    let name = root
        .file_name()
        .map(|n| {
            n.to_string_lossy()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect::<String>()
        })
        .unwrap_or_default();
    dir.join(format!("{name}-{h:016x}.idx"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(line: u32) -> Item {
        Item {
            tag: "TODO".into(),
            message: "a\tb\\c\nd \u{4fee}\u{6b63}".into(),
            author: Some("bob".into()),
            priority: 2,
            line,
            col: 5,
            end_line: line + 1,
        }
    }

    #[test]
    fn the_index_round_trips_with_awkward_text() {
        let cfg = Config::default();
        let mut idx = Index::default();
        idx.files.insert(
            "src/a b\t.rs".into(),
            Entry {
                stamp: Stamp { mtime: 7, size: 9 },
                items: vec![item(3), item(10)],
            },
        );
        idx.files.insert(
            "empty.rs".into(),
            Entry {
                stamp: Stamp { mtime: 1, size: 2 },
                items: vec![],
            },
        );
        let back = Index::from_text(&idx.to_text(&cfg), &cfg).unwrap();
        assert_eq!(back, idx);
    }

    #[test]
    fn another_configuration_voids_the_index() {
        let cfg = Config::default();
        let text = Index::default().to_text(&cfg);
        let mut other = cfg.clone();
        other.tags.pop();
        assert!(Index::from_text(&text, &other).is_none());
        assert!(Index::from_text("garbage", &cfg).is_none());
        let broken = format!("{}I\t1\n", text);
        assert!(Index::from_text(&broken, &cfg).is_none());
    }
}
