//! `MainMenu`, `PopupMenu`, `MenuItem`.
//!
//! Menu items are non-visual components owned by the form and nested under
//! a menu (or another item) through `set_parent_component`, exactly as they
//! are streamed in an `.rfm`.  Changing an item marks it, and the next sync
//! rebuilds the native menu of the form that shows it.

use crate::actnlist::ActionSnapshot;
use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId, Operation};
use crate::controls::Dirty;
use crate::event::Event;
use crate::types::*;

/// `MenuItem`.
#[derive(Debug)]
pub struct MenuItem {
    pub base: ComponentBase,
    caption: String,
    shortcut: ShortCut,
    checked: bool,
    enabled: bool,
    visible: bool,
    pub(crate) radio_item: bool,
    pub(crate) group_index: i32,
    pub(crate) auto_check: bool,
    pub(crate) default: bool,
    pub(crate) hint: String,
    pub(crate) image_index: i32,
    /// `IconName`: a bundled icon (feature `icons`) shown when there is no
    /// `ImageIndex`.
    pub(crate) icon: crate::picture::IconRef,
    pub(crate) action: Option<ComponentId>,
    pub(crate) parent: Option<ComponentId>,
    pub(crate) items: Vec<ComponentId>,
    pub(crate) changed: bool,
    pub(crate) break_: MenuBreak,
    pub(crate) auto_line_reduction: MenuAutoFlag,
    pub on_click: Event<()>,
    /// `OnDrawItem` / `OnMeasureItem`: owner drawing on widgetsets that
    /// draw their menus (native menus may ignore them).
    pub on_draw_item: crate::ownerdraw::PaintEvent<crate::ownerdraw::DrawItemArgs>,
    pub on_measure_item: crate::ownerdraw::PaintEvent<crate::ownerdraw::MeasureItemArgs>,
}

crate::ccl_enum! {
    /// `TMenuBreak`: the item starts a new column.
    pub enum MenuBreak {
        None => "mbNone",
        Break => "mbBreak",
        BarBreak => "mbBarBreak",
    }
}

crate::ccl_enum! {
    /// `TMenuItemAutoFlag`: whether redundant separators are hidden
    /// (`AutoLineReduction`).
    pub enum MenuAutoFlag {
        Automatic => "maAutomatic",
        Manual => "maManual",
        Parent => "maParent",
    }
}

crate::ccl_enum! {
    /// `TPopupAlignment`: where a popup menu opens around the point.
    pub enum PopupAlignment {
        Left => "paLeft",
        Right => "paRight",
        Center => "paCenter",
    }
}

crate::ccl_enum! {
    /// `TTrackButton`: the mouse button that picks items.
    pub enum TrackButton {
        RightButton => "tbRightButton",
        LeftButton => "tbLeftButton",
    }
}

impl Default for MenuItem {
    fn default() -> Self {
        MenuItem {
            base: ComponentBase::default(),
            caption: String::new(),
            shortcut: ShortCut::none(),
            checked: false,
            enabled: true,
            visible: true,
            radio_item: false,
            group_index: 0,
            auto_check: false,
            default: false,
            hint: String::new(),
            image_index: -1,
            icon: crate::picture::IconRef::default(),
            action: None,
            parent: None,
            items: Vec::new(),
            changed: true,
            break_: MenuBreak::None,
            auto_line_reduction: MenuAutoFlag::Parent,
            on_click: Event::new(),
            on_draw_item: crate::ownerdraw::PaintEvent::new(),
            on_measure_item: crate::ownerdraw::PaintEvent::new(),
        }
    }
}

impl MenuItem {
    pub fn caption(&self) -> &str {
        &self.caption
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.caption = s.into();
        self.changed = true;
    }
    /// The caption without accelerator markers (`&File` -> `File`).
    pub fn plain_caption(&self) -> String {
        strip_accel(&self.caption)
    }
    /// `Caption = '-'`.
    pub fn is_separator(&self) -> bool {
        self.caption == "-"
    }
    pub fn shortcut(&self) -> ShortCut {
        self.shortcut
    }
    pub fn set_shortcut(&mut self, s: ShortCut) {
        self.shortcut = s;
        self.changed = true;
    }
    pub fn checked(&self) -> bool {
        self.checked
    }
    pub fn set_checked(&mut self, v: bool) {
        if v != self.checked {
            self.checked = v;
            self.changed = true;
        }
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn set_enabled(&mut self, v: bool) {
        if v != self.enabled {
            self.enabled = v;
            self.changed = true;
        }
    }
    pub fn visible(&self) -> bool {
        self.visible
    }
    pub fn set_visible(&mut self, v: bool) {
        if v != self.visible {
            self.visible = v;
            self.changed = true;
        }
    }
    /// `RadioItem`: checking the item unchecks the other radio items of
    /// its `GroupIndex`.
    pub fn radio_item(&self) -> bool {
        self.radio_item
    }
    /// `RadioItem`: checking the item unchecks the other radio items of
    /// its `GroupIndex`.
    pub fn set_radio_item(&mut self, v: bool) {
        if v != self.radio_item {
            self.radio_item = v;
            self.changed = true;
        }
    }
    /// `Default`: the item is the menu's default (shown bold).
    pub fn default(&self) -> bool {
        self.default
    }
    /// `Default`: the item is the menu's default (shown bold).
    pub fn set_default(&mut self, v: bool) {
        if v != self.default {
            self.default = v;
            self.changed = true;
        }
    }
    /// `ImageIndex`: the entry of the menu's image list (`Images` of its
    /// main or popup menu) shown beside the caption; -1 for none.
    pub fn image_index(&self) -> i32 {
        self.image_index
    }
    /// `ImageIndex`: the entry of the menu's image list shown beside the
    /// caption.
    pub fn set_image_index(&mut self, v: i32) {
        if v != self.image_index {
            self.image_index = v;
            self.changed = true;
        }
    }
    /// `IconName`.
    pub fn icon_name(&self) -> &str {
        self.icon.spec()
    }
    /// `IconName :=` (`save`, `heart|clRed`): a bundled icon beside the
    /// caption when `ImageIndex` is -1.
    pub fn set_icon_name(&mut self, v: &str) {
        if v != self.icon.spec() {
            self.icon.set(v, crate::picture::IconRef::SIZE);
            self.changed = true;
        }
    }
    crate::property! {
        /// `GroupIndex`: the radio group the item belongs to.
        group_index, set_group_index: i32;
        /// `AutoCheck`: a click toggles `Checked`.
        auto_check, set_auto_check: bool;
        /// `Hint`: the help text shown for the item.
        hint, set_hint: String;
    }
    /// `Break`: the item starts a new column (`mbBarBreak`: with a line).
    pub fn menu_break(&self) -> MenuBreak {
        self.break_
    }
    pub fn set_menu_break(&mut self, v: MenuBreak) {
        if v != self.break_ {
            self.break_ = v;
            self.changed = true;
        }
    }
    /// `AutoLineReduction` of the item's sub-items (`maParent`: as the
    /// menu above).
    pub fn auto_line_reduction(&self) -> MenuAutoFlag {
        self.auto_line_reduction
    }
    pub fn set_auto_line_reduction(&mut self, v: MenuAutoFlag) {
        if v != self.auto_line_reduction {
            self.auto_line_reduction = v;
            self.changed = true;
        }
    }
    pub fn action(&self) -> Option<ComponentId> {
        self.action
    }
    pub fn parent(&self) -> Option<ComponentId> {
        self.parent
    }
    /// Sub-items (`Items[i]`).
    pub fn items(&self) -> &[ComponentId] {
        &self.items
    }
    pub fn count(&self) -> usize {
        self.items.len()
    }

    /// `Click`: toggles `Checked` when `AutoCheck` is set, runs the linked
    /// action or fires `OnClick`.
    pub fn click(&mut self, app: &mut App) {
        if !self.enabled {
            return;
        }
        if self.auto_check {
            if self.radio_item {
                self.set_checked(true);
                let me = self.base.id();
                let group = self.group_index;
                if let Some(p) = self.parent {
                    let siblings: Vec<ComponentId> = app
                        .get::<MenuItem>(p)
                        .map(|m| m.items.clone())
                        .or_else(|| app.get::<MainMenu>(p).map(|m| m.items.clone()))
                        .or_else(|| app.get::<PopupMenu>(p).map(|m| m.items.clone()))
                        .unwrap_or_default();
                    for s in siblings {
                        if s != me
                            && let Some(si) = app.get_mut::<MenuItem>(s)
                            && si.radio_item
                            && si.group_index == group
                        {
                            si.set_checked(false);
                        }
                    }
                }
            } else {
                self.set_checked(!self.checked);
            }
        }
        if let Some(a) = self.action
            && !self.on_click.is_assigned()
        {
            app.execute_action(a);
            return;
        }
        crate::fire!(self.on_click, app, self, &mut ());
    }

    pub(crate) fn action_changed(&mut self, snap: &ActionSnapshot) {
        self.set_caption(snap.caption.clone());
        self.set_enabled(snap.enabled);
        self.set_visible(snap.visible);
        self.set_checked(snap.checked);
        self.set_shortcut(snap.shortcut);
        self.hint = snap.hint.clone();
        self.set_image_index(snap.image_index);
    }
}

/// Removes `&` accelerator markers (`&&` becomes `&`).
pub fn strip_accel(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A caption without its `&` markers, and the byte offset (in that text)
/// of the accelerator character, the one after a single `&`.
pub fn split_accel(s: &str) -> (String, Option<usize>) {
    let mut out = String::new();
    let mut at = None;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            match chars.peek() {
                Some('&') => {
                    out.push('&');
                    chars.next();
                }
                Some(_) if at.is_none() => at = Some(out.len()),
                _ => {}
            }
        } else {
            out.push(c);
        }
    }
    (out, at)
}

/// The accelerator of a caption (`&Save` → `s`), lower case.
pub fn accel_char(s: &str) -> Option<char> {
    let (text, at) = split_accel(s);
    text[at?..].chars().next().map(|c| c.to_ascii_lowercase())
}

/// The captions of one menu level with access keys unique among them
/// (`AutoHotkeys`).  An item keeps its own `&` letter unless an item
/// before it has that letter; the others get a free letter or digit of
/// their caption, word starts first, then capitals, then any.  When none
/// is free, items given a letter here (then, as a last resort, ones that
/// chose theirs) move to another of theirs to make room.  Separators,
/// captions left without a letter and the shortcut text after a tab keep
/// no new `&`.
pub fn assign_access_keys(captions: &[&str]) -> Vec<String> {
    struct Item<'a> {
        text: String,
        rest: &'a str,
        /// The letters it can take, best first, with their byte offsets.
        cands: Vec<(char, usize)>,
        own: Option<char>,
    }
    let items: Vec<Item> = captions
        .iter()
        .map(|c| {
            let (label, rest) = match c.find('\t') {
                Some(t) => (&c[..t], &c[t..]),
                None => (*c, ""),
            };
            let (text, at) = split_accel(label);
            let chars: Vec<(usize, char)> = text.char_indices().collect();
            let word_start = |i: usize| i == 0 || !chars[i - 1].1.is_alphanumeric();
            let mut order: Vec<usize> = at
                .and_then(|a| chars.iter().position(|(o, _)| *o == a))
                .into_iter()
                .collect();
            order.extend((0..chars.len()).filter(|&i| word_start(i)));
            order.extend((0..chars.len()).filter(|&i| chars[i].1.is_ascii_uppercase()));
            order.extend(0..chars.len());
            let mut cands: Vec<(char, usize)> = Vec::new();
            for i in order {
                let (o, ch) = chars[i];
                let k = ch.to_ascii_lowercase();
                if *c != "-" && ch.is_ascii_alphanumeric() && !cands.iter().any(|(x, _)| *x == k) {
                    cands.push((k, o));
                }
            }
            let own = at
                .and_then(|a| text[a..].chars().next())
                .map(|ch| ch.to_ascii_lowercase());
            Item {
                text,
                rest,
                cands,
                own,
            }
        })
        .collect();
    let n = items.len();
    let mut key: Vec<Option<char>> = vec![None; n];
    let mut chosen = vec![false; n];
    let mut owner: std::collections::HashMap<char, usize> = std::collections::HashMap::new();
    for (i, it) in items.iter().enumerate() {
        if let Some(k) = it.own.filter(|k| !owner.contains_key(k)) {
            owner.insert(k, i);
            key[i] = Some(k);
            chosen[i] = true;
        }
    }
    // Kuhn's augmenting path: `i` takes a free letter, or one whose
    // holder can move to another (holders that chose theirs only when
    // `bump_chosen`).
    fn place(
        i: usize,
        items: &[Item],
        key: &mut [Option<char>],
        owner: &mut std::collections::HashMap<char, usize>,
        chosen: &[bool],
        seen: &mut Vec<char>,
        bump_chosen: bool,
    ) -> bool {
        for &(k, _) in &items[i].cands {
            if seen.contains(&k) {
                continue;
            }
            seen.push(k);
            let movable = match owner.get(&k) {
                None => true,
                Some(&j) => {
                    (bump_chosen || !chosen[j])
                        && place(j, items, key, owner, chosen, seen, bump_chosen)
                }
            };
            if movable {
                owner.insert(k, i);
                key[i] = Some(k);
                return true;
            }
        }
        false
    }
    for bump_chosen in [false, true] {
        for i in 0..n {
            if key[i].is_none() && !items[i].cands.is_empty() {
                // The best free letter first, so the common case moves nothing.
                if let Some(&(k, _)) = items[i].cands.iter().find(|(k, _)| !owner.contains_key(k)) {
                    owner.insert(k, i);
                    key[i] = Some(k);
                } else {
                    place(
                        i,
                        &items,
                        &mut key,
                        &mut owner,
                        &chosen,
                        &mut Vec::new(),
                        bump_chosen,
                    );
                }
            }
        }
    }
    let escape = |s: &str| s.replace('&', "&&");
    captions
        .iter()
        .zip(&items)
        .zip(key)
        .map(|((c, it), k)| {
            if k.is_some() && k == it.own {
                return c.to_string();
            }
            match k.and_then(|k| it.cands.iter().find(|(x, _)| *x == k)) {
                Some(&(_, at)) => format!(
                    "{}&{}{}",
                    escape(&it.text[..at]),
                    escape(&it.text[at..]),
                    it.rest
                ),
                None if *c == "-" => c.to_string(),
                None => format!("{}{}", escape(&it.text), it.rest),
            }
        })
        .collect()
}

crate::impl_component!(MenuItem, class = "MenuItem", base = base);

impl Component for MenuItem {
    fn set_parent_component(&mut self, app: &mut App, parent: Option<ComponentId>) {
        let me = self.base.id();
        // An item cannot be nested under itself or one of its sub-items.
        if let Some(p) = parent {
            let mut cur = Some(p);
            for _ in 0..crate::app::MAX_PARENT_DEPTH {
                match cur {
                    Some(c) if c == me => return,
                    Some(c) => cur = app.get::<MenuItem>(c).and_then(|m| m.parent),
                    None => break,
                }
            }
        }
        if let Some(old) = self.parent {
            remove_from_container(app, old, me);
        }
        self.parent = parent;
        if let Some(p) = parent {
            add_to_container(app, p, me);
        }
        self.changed = true;
    }
    fn parent_component(&self) -> Option<ComponentId> {
        self.parent
    }
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove {
            if self.items.contains(&component) {
                self.items.retain(|i| *i != component);
                self.changed = true;
            }
            if self.parent == Some(component) {
                self.parent = None;
            }
            if self.action == Some(component) {
                self.action = None;
            }
        }
    }
}

fn add_to_container(app: &mut App, container: ComponentId, item: ComponentId) {
    let done = app.with_taken(container, |_, c| {
        if let Some(m) = c.downcast_mut::<MenuItem>() {
            if !m.items.contains(&item) {
                m.items.push(item);
            }
            m.changed = true;
        } else if let Some(m) = c.downcast_mut::<MainMenu>() {
            if !m.items.contains(&item) {
                m.items.push(item);
            }
            m.changed = true;
        } else if let Some(m) = c.downcast_mut::<PopupMenu>() {
            if !m.items.contains(&item) {
                m.items.push(item);
            }
            m.changed = true;
        }
    });
    if done.is_none() {
        // The container is taken out (it is creating its items): defer.
        app.defer_until_back(container, move |app| add_to_container(app, container, item));
    }
}

fn remove_from_container(app: &mut App, container: ComponentId, item: ComponentId) {
    app.with_taken(container, |_, c| {
        if let Some(m) = c.downcast_mut::<MenuItem>() {
            m.items.retain(|i| *i != item);
            m.changed = true;
        } else if let Some(m) = c.downcast_mut::<MainMenu>() {
            m.items.retain(|i| *i != item);
            m.changed = true;
        } else if let Some(m) = c.downcast_mut::<PopupMenu>() {
            m.items.retain(|i| *i != item);
            m.changed = true;
        }
    });
}

crate::published! {
    impl MenuItem {
        @base base;
        Caption: Str { get(s) s.caption.clone(); set(s, v) s.set_caption(v); }
        ShortCut: ShortCut { get(s) s.shortcut; set(s, v) s.set_shortcut(v); }
        Checked: Bool { get(s) s.checked; set(s, v) s.set_checked(v); }
        Enabled: Bool { get(s) s.enabled; set(s, v) s.set_enabled(v); }
        Visible: Bool { get(s) s.visible; set(s, v) s.set_visible(v); }
        RadioItem: Bool (radio_item, set_radio_item);
        GroupIndex: Int (group_index, set_group_index);
        AutoCheck: Bool (auto_check, set_auto_check);
        Default: Bool (default, set_default);
        Hint: Str (hint, set_hint);
        ImageIndex: Int (image_index, set_image_index);
        IconName: Str { get(s) s.icon.spec().to_string(); set(s, v) s.set_icon_name(&v); }
        Action: Ref (action);
        Break: Ident (break_, set_menu_break);
        AutoLineReduction: Ident (auto_line_reduction, set_auto_line_reduction);
        OnClick: Event (on_click);
        OnDrawItem: Event (on_draw_item);
        OnMeasureItem: Event (on_measure_item);
    }
}

/// `MainMenu`: assign it to `FormBase::set_menu`.
#[derive(Debug)]
pub struct MainMenu {
    pub(crate) base: ComponentBase,
    pub(crate) items: Vec<ComponentId>,
    pub(crate) changed: bool,
    pub(crate) images: Option<ComponentId>,
    /// `AutoMerge`: shown, the form's menu merges into the main form's.
    pub(crate) auto_merge: bool,
    pub(crate) auto_line_reduction: MenuAutoFlag,
    /// `AutoHotkeys`: at run time every item gets an access key unique in
    /// its menu ([`assign_access_keys`]).
    pub(crate) auto_hotkeys: MenuAutoFlag,
    /// The menu merged into this one (`Merge`), by `GroupIndex`.
    pub(crate) merged: Option<ComponentId>,
}

impl Default for MainMenu {
    fn default() -> Self {
        MainMenu {
            base: ComponentBase::default(),
            items: Vec::new(),
            changed: false,
            images: None,
            auto_merge: false,
            auto_line_reduction: MenuAutoFlag::Automatic,
            auto_hotkeys: MenuAutoFlag::Automatic,
            merged: None,
        }
    }
}

impl MainMenu {
    pub fn items(&self) -> &[ComponentId] {
        &self.items
    }
    /// `Images`: the image list the items' `ImageIndex` picks from.
    pub fn images(&self) -> Option<ComponentId> {
        self.images
    }
    pub fn set_images(&mut self, v: Option<ComponentId>) {
        if v != self.images {
            self.images = v;
            self.changed = true;
        }
    }
    crate::property! {
        /// `AutoMerge`: when the form shows, its menu merges into the main
        /// form's (an MDI child's always merges into the MDI form's).
        auto_merge, set_auto_merge: bool;
        /// `AutoLineReduction`: separators at the ends or doubled are
        /// hidden.
        auto_line_reduction, set_auto_line_reduction: MenuAutoFlag;
        /// `AutoHotkeys`: `maAutomatic` gives every item an access key
        /// unique in its menu at run time; `maManual` keeps the captions.
        auto_hotkeys, set_auto_hotkeys: MenuAutoFlag;
    }
    /// The menu merged into this one, if any.
    pub fn merged(&self) -> Option<ComponentId> {
        self.merged
    }
}

crate::impl_component!(MainMenu, class = "MainMenu", base = base);

impl Component for MainMenu {
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove && self.items.contains(&component) {
            self.items.retain(|i| *i != component);
            self.changed = true;
        }
        if op == Operation::Remove && self.images == Some(component) {
            self.set_images(None);
        }
        if op == Operation::Remove && self.merged == Some(component) {
            self.merged = None;
            self.changed = true;
        }
    }
}

crate::published! {
    impl MainMenu {
        @base base;
        Images: Ref (images, set_images);
        AutoMerge: Bool (auto_merge, set_auto_merge);
        AutoLineReduction: Ident (auto_line_reduction, set_auto_line_reduction);
        AutoHotkeys: Ident (auto_hotkeys, set_auto_hotkeys);
    }
}

/// `PopupMenu`: assign it to `ControlBase::popup_menu`; a right click shows it.
#[derive(Debug)]
pub struct PopupMenu {
    pub(crate) base: ComponentBase,
    pub(crate) items: Vec<ComponentId>,
    pub(crate) changed: bool,
    pub(crate) auto_popup: bool,
    /// The control that requested the popup (`PopupComponent`).
    pub(crate) popup_component: Option<ComponentId>,
    pub(crate) images: Option<ComponentId>,
    pub(crate) alignment: PopupAlignment,
    pub(crate) track_button: TrackButton,
    pub(crate) auto_line_reduction: MenuAutoFlag,
    /// `AutoHotkeys`: as [`MainMenu`]'s.
    pub(crate) auto_hotkeys: MenuAutoFlag,
    pub on_popup: Event<()>,
    /// `OnClose`: the menu went away (an item chosen or not).
    pub on_close: Event<()>,
}

impl Default for PopupMenu {
    fn default() -> Self {
        PopupMenu {
            base: ComponentBase::default(),
            items: Vec::new(),
            changed: true,
            auto_popup: true,
            popup_component: None,
            images: None,
            alignment: PopupAlignment::Left,
            track_button: TrackButton::RightButton,
            auto_line_reduction: MenuAutoFlag::Automatic,
            auto_hotkeys: MenuAutoFlag::Automatic,
            on_popup: Event::new(),
            on_close: Event::new(),
        }
    }
}

impl PopupMenu {
    pub fn items(&self) -> &[ComponentId] {
        &self.items
    }
    crate::property! {
        /// `AutoPopup`: a right click on a control that uses this menu
        /// shows it.
        auto_popup, set_auto_popup: bool;
        /// `Alignment`: where the menu opens around the point (native
        /// menus that support it).
        alignment, set_alignment: PopupAlignment;
        /// `TrackButton`: the button that picks items.
        track_button, set_track_button: TrackButton;
        /// `AutoLineReduction`: separators at the ends or doubled are
        /// hidden.
        auto_line_reduction, set_auto_line_reduction: MenuAutoFlag;
        /// `AutoHotkeys`: `maAutomatic` gives every item an access key
        /// unique in its menu at run time; `maManual` keeps the captions.
        auto_hotkeys, set_auto_hotkeys: MenuAutoFlag;
    }
    /// `PopupComponent`: the control that requested the popup.
    pub fn popup_component(&self) -> Option<ComponentId> {
        self.popup_component
    }
    /// `Images`: the image list the items' `ImageIndex` picks from.
    pub fn images(&self) -> Option<ComponentId> {
        self.images
    }
    pub fn set_images(&mut self, v: Option<ComponentId>) {
        if v != self.images {
            self.images = v;
            self.changed = true;
        }
    }
}

crate::impl_component!(PopupMenu, class = "PopupMenu", base = base);

impl Component for PopupMenu {
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove {
            self.items.retain(|i| *i != component);
            if self.popup_component == Some(component) {
                self.popup_component = None;
            }
            if self.images == Some(component) {
                self.set_images(None);
            }
        }
    }
}

crate::published! {
    impl PopupMenu {
        @base base;
        AutoPopup: Bool (auto_popup, set_auto_popup);
        Images: Ref (images, set_images);
        Alignment: Ident (alignment, set_alignment);
        TrackButton: Ident (track_button, set_track_button);
        AutoLineReduction: Ident (auto_line_reduction, set_auto_line_reduction);
        AutoHotkeys: Ident (auto_hotkeys, set_auto_hotkeys);
        OnPopup: Event (on_popup);
        OnClose: Event (on_close);
    }
}

// ---------------------------------------------------------------------------
// Application helpers
// ---------------------------------------------------------------------------

/// A flattened view of a menu for widgetsets and tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    pub id: ComponentId,
    pub depth: usize,
    pub caption: String,
    pub shortcut: String,
    pub checked: bool,
    pub enabled: bool,
    pub separator: bool,
    pub has_children: bool,
    /// Slash-separated plain captions from the root (`File/Open`).
    pub path: String,
}

impl App {
    /// The picture beside a menu item: its `ImageIndex` in the `Images` of
    /// the main or popup menu it belongs to.
    pub fn menu_item_image(&self, item: ComponentId) -> Option<&crate::graphics::Image> {
        let mi = self.get::<MenuItem>(item)?;
        let index = mi.image_index;
        if index < 0 {
            return mi.icon.image();
        }
        let mut cur = item;
        for _ in 0..64 {
            match self.get::<MenuItem>(cur) {
                Some(m) => cur = m.parent?,
                None => break,
            }
        }
        let images = self
            .get::<MainMenu>(cur)
            .map(|m| m.images)
            .or_else(|| self.get::<PopupMenu>(cur).map(|m| m.images))??;
        self.get::<crate::imglist::ImageList>(images)?.get(index)
    }

    /// The one-cell symbol a character-cell menu shows for `item`: that of its `IconName`, else of its image.
    pub fn menu_item_cell_glyph(&self, item: ComponentId) -> Option<char> {
        let mi = self.get::<MenuItem>(item)?;
        if mi.image_index < 0 {
            return crate::comctrls::cell_icons::glyph(mi.icon.spec());
        }
        let mut cur = item;
        while let Some(m) = self.get::<MenuItem>(cur) {
            cur = m.parent?;
        }
        let images = self
            .get::<MainMenu>(cur)
            .map(|m| m.images)
            .or_else(|| self.get::<PopupMenu>(cur).map(|m| m.images))??;
        self.get::<crate::imglist::ImageList>(images)?
            .cell_glyph(mi.image_index)
    }

    /// The direct items of a menu or menu item: at run time a main menu's
    /// with the menu merged into it (`Merge`), and without redundant
    /// separators where `AutoLineReduction` is on.
    /// A fingerprint of what a native menu built from `container` would
    /// show (WIN32-14): the visible items in order with caption, shortcut,
    /// separator, submenu, radio and default flags, the picture and `dpi`.
    /// With `with_state` also `checked` and `enabled`; without, `checked`
    /// of plain (non-radio) leaf items and `enabled` of leaf items are left
    /// out, so equal "structure" fingerprints mean the menu can be updated
    /// in place instead of being built again.
    #[doc(hidden)]
    pub fn menu_signature(&self, container: ComponentId, dpi: i32, with_state: bool) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        dpi.hash(&mut h);
        self.hash_menu(container, with_state, &mut h, 0);
        h.finish()
    }

    fn hash_menu(
        &self,
        container: ComponentId,
        with_state: bool,
        h: &mut std::collections::hash_map::DefaultHasher,
        depth: usize,
    ) {
        use std::hash::Hash;
        if depth > 32 {
            return;
        }
        for item in self.menu_items(container) {
            let Some(m) = self.get::<MenuItem>(item) else {
                continue;
            };
            if !m.visible() {
                continue;
            }
            let leaf = m.count() == 0;
            m.caption().hash(h);
            m.shortcut().to_string().hash(h);
            m.is_separator().hash(h);
            (!leaf).hash(h);
            m.radio_item().hash(h);
            m.default().hash(h);
            if with_state || !leaf || m.radio_item() {
                m.checked().hash(h);
            }
            if with_state || !leaf {
                m.enabled().hash(h);
            }
            match self.menu_item_image(item) {
                Some(img) => {
                    (img.width, img.height).hash(h);
                    if img.width > 0 && img.height > 0 {
                        img.pixel(0, 0).hash(h);
                        img.pixel(img.width / 2, img.height / 2).hash(h);
                        img.pixel(img.width - 1, img.height - 1).hash(h);
                    }
                }
                None => 0u8.hash(h),
            }
            if !leaf {
                self.hash_menu(item, with_state, h, depth + 1);
            }
        }
    }

    pub fn menu_items(&self, container: ComponentId) -> Vec<ComponentId> {
        let (items, reduce) = if let Some(m) = self.get::<MenuItem>(container) {
            (m.items.clone(), self.line_reduction(container))
        } else if let Some(m) = self.get::<MainMenu>(container) {
            let items = match m.merged.and_then(|o| self.get::<MainMenu>(o)) {
                Some(other) => self.merge_items(&m.items, &other.items),
                None => m.items.clone(),
            };
            (
                items,
                m.auto_line_reduction == MenuAutoFlag::Automatic && !m.base.is_designing(),
            )
        } else if let Some(m) = self.get::<PopupMenu>(container) {
            (
                m.items.clone(),
                m.auto_line_reduction == MenuAutoFlag::Automatic && !m.base.is_designing(),
            )
        } else {
            return Vec::new();
        };
        if reduce {
            self.reduce_lines(items)
        } else {
            items
        }
    }

    /// The items of a menu as they were added, without merging or line
    /// reduction (`Items[]`).
    pub fn menu_own_items(&self, container: ComponentId) -> Vec<ComponentId> {
        if let Some(m) = self.get::<MenuItem>(container) {
            return m.items.clone();
        }
        if let Some(m) = self.get::<MainMenu>(container) {
            return m.items.clone();
        }
        if let Some(m) = self.get::<PopupMenu>(container) {
            return m.items.clone();
        }
        Vec::new()
    }

    /// Whether `AutoLineReduction` applies to the sub-items of `item`.
    fn line_reduction(&self, item: ComponentId) -> bool {
        let mut cur = item;
        for _ in 0..64 {
            if let Some(m) = self.get::<MenuItem>(cur) {
                if m.base.is_designing() {
                    return false;
                }
                match m.auto_line_reduction {
                    MenuAutoFlag::Automatic => return true,
                    MenuAutoFlag::Manual => return false,
                    MenuAutoFlag::Parent => match m.parent {
                        Some(p) => cur = p,
                        None => return true,
                    },
                }
            } else if let Some(m) = self.get::<MainMenu>(cur) {
                return m.auto_line_reduction == MenuAutoFlag::Automatic;
            } else if let Some(m) = self.get::<PopupMenu>(cur) {
                return m.auto_line_reduction == MenuAutoFlag::Automatic;
            } else {
                return true;
            }
        }
        true
    }

    /// Drops separators that are first, last or follow another among the
    /// visible items.
    fn reduce_lines(&self, items: Vec<ComponentId>) -> Vec<ComponentId> {
        let is_sep = |i: &ComponentId| self.get::<MenuItem>(*i).is_some_and(|m| m.is_separator());
        let visible = |i: &ComponentId| self.get::<MenuItem>(*i).is_some_and(|m| m.visible());
        let mut out: Vec<ComponentId> = Vec::with_capacity(items.len());
        let mut last_sep = true;
        for i in items {
            if !visible(&i) {
                out.push(i);
                continue;
            }
            if is_sep(&i) {
                if last_sep {
                    continue;
                }
                last_sep = true;
            } else {
                last_sep = false;
            }
            out.push(i);
        }
        while let Some(pos) = out.iter().rposition(visible) {
            if is_sep(&out[pos]) {
                out.remove(pos);
            } else {
                break;
            }
        }
        out
    }

    /// `Merge`: `other`'s items replace this menu's of the same
    /// `GroupIndex` and go in between by `GroupIndex`.
    fn merge_items(&self, mine: &[ComponentId], other: &[ComponentId]) -> Vec<ComponentId> {
        let group = |i: &ComponentId| self.get::<MenuItem>(*i).map_or(0, |m| m.group_index);
        let theirs: Vec<i32> = other.iter().map(group).collect();
        let mut out: Vec<ComponentId> = mine
            .iter()
            .copied()
            .filter(|i| !theirs.contains(&group(i)))
            .collect();
        out.extend(other.iter().copied());
        crate::utils::small_sort_by_key(&mut out, group);
        out
    }

    /// `MainMenu.Merge(other)`: shows `other`'s items in `menu` (by
    /// `GroupIndex`) until `unmerge_menu`.
    pub fn merge_menu(&mut self, menu: ComponentId, other: Option<ComponentId>) {
        let other = other.filter(|o| *o != menu && self.get::<MainMenu>(*o).is_some());
        let Some(m) = self.get_mut::<MainMenu>(menu) else {
            return;
        };
        if m.merged != other {
            m.merged = other;
            m.changed = true;
        }
    }

    /// `MainMenu.Unmerge(other)`.
    pub fn unmerge_menu(&mut self, menu: ComponentId, other: ComponentId) {
        if self
            .get::<MainMenu>(menu)
            .is_some_and(|m| m.merged == Some(other))
        {
            self.merge_menu(menu, None);
        }
    }

    // ---- MenuItem methods ------------------------------------------------

    /// `Items[index]` of a menu or menu item.
    pub fn menu_item_at(&self, container: ComponentId, index: usize) -> Option<ComponentId> {
        self.menu_own_items(container).get(index).copied()
    }

    /// `Count` of a menu or menu item.
    pub fn menu_item_count(&self, container: ComponentId) -> usize {
        self.menu_own_items(container).len()
    }

    /// `IndexOf`.
    pub fn menu_index_of(&self, container: ComponentId, item: ComponentId) -> Option<usize> {
        self.menu_own_items(container)
            .iter()
            .position(|i| *i == item)
    }

    /// `Add`: moves (or puts) `item` under `container`, last.
    pub fn menu_add(&mut self, container: ComponentId, item: ComponentId) {
        self.with_taken(item, |app, c| c.set_parent_component(app, Some(container)));
    }

    /// `Insert`: `item` under `container` at `index`.
    pub fn menu_insert(&mut self, container: ComponentId, index: usize, item: ComponentId) {
        self.menu_add(container, item);
        self.set_menu_item_index(item, index);
    }

    /// `Delete(index)`: frees item `index` of `container`.
    pub fn menu_delete(&mut self, container: ComponentId, index: usize) {
        if let Some(i) = self.menu_item_at(container, index) {
            self.destroy(i);
        }
    }

    /// `Remove`: takes `item` out of its menu without freeing it.
    pub fn menu_remove(&mut self, item: ComponentId) {
        self.with_taken(item, |app, c| c.set_parent_component(app, None));
    }

    /// `Find(caption)`: the direct item with that caption (`&` ignored).
    pub fn menu_find(&self, container: ComponentId, caption: &str) -> Option<ComponentId> {
        let want = strip_accel(caption);
        self.menu_own_items(container).into_iter().find(|i| {
            self.get::<MenuItem>(*i)
                .is_some_and(|m| m.plain_caption().eq_ignore_ascii_case(&want))
        })
    }

    /// `AddSeparator`: a `-` item at the end of `container`.
    pub fn menu_add_separator(
        &mut self,
        owner: Option<ComponentId>,
        container: ComponentId,
    ) -> crate::component::Handle<MenuItem> {
        self.create_menu_item(owner, container, "-")
    }

    /// `PopupMenu.Popup(X, Y)`: shows `menu` at screen point `pos` and
    /// runs the item chosen; `OnClose` fires after.
    pub fn popup_menu(&mut self, menu: ComponentId, pos: Point) -> Option<ComponentId> {
        self.popup_at_screen(menu, pos)
    }

    /// `PopupMenu.Close`: closes the menu being shown.
    pub fn close_popup_menu(&mut self) {
        self.with_ws(|_, ws| ws.close_popup_menu());
    }

    /// Moves `item` to position `index` among its siblings.
    pub fn set_menu_item_index(&mut self, item: ComponentId, index: usize) {
        let Some(parent) = self.get::<MenuItem>(item).and_then(|m| m.parent) else {
            return;
        };
        self.with_taken(parent, |_, c| {
            let items = if let Some(m) = c.downcast_mut::<MenuItem>() {
                m.changed = true;
                &mut m.items
            } else if let Some(m) = c.downcast_mut::<MainMenu>() {
                m.changed = true;
                &mut m.items
            } else if let Some(m) = c.downcast_mut::<PopupMenu>() {
                m.changed = true;
                &mut m.items
            } else {
                return;
            };
            if let Some(from) = items.iter().position(|i| *i == item) {
                items.remove(from);
                items.insert(index.min(items.len()), item);
            }
        });
    }
    /// The position of `item` among its siblings.
    pub fn menu_item_index(&self, item: ComponentId) -> Option<usize> {
        let parent = self.get::<MenuItem>(item)?.parent?;
        self.menu_items(parent).iter().position(|i| *i == item)
    }

    /// Creates a menu item owned by `owner` under `parent` (a menu or an item).
    pub fn create_menu_item(
        &mut self,
        owner: Option<ComponentId>,
        parent: ComponentId,
        caption: &str,
    ) -> crate::component::Handle<MenuItem> {
        let h = self.create::<MenuItem>(owner);
        self.get_mut::<MenuItem>(h).unwrap().set_caption(caption);
        self.with_taken(h.id(), |app, c| c.set_parent_component(app, Some(parent)));
        h
    }

    /// Every visible item of `container`, depth first.
    pub fn menu_entries(&self, container: ComponentId) -> Vec<MenuEntry> {
        fn walk(app: &App, c: ComponentId, depth: usize, prefix: &str, out: &mut Vec<MenuEntry>) {
            if depth > 256 {
                return;
            }
            for id in app.menu_items(c) {
                let Some(m) = app.get::<MenuItem>(id) else {
                    continue;
                };
                if !m.visible() {
                    continue;
                }
                let plain = m.plain_caption();
                let path = if prefix.is_empty() {
                    plain.clone()
                } else {
                    format!("{prefix}/{plain}")
                };
                out.push(MenuEntry {
                    id,
                    depth,
                    caption: plain,
                    shortcut: m.shortcut().to_string(),
                    checked: m.checked(),
                    enabled: m.enabled(),
                    separator: m.is_separator(),
                    has_children: !m.items.is_empty(),
                    path: path.clone(),
                });
                walk(app, id, depth + 1, &path, out);
            }
        }
        let mut out = Vec::new();
        walk(self, container, 0, "", &mut out);
        out
    }

    /// Finds an item by plain caption path (`File/Open`), case-insensitively.
    pub fn find_menu_item(&self, container: ComponentId, path: &str) -> Option<ComponentId> {
        self.menu_entries(container)
            .into_iter()
            .find(|e| e.path.eq_ignore_ascii_case(path))
            .map(|e| e.id)
    }

    /// `MenuItem.Click`.
    pub fn menu_click(&mut self, item: ComponentId) -> bool {
        let r = self
            .with_taken_as::<MenuItem, _>(item, |app, m| m.click(app))
            .is_some();
        self.sync();
        r
    }

    /// Shows a popup menu at `pos` (form client coordinates) and runs the
    /// chosen item.  Returns the chosen item.
    pub fn popup(
        &mut self,
        menu: ComponentId,
        form: ComponentId,
        pos: Point,
        popup_component: Option<ComponentId>,
    ) -> Option<ComponentId> {
        self.run_popup(menu, popup_component, |app, ws| {
            ws.show_popup_menu(app, menu, form, pos)
        })
    }

    /// Shows a popup menu as the drop-down of `anchor` (form client coordinates): below it,
    /// never over it, scrolling when the room below is too small; then runs the chosen item.
    pub fn drop_down(
        &mut self,
        menu: ComponentId,
        form: ComponentId,
        anchor: Rect,
        popup_component: Option<ComponentId>,
    ) -> Option<ComponentId> {
        self.run_popup(menu, popup_component, |app, ws| {
            ws.show_drop_down_menu(app, menu, form, anchor)
        })
    }

    fn run_popup(
        &mut self,
        menu: ComponentId,
        popup_component: Option<ComponentId>,
        show: impl FnOnce(&mut App, &mut dyn crate::widgetset::Widgetset) -> Option<ComponentId>,
    ) -> Option<ComponentId> {
        if let Some(m) = self.get_mut::<PopupMenu>(menu) {
            m.popup_component = popup_component;
        }
        self.with_taken_as::<PopupMenu, _>(menu, |app, m| {
            crate::fire!(m.on_popup, app, m, &mut ())
        });
        self.sync();
        let chosen = self.with_ws(show);
        self.with_taken_as::<PopupMenu, _>(menu, |app, m| {
            crate::fire!(m.on_close, app, m, &mut ())
        });
        if let Some(item) = chosen {
            self.menu_click(item);
        }
        chosen
    }

    /// Shows popup `menu` at a screen position (a tray icon's menu) and
    /// runs the item chosen.
    pub fn popup_at_screen(&mut self, menu: ComponentId, pos: Point) -> Option<ComponentId> {
        self.with_taken_as::<PopupMenu, _>(menu, |app, m| {
            crate::fire!(m.on_popup, app, m, &mut ())
        });
        self.sync();
        let chosen = self.with_ws(|app, ws| ws.show_popup_menu_at(app, menu, pos));
        self.with_taken_as::<PopupMenu, _>(menu, |app, m| {
            crate::fire!(m.on_close, app, m, &mut ())
        });
        if let Some(item) = chosen {
            self.menu_click(item);
        }
        chosen
    }

    /// The form whose main menu contains `item`, if any (a menu merged
    /// into another: the form showing that one).
    pub fn menu_form(&self, item: ComponentId) -> Option<ComponentId> {
        let mut cur = item;
        for _ in 0..64 {
            if self.get::<MainMenu>(cur).is_some() {
                let host = self
                    .registry
                    .iter()
                    .find(|(_, c)| {
                        c.downcast_ref::<MainMenu>()
                            .is_some_and(|m| m.merged == Some(cur))
                    })
                    .map(|(id, _)| id);
                let shown = host.unwrap_or(cur);
                return self.screen.forms().iter().copied().find(|f| {
                    self.form(*f)
                        .is_some_and(|x| x.form().menu() == Some(shown))
                });
            }

            let m = self.get::<MenuItem>(cur)?;
            cur = m.parent?;
        }
        None
    }

    /// The main or popup menu `item` is in.
    fn menu_root(&self, item: ComponentId) -> ComponentId {
        let mut cur = item;
        for _ in 0..crate::app::MAX_PARENT_DEPTH {
            match self.get::<MenuItem>(cur).and_then(|m| m.parent) {
                Some(p) => cur = p,
                None => break,
            }
        }
        cur
    }

    /// `RethinkHotkeys`: gives the visible items of `container` and of its
    /// submenus access keys unique in their menu ([`assign_access_keys`]).
    pub fn rethink_hotkeys(&mut self, container: ComponentId) {
        let mut stack = vec![(container, 0)];
        while let Some((menu, depth)) = stack.pop() {
            let items: Vec<ComponentId> = self
                .menu_own_items(menu)
                .into_iter()
                .filter(|i| self.get::<MenuItem>(*i).is_some_and(|m| m.visible()))
                .collect();
            let captions: Vec<String> = items
                .iter()
                .filter_map(|i| self.get::<MenuItem>(*i).map(|m| m.caption.clone()))
                .collect();
            let refs: Vec<&str> = captions.iter().map(String::as_str).collect();
            for ((id, old), new) in items.iter().zip(&captions).zip(assign_access_keys(&refs)) {
                if *old != new
                    && let Some(m) = self.get_mut::<MenuItem>(*id)
                {
                    m.set_caption(new);
                }
                if depth < crate::app::MAX_PARENT_DEPTH {
                    stack.push((*id, depth + 1));
                }
            }
        }
    }

    /// Marks forms whose menus changed so the widgetset rebuilds them.
    pub(crate) fn flush_menu_changes(&mut self) {
        // Menus with `AutoHotkeys` get their access keys again first.
        let mut roots: Vec<ComponentId> = Vec::new();
        for (id, c) in self.registry.iter() {
            if c.downcast_ref::<MenuItem>().is_some_and(|m| m.changed)
                || c.downcast_ref::<PopupMenu>().is_some_and(|m| m.changed)
                || c.downcast_ref::<MainMenu>().is_some_and(|m| m.changed)
            {
                let root = self.menu_root(id);
                if !roots.contains(&root) {
                    roots.push(root);
                }
            }
        }
        for root in roots {
            let auto = self
                .get::<MainMenu>(root)
                .map(|m| (m.auto_hotkeys, m.base.is_designing()))
                .or_else(|| {
                    self.get::<PopupMenu>(root)
                        .map(|m| (m.auto_hotkeys, m.base.is_designing()))
                });
            if auto == Some((MenuAutoFlag::Automatic, false)) {
                self.rethink_hotkeys(root);
            }
            if let Some(m) = self.get_mut::<PopupMenu>(root) {
                m.changed = false;
            }
        }
        let changed: Vec<ComponentId> = self
            .registry
            .iter()
            .filter(|(_, c)| {
                c.downcast_ref::<MenuItem>().is_some_and(|m| m.changed)
                    || c.downcast_ref::<MainMenu>().is_some_and(|m| m.changed)
            })
            .map(|(id, _)| id)
            .collect();
        let taken: Vec<ComponentId> = self
            .screen
            .forms()
            .iter()
            .copied()
            .filter(|f| self.registry.is_taken(*f))
            .collect();
        for id in changed {
            let form = self.menu_form(id);
            if let Some(m) = self.get_mut::<MenuItem>(id) {
                m.changed = false;
            } else if let Some(m) = self.get_mut::<MainMenu>(id) {
                m.changed = false;
            }
            match form.and_then(|f| self.control_mut(f)) {
                Some(fc) => fc.ctl_mut().mark_dirty(Dirty::CONTENT | Dirty::PAINT),
                // Its form may be out of the registry while its own handler runs (`with_taken_as`): the
                // change counts again when the form is back, else its native menu keeps the old state (a
                // check mark set by a command stayed on the item it was on).
                None => {
                    for f in &taken {
                        self.defer_until_back(*f, move |app| {
                            if let Some(m) = app.get_mut::<MenuItem>(id) {
                                m.changed = true;
                            } else if let Some(m) = app.get_mut::<MainMenu>(id) {
                                m.changed = true;
                            }
                        });
                    }
                }
            }
        }
    }

    /// Menu items whose shortcut matches, for shortcut routing.
    pub(crate) fn menu_shortcut_items(&self, hit: &dyn Fn(&ShortCut) -> bool) -> Vec<ComponentId> {
        self.registry
            .iter()
            .filter(|(_, c)| {
                c.downcast_ref::<MenuItem>()
                    .is_some_and(|m| m.enabled() && m.visible() && hit(&m.shortcut()))
            })
            .map(|(id, _)| id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::app::App;
    use crate::controls::Dirty;
    use crate::forms::Form;
    use crate::menus::MainMenu;

    /// A menu item changed while its form is out of the registry (a command of the form runs) and
    /// the app syncs meanwhile: the form's menu is still rebuilt once the form is back.
    #[test]
    fn a_menu_change_made_while_the_form_is_taken_reaches_the_form() {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        let menu = app.create::<MainMenu>(Some(f.id()));
        let top = app.create_menu_item(Some(f.id()), menu.id(), "&View");
        let item = app.create_menu_item(Some(f.id()), top.id(), "&Compact");
        app[f].set_menu(Some(menu.id()));
        app.show_form(f);
        app.sync();
        app.with_taken_as::<Form, _>(f.id(), |app, _| {
            app[item].set_checked(true);
            app.sync();
        });
        app.flush_menu_changes();
        let dirty = app.control(f.id()).unwrap().ctl().dirty();
        assert!(
            dirty.contains(Dirty::CONTENT),
            "the form's menu is built again: {dirty:?}"
        );
        assert!(app[item].checked());
    }
}
