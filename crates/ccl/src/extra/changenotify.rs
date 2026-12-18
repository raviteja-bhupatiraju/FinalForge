//! `ChangeNotify` (`TJvChangeNotify`): reports changes in folders
//! (files added, removed, renamed, written).  A background thread compares
//! snapshots of the folders every `Interval` milliseconds and posts what
//! changed to the UI thread as `OnChangeNotify`.  Needs the `fswatch`
//! feature.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::component::{Component, ComponentBase};
use crate::event::Event;
use crate::types::*;

crate::ccl_enum! {
    /// What a notification watches (`Actions`) and what happened.
    pub enum ChangeAction {
        /// A file was added, removed or renamed.
        FileName => "caChangeFileName",
        /// A folder was added, removed or renamed.
        DirName => "caChangeDirName",
        /// A file's size changed.
        Size => "caChangeSize",
        /// A file was written (its time changed).
        LastWrite => "caChangeLastWrite",
    }
}
pub type ChangeActions = EnumSet<ChangeAction>;

/// A folder watched (`Notifications` item).
#[derive(Clone, Debug, PartialEq)]
pub struct ChangeNotifyItem {
    pub directory: String,
    pub include_subtrees: bool,
    pub actions: ChangeActions,
}

impl Default for ChangeNotifyItem {
    fn default() -> Self {
        ChangeNotifyItem {
            directory: String::new(),
            include_subtrees: false,
            actions: ChangeActions::of(&[
                ChangeAction::FileName,
                ChangeAction::DirName,
                ChangeAction::LastWrite,
            ]),
        }
    }
}

impl CollectionItem for ChangeNotifyItem {
    fn display_name(&self) -> String {
        if self.directory.is_empty() {
            "ChangeItem".into()
        } else {
            self.directory.clone()
        }
    }
}

crate::published! {
    impl ChangeNotifyItem {
        #[meta(editor = "folder")] Directory: Str (directory);
        IncludeSubTrees: Bool (include_subtrees);
        Actions: Set (actions);
    }
}

/// `OnChangeNotify`: the folder watched (`directory`), what happened and
/// to which path.
#[derive(Clone, Debug, PartialEq)]
pub struct ChangeNotifyArgs {
    pub directory: String,
    pub action: ChangeAction,
    pub path: String,
}

#[derive(Clone, Copy, PartialEq)]
struct Entry {
    dir: bool,
    size: u64,
    modified: Option<SystemTime>,
}

type Snapshot = HashMap<PathBuf, Entry>;

fn snapshot(root: &Path, deep: bool, out: &mut Snapshot, depth: usize) {
    let Ok(rd) = std::fs::read_dir(root) else {
        return;
    };
    for e in rd.flatten() {
        let Ok(m) = e.metadata() else { continue };
        let p = e.path();
        out.insert(
            p.clone(),
            Entry {
                dir: m.is_dir(),
                size: m.len(),
                modified: m.modified().ok(),
            },
        );
        if deep && m.is_dir() && depth < 64 {
            snapshot(&p, true, out, depth + 1);
        }
    }
}

/// What changed from `old` to `new`, as watched by `actions`.
fn changes(old: &Snapshot, new: &Snapshot, actions: ChangeActions) -> Vec<(ChangeAction, PathBuf)> {
    let mut out = Vec::new();
    let kind = |e: &Entry| {
        if e.dir {
            ChangeAction::DirName
        } else {
            ChangeAction::FileName
        }
    };
    for (p, e) in new {
        match old.get(p) {
            None => out.push((kind(e), p.clone())),
            Some(o) if !e.dir => {
                if o.size != e.size && actions.contains(ChangeAction::Size) {
                    out.push((ChangeAction::Size, p.clone()));
                } else if o.modified != e.modified && actions.contains(ChangeAction::LastWrite) {
                    out.push((ChangeAction::LastWrite, p.clone()));
                }
            }
            _ => {}
        }
    }
    for (p, e) in old {
        if !new.contains_key(p) {
            out.push((kind(e), p.clone()));
        }
    }
    out.retain(|(a, _)| actions.contains(*a));
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

/// `ChangeNotify`.
pub struct ChangeNotify {
    pub(crate) base: ComponentBase,
    active: bool,
    /// `CheckInterval` (ms): how often the folders are compared.
    pub interval: u32,
    notifications: Collection<ChangeNotifyItem>,
    stop: Option<Arc<AtomicBool>>,
    pub on_change_notify: Event<ChangeNotifyArgs>,
}

impl std::fmt::Debug for ChangeNotify {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ChangeNotify(active={}, watching={})",
            self.active,
            self.stop.is_some()
        )
    }
}

impl Default for ChangeNotify {
    fn default() -> Self {
        ChangeNotify {
            base: ComponentBase::default(),
            active: false,
            interval: 500,
            notifications: Collection::new(),
            stop: None,
            on_change_notify: Event::new(),
        }
    }
}

impl ChangeNotify {
    pub fn notifications(&self) -> &Collection<ChangeNotifyItem> {
        &self.notifications
    }
    pub fn notifications_mut(&mut self) -> &mut Collection<ChangeNotifyItem> {
        &mut self.notifications
    }
    /// Watches `dir` too (when active, after `set_active` again).
    pub fn add(&mut self, dir: &str, include_subtrees: bool, actions: ChangeActions) {
        let n = self.notifications.add();
        n.directory = dir.to_string();
        n.include_subtrees = include_subtrees;
        n.actions = actions;
    }
    pub fn active(&self) -> bool {
        self.active
    }
    /// `Active`: starts or stops watching.
    pub fn set_active(&mut self, app: &mut App, v: bool) {
        self.active = v;
        self.stop_watching();
        if v && !self.base.is_designing() {
            self.start(app);
        }
    }
    fn stop_watching(&mut self) {
        if let Some(s) = self.stop.take() {
            s.store(true, Ordering::Relaxed);
        }
    }
    fn start(&mut self, app: &mut App) {
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Some(stop.clone());
        let items: Vec<ChangeNotifyItem> = self.notifications.iter().cloned().collect();
        let interval = Duration::from_millis(self.interval.max(20) as u64);
        let (sender, me) = (app.sender(), self.base.id());
        std::thread::spawn(move || {
            let take = |i: &ChangeNotifyItem| {
                let mut s = Snapshot::new();
                snapshot(Path::new(&i.directory), i.include_subtrees, &mut s, 0);
                s
            };
            let mut last: Vec<Snapshot> = items.iter().map(take).collect();
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(interval);
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                for (k, item) in items.iter().enumerate() {
                    let now = take(item);
                    let found = changes(&last[k], &now, item.actions);
                    last[k] = now;
                    if found.is_empty() {
                        continue;
                    }
                    let dir = item.directory.clone();
                    let stop2 = stop.clone();
                    let alive = sender.queue(move |app| {
                        if stop2.load(Ordering::Relaxed) {
                            return;
                        }
                        app.with_taken_as::<ChangeNotify, _>(me, |app, c| {
                            for (action, path) in found {
                                let mut a = ChangeNotifyArgs {
                                    directory: dir.clone(),
                                    action,
                                    path: path.to_string_lossy().into_owned(),
                                };
                                crate::fire!(c.on_change_notify, app, c, &mut a);
                            }
                        });
                    });
                    if !alive {
                        return;
                    }
                }
            }
        });
    }
}

crate::impl_component!(ChangeNotify, class = "ChangeNotify", base = base);

impl Component for ChangeNotify {
    fn loaded(&mut self, app: &mut App) {
        if self.active && self.stop.is_none() && !self.base.is_designing() {
            self.start(app);
        }
    }
    fn before_destruction(&mut self, _app: &mut App) {
        self.stop_watching();
    }
}

impl Drop for ChangeNotify {
    fn drop(&mut self) {
        self.stop_watching();
    }
}

crate::published! {
    impl ChangeNotify {
        @base base;
        Active: Bool { get(s) s.active; set(s, v) s.active = v; }
        CheckInterval: Int { get(s) s.interval; set(s, v) s.interval = v; }
        Notifications: Collection (notifications);
        OnChangeNotify: Event (on_change_notify);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_differences() {
        let e = |size| Entry {
            dir: false,
            size,
            modified: None,
        };
        let mut old = Snapshot::new();
        old.insert("a".into(), e(1));
        old.insert("b".into(), e(1));
        let mut new = Snapshot::new();
        new.insert("a".into(), e(2));
        new.insert(
            "c".into(),
            Entry {
                dir: true,
                size: 0,
                modified: None,
            },
        );
        let all = ChangeActions::of(&[
            ChangeAction::FileName,
            ChangeAction::DirName,
            ChangeAction::Size,
        ]);
        let found = changes(&old, &new, all);
        assert_eq!(
            found,
            vec![
                (ChangeAction::Size, "a".into()),
                (ChangeAction::FileName, "b".into()),
                (ChangeAction::DirName, "c".into())
            ]
        );
        assert!(changes(&old, &new, ChangeActions::of(&[ChangeAction::LastWrite])).is_empty());
    }
}
