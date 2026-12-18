//! `MRUManager` (`TJvMRUManager`, LCL `TMRUMenuManager`): the recently
//! used files, shown as items of a menu and kept in an app storage.

use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId, Operation};
use crate::event::Event;
use crate::menus::MenuItem;
use crate::strings::Strings;

use super::appstorage::{app_storage, app_storage_mut};

/// `OnRecentFile`: the file of the item clicked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecentFileArgs {
    pub file_name: String,
}

/// `MRUManager`.
#[derive(Debug)]
pub struct MRUManager {
    pub(crate) base: ComponentBase,
    /// `RecentMenu`: the menu item the recent files are listed under.
    pub(crate) recent_menu: Option<ComponentId>,
    /// `Capacity` (`MaxRecent`): how many files are kept.
    pub(crate) capacity: i32,
    /// `ShowAccelerators`: number the items `&1`, `&2`, ...
    pub show_accelerators: bool,
    /// `MaxCaptionWidth`: longer paths are shortened in the middle (0: no
    /// limit).
    pub max_caption_width: i32,
    /// `AppStorage` / `AppStoragePath`: where the list is kept (loaded with
    /// the form, saved on every change).
    pub(crate) app_storage: Option<ComponentId>,
    pub app_storage_path: String,
    /// `DisableMenuWhenEmpty`: gray `RecentMenu` when there are no files.
    pub disable_menu_when_empty: bool,
    recent: Strings,
    /// The menu items made for the files.
    items: Vec<ComponentId>,
    pub on_recent_file: Event<RecentFileArgs>,
    pub on_change: Event<()>,
}

impl Default for MRUManager {
    fn default() -> Self {
        MRUManager {
            base: ComponentBase::default(),
            recent_menu: None,
            capacity: 10,
            show_accelerators: true,
            max_caption_width: 0,
            app_storage: None,
            app_storage_path: "RecentFiles".into(),
            disable_menu_when_empty: true,
            recent: Strings::new(),
            items: Vec::new(),
            on_recent_file: Event::new(),
            on_change: Event::new(),
        }
    }
}

/// `path` shortened to about `max` characters by an ellipsis in the
/// middle (`C:\...\dir\file.txt`).
pub fn shorten_path(path: &str, max: usize) -> String {
    let n = path.chars().count();
    if max == 0 || n <= max {
        return path.to_string();
    }
    let name_start = path.rfind(['/', '\\']).map_or(0, |i| i + 1);
    let name = &path[name_start..];
    let keep = max.saturating_sub(name.chars().count() + 4);
    let head: String = path.chars().take(keep).collect();
    let sep = if path.contains('\\') { '\\' } else { '/' };
    format!("{head}...{sep}{name}")
}

impl MRUManager {
    /// `Strings`: the recent files, newest first.
    pub fn recent(&self) -> &Strings {
        &self.recent
    }
    pub fn capacity(&self) -> i32 {
        self.capacity
    }
    /// `Capacity`: drops the oldest files beyond it.
    pub fn set_capacity(&mut self, v: i32) {
        self.capacity = v.max(0);
        while self.recent.count() > self.capacity as usize {
            self.recent.delete(self.recent.count() - 1);
        }
    }
    pub fn recent_menu(&self) -> Option<ComponentId> {
        self.recent_menu
    }
    pub fn set_recent_menu(&mut self, app: &mut App, menu: Option<ComponentId>) {
        self.clear_items(app);
        self.recent_menu = menu;
        self.rebuild(app);
    }
    pub fn app_storage(&self) -> Option<ComponentId> {
        self.app_storage
    }
    pub fn set_app_storage(&mut self, v: Option<ComponentId>) {
        self.app_storage = v;
    }

    /// `Add`: puts `file` first (moving it when listed), trims to
    /// `Capacity`, updates the menu and the storage.
    pub fn add(&mut self, app: &mut App, file: &str) {
        if file.is_empty() {
            return;
        }
        let same = |a: &str| {
            if cfg!(windows) {
                a.eq_ignore_ascii_case(file)
            } else {
                a == file
            }
        };
        if let Some(i) = self.recent.iter().position(|f| same(f)) {
            self.recent.delete(i);
        }
        self.recent.insert(0, file);
        self.set_capacity(self.capacity);
        self.changed(app);
    }
    /// `Remove` (`Delete`).
    pub fn remove(&mut self, app: &mut App, file: &str) {
        if let Some(i) = self.recent.index_of(file) {
            self.recent.delete(i);
            self.changed(app);
        }
    }
    /// `Clear`.
    pub fn clear(&mut self, app: &mut App) {
        self.recent.clear();
        self.changed(app);
    }

    fn changed(&mut self, app: &mut App) {
        self.rebuild(app);
        self.save(app);
        crate::fire!(self.on_change, app, self, &mut ());
    }

    /// `LoadFromAppStorage`.
    pub fn load(&mut self, app: &mut App) {
        let Some(st) = self.app_storage.and_then(|s| app_storage(app, s)) else {
            return;
        };
        let mut list = Strings::new();
        st.read_string_list(&self.app_storage_path, &mut list, true);
        self.recent = list;
        self.set_capacity(self.capacity);
        self.rebuild(app);
    }
    /// `SaveToAppStorage`.
    pub fn save(&mut self, app: &mut App) {
        let (path, list) = (self.app_storage_path.clone(), self.recent.clone());
        if let Some(st) = self.app_storage.and_then(|s| app_storage_mut(app, s)) {
            st.write_string_list(&path, &list);
        }
    }

    fn clear_items(&mut self, app: &mut App) {
        for id in std::mem::take(&mut self.items) {
            if app.exists(id) {
                app.destroy(id);
            }
        }
    }

    /// Makes the menu items again (one per file, after any other items of
    /// `RecentMenu`).
    pub fn rebuild(&mut self, app: &mut App) {
        self.clear_items(app);
        let Some(menu) = self.recent_menu.filter(|m| app.exists(*m)) else {
            return;
        };
        let me = self.base.id();
        let owner = self.base.owner();
        for (i, file) in self.recent.to_vec().into_iter().enumerate() {
            let shown =
                shorten_path(&file, self.max_caption_width.max(0) as usize).replace('&', "&&");
            let caption = if self.show_accelerators && i < 9 {
                format!("&{} {shown}", i + 1)
            } else if self.show_accelerators && i == 9 {
                format!("1&0 {shown}")
            } else {
                shown
            };
            let item = app.create_menu_item(owner, menu, &caption);
            if let Some(m) = app.get_mut::<MenuItem>(item) {
                crate::component::ComponentAccess::base_mut(m).tag = i as i64;
                m.on_click.set(move |app, _, _| {
                    let file = file.clone();
                    app.with_taken_as::<MRUManager, _>(me, |app, mru| {
                        let mut a = RecentFileArgs { file_name: file };
                        crate::fire!(mru.on_recent_file, app, mru, &mut a);
                    });
                });
            }
            self.items.push(item.id());
        }
        if self.disable_menu_when_empty
            && let Some(m) = app.get_mut::<MenuItem>(menu)
        {
            m.set_enabled(!self.recent.is_empty());
        }
    }
    /// The menu items listing the files, newest first.
    pub fn items(&self) -> &[ComponentId] {
        &self.items
    }
}

crate::impl_component!(MRUManager, class = "MRUManager", base = base);

impl Component for MRUManager {
    fn loaded(&mut self, app: &mut App) {
        if self.base.is_designing() {
            return;
        }
        if self.app_storage.is_some() {
            self.load(app);
        } else {
            self.rebuild(app);
        }
    }
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op != Operation::Remove {
            return;
        }
        if self.app_storage == Some(component) {
            self.app_storage = None;
        }
        if self.recent_menu == Some(component) {
            self.recent_menu = None;
            self.items.clear();
        }
        self.items.retain(|i| *i != component);
    }
}

crate::published! {
    impl MRUManager {
        @base base;
        RecentMenu: Ref { get(s) s.recent_menu; set(s, v) s.recent_menu = v; }
        Capacity: Int { get(s) s.capacity; set(s, v) s.set_capacity(v); }
        ShowAccelerators: Bool { get(s) s.show_accelerators; set(s, v) s.show_accelerators = v; }
        MaxCaptionWidth: Int { get(s) s.max_caption_width; set(s, v) s.max_caption_width = v; }
        DisableMenuWhenEmpty: Bool { get(s) s.disable_menu_when_empty; set(s, v) s.disable_menu_when_empty = v; }
        AppStorage: Ref { get(s) s.app_storage; set(s, v) s.app_storage = v; }
        AppStoragePath: Str { get(s) s.app_storage_path.clone(); set(s, v) s.app_storage_path = v; }
        #[nostore] Strings: Strings { get(s) s.recent.to_vec(); set(s, v) s.recent.set_from_vec(v); }
        OnRecentFile: Event (on_recent_file);
        OnChange: Event (on_change);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorten_path_keeps_the_start_and_the_file_name() {
        assert_eq!(shorten_path("C:\\a\\b\\file.txt", 0), "C:\\a\\b\\file.txt");
        assert_eq!(
            shorten_path("/home/user/projects/deep/file.txt", 20),
            "/home/us.../file.txt"
        );
    }
}
