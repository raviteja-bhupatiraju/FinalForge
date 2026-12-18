//! `Ribbon`: a tab strip over a row of command groups (large and small
//! buttons, toggles, split buttons), drawn with the canvas for every
//! widgetset.  The program fills it with plain data ([`RibbonTab`],
//! [`RibbonGroup`], [`RibbonItem`]) and runs the command ids it reports
//! ([`Ribbon::on_command`]); the ribbon owns no command logic, so enabled
//! and checked state are pushed in with [`Ribbon::set_item_state`].
//!
//! The width decides the form of each group (see [`Ribbon::layout`], a pure
//! function of the data, the width and the UI scale): from the rightmost
//! group on, large buttons become small, then icon-only; if that is not
//! enough the groups collapse into drop-down buttons, again from the right.
//! A group marked [`RibbonGroup::overflow`] takes the width the others leave:
//! as many of its buttons as fit show as small buttons, the rest go into a
//! narrow drop-down button at its end.

use std::collections::BTreeSet;

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle, TextMetrics};
use crate::menus::{PopupMenu, accel_char, assign_access_keys, strip_accel};
use crate::messages::*;
use crate::types::*;

/// `OnCommand` of a [`Ribbon`]: the id of the button pressed (or of the
/// menu entry chosen from a split button or a collapsed group).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RibbonCommandArgs {
    pub id: String,
}

/// `OnContext` of a [`Ribbon`]: a right click anywhere on it, at `pos` (form client coordinates).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RibbonContextArgs {
    pub pos: Point,
}

/// How big a button is drawn: icon over caption, icon beside caption, or
/// the icon alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RibbonItemSize {
    #[default]
    Large,
    Small,
    SmallIconOnly,
}

/// One entry of the menu a split button opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RibbonMenuEntry {
    pub id: String,
    pub caption: String,
}

/// What a button does when pressed.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum RibbonItemKind {
    #[default]
    Button,
    /// Shows its checked state.
    Toggle,
    /// The button runs its own id; the arrow opens a menu of entries.
    Split(Vec<RibbonMenuEntry>),
}

/// A button: `id` is the command id reported by `on_command`.
#[derive(Clone, Debug, PartialEq)]
pub struct RibbonItem {
    pub id: String,
    /// With an `&` access key (the key tips use it).
    pub caption: String,
    /// An icon name or spec ([`crate::iconhook::draw_icon`]).
    pub icon: String,
    pub hint: String,
    pub size: RibbonItemSize,
    pub kind: RibbonItemKind,
    pub enabled: bool,
    pub checked: bool,
}

impl RibbonItem {
    pub fn new(id: &str, caption: &str) -> Self {
        RibbonItem {
            id: id.to_string(),
            caption: caption.to_string(),
            icon: String::new(),
            hint: String::new(),
            size: RibbonItemSize::Large,
            kind: RibbonItemKind::Button,
            enabled: true,
            checked: false,
        }
    }
    pub fn icon(self, icon: impl Into<String>) -> Self {
        RibbonItem {
            icon: icon.into(),
            ..self
        }
    }
    pub fn hint(self, hint: impl Into<String>) -> Self {
        RibbonItem {
            hint: hint.into(),
            ..self
        }
    }
    pub fn size(self, size: RibbonItemSize) -> Self {
        RibbonItem { size, ..self }
    }
    pub fn toggle(self) -> Self {
        RibbonItem {
            kind: RibbonItemKind::Toggle,
            ..self
        }
    }
    pub fn split(self, entries: Vec<RibbonMenuEntry>) -> Self {
        RibbonItem {
            kind: RibbonItemKind::Split(entries),
            ..self
        }
    }
    fn is_split(&self) -> bool {
        matches!(self.kind, RibbonItemKind::Split(_))
    }
}

/// A captioned set of buttons.
#[derive(Clone, Debug, PartialEq)]
pub struct RibbonGroup {
    pub caption: String,
    pub items: Vec<RibbonItem>,
    /// Fills the spare width with its buttons; those that do not fit are in its drop-down.
    pub overflow: bool,
}

impl RibbonGroup {
    pub fn new(caption: &str, items: Vec<RibbonItem>) -> Self {
        RibbonGroup {
            caption: caption.to_string(),
            items,
            overflow: false,
        }
    }
    pub fn overflow(self) -> Self {
        RibbonGroup {
            overflow: true,
            ..self
        }
    }
}

/// A tab of the ribbon; a contextual one gets an accent mark.
#[derive(Clone, Debug, PartialEq)]
pub struct RibbonTab {
    pub id: String,
    /// With an `&` access key (the key tips use it).
    pub caption: String,
    pub groups: Vec<RibbonGroup>,
    pub contextual: bool,
}

impl RibbonTab {
    pub fn new(id: &str, caption: &str, groups: Vec<RibbonGroup>) -> Self {
        RibbonTab {
            id: id.to_string(),
            caption: caption.to_string(),
            groups,
            contextual: false,
        }
    }
    pub fn contextual(self) -> Self {
        RibbonTab {
            contextual: true,
            ..self
        }
    }
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

/// Metrics at 100 percent, in logical pixels.
const TAB_H: i32 = 26;
const TAB_PAD: i32 = 14;
const PAD: i32 = 4;
const GAP: i32 = 8;
const SMALL_H: i32 = 22;
const LARGE_H: i32 = 3 * SMALL_H;
const CAPTION_H: i32 = 16;
const BODY_H: i32 = PAD + LARGE_H + CAPTION_H + PAD;
const ICON_S: i32 = 16;
const ICON_L: i32 = 32;
const LARGE_MIN_W: i32 = 44;
const ARROW_W: i32 = 14;
const ARROW_ROW_H: i32 = 18;
/// The drop-down button at the end of an overflow group.
const MORE_W: i32 = 18;
/// The narrowest column of cut captions an overflow group shows.
const MIN_COL_W: i32 = 96;
const FACE_INSET: i32 = 1;
/// The font size the metrics above are made for.
const REFERENCE_POINTS: i32 = 9;

/// What a group shows: all its buttons as declared, the large ones small,
/// every button icon-only, or one drop-down button for the group.  The
/// order is the order of the shrink steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum GroupShrink {
    #[default]
    Full,
    Small,
    IconOnly,
    DropDown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TabLayout {
    /// Index in the ribbon's tabs.
    pub index: usize,
    pub id: String,
    pub rect: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ItemLayout {
    /// Index of the group in the selected tab, and of the item in it.
    pub group: usize,
    pub item: usize,
    pub id: String,
    pub size: RibbonItemSize,
    pub rect: Rect,
    /// The drop-down part of a split button (inside `rect`).
    pub arrow: Option<Rect>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroupLayout {
    /// Index in the selected tab.
    pub group: usize,
    pub rect: Rect,
    /// Where the group's caption is drawn (empty for a drop-down group).
    pub caption: Rect,
    pub shrink: GroupShrink,
    pub items: Vec<ItemLayout>,
    /// The drop-down button of a collapsed group, or of the buttons an
    /// overflow group has no room for.
    pub button: Option<Rect>,
    /// The first button that is in the drop-down rather than on the ribbon.
    pub more_from: usize,
}

/// Where everything is, in client coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub tabs: Vec<TabLayout>,
    /// The groups of the selected tab (none while they are hidden).
    pub groups: Vec<GroupLayout>,
    pub height: i32,
}

impl Layout {
    pub fn item(&self, id: &str) -> Option<&ItemLayout> {
        self.groups
            .iter()
            .flat_map(|g| &g.items)
            .find(|i| i.id == id)
    }

    fn item_at(&self, group: usize, item: usize) -> Option<&ItemLayout> {
        self.groups
            .iter()
            .flat_map(|g| &g.items)
            .find(|i| i.group == group && i.item == item)
    }
}

/// The measures of one layout: text metrics, font and UI scale.
struct Measure<'a> {
    m: &'a dyn TextMetrics,
    font: &'a Font,
    scale: f64,
}

impl Measure<'_> {
    fn px(&self, v: i32) -> i32 {
        scaled(v, self.scale)
    }
    fn text(&self, caption: &str) -> i32 {
        self.m.text_width(&strip_accel(caption), self.font)
    }
}

fn scaled(v: i32, scale: f64) -> i32 {
    (f64::from(v) * scale).round() as i32
}

/// The size a button of `declared` size has in a group shrunk to `level`.
fn shrunk(declared: RibbonItemSize, level: GroupShrink, has_icon: bool) -> RibbonItemSize {
    match (level, declared) {
        (GroupShrink::Full, s) => s,
        (GroupShrink::Small, RibbonItemSize::Large) => RibbonItemSize::Small,
        (GroupShrink::Small, s) => s,
        _ if has_icon => RibbonItemSize::SmallIconOnly,
        _ => RibbonItemSize::Small,
    }
}

/// The levels of the groups for `fits`: the rightmost group shrinks through
/// `Small` and `IconOnly`, then the next one to its left, and so on, one step
/// at a time until the row fits; only when every group is icon-only do the
/// groups collapse, rightmost first.  Collapsing frees width, which the
/// groups to the left of the collapsed ones then take back, leftmost first.
fn shrink_plan(n: usize, fits: impl Fn(&[GroupShrink]) -> bool) -> Vec<GroupShrink> {
    use GroupShrink::*;
    let shrunk = (0..n)
        .rev()
        .flat_map(|g| [(g, Small), (g, IconOnly)])
        .chain((0..n).rev().map(|g| (g, DropDown)))
        .try_fold(vec![Full; n], |mut levels, (g, step)| {
            if fits(&levels) {
                return Err(levels);
            }
            levels[g] = step;
            Ok(levels)
        })
        .unwrap_or_else(|levels| levels);
    regain(shrunk, fits)
}

/// Gives each group left of the collapsed ones the largest form that still
/// fits, never larger than the group to its left has.
fn regain(levels: Vec<GroupShrink>, fits: impl Fn(&[GroupShrink]) -> bool) -> Vec<GroupShrink> {
    use GroupShrink::*;
    let kept = levels.iter().take_while(|l| **l != DropDown).count();
    (0..kept).fold(levels, |mut levels, g| {
        let floor = if g == 0 { Full } else { levels[g - 1] };
        levels[g] = [Full, Small, IconOnly]
            .into_iter()
            .filter(|l| *l >= floor && *l <= levels[g])
            .find(|l| fits(&[&levels[..g], &[*l], &levels[g + 1..]].concat()))
            .unwrap_or(levels[g]);
        levels
    })
}

/// Button columns: a large button alone, small ones stacked three high.
fn columns(sizes: &[RibbonItemSize]) -> Vec<Vec<usize>> {
    sizes
        .iter()
        .enumerate()
        .fold(Vec::new(), |mut cols, (i, s)| {
            match cols.last_mut() {
                Some(col)
                    if *s != RibbonItemSize::Large
                        && col.len() < 3
                        && sizes[col[0]] != RibbonItemSize::Large =>
                {
                    col.push(i)
                }
                _ => cols.push(vec![i]),
            }
            cols
        })
}

fn item_width(item: &RibbonItem, size: RibbonItemSize, mx: &Measure) -> i32 {
    let text = mx.text(&item.caption);
    let arrow = if item.is_split() && size != RibbonItemSize::Large {
        mx.px(ARROW_W)
    } else {
        0
    };
    arrow
        + match size {
            RibbonItemSize::Large => (text + mx.px(2 * PAD)).max(mx.px(LARGE_MIN_W)),
            RibbonItemSize::Small if item.icon.is_empty() => mx.px(2 * PAD) + text,
            RibbonItemSize::Small => mx.px(3 * PAD + ICON_S) + text,
            RibbonItemSize::SmallIconOnly => mx.px(ICON_S + 2 * PAD),
        }
}

/// A button placed in its group, relative to the group's content origin.
struct Placed {
    item: usize,
    size: RibbonItemSize,
    rect: Rect,
    arrow: Option<Rect>,
}

fn place(
    item: &RibbonItem,
    index: usize,
    size: RibbonItemSize,
    x: i32,
    row: usize,
    w: i32,
    mx: &Measure,
) -> Placed {
    let large = size == RibbonItemSize::Large;
    let rect = if large {
        Rect::bounds(x, 0, w, mx.px(LARGE_H))
    } else {
        Rect::bounds(x, row as i32 * mx.px(SMALL_H), w, mx.px(SMALL_H))
    };
    let arrow = item.is_split().then(|| {
        if large {
            Rect::new(
                rect.left,
                rect.bottom - mx.px(ARROW_ROW_H),
                rect.right,
                rect.bottom,
            )
        } else {
            Rect::new(
                rect.right - mx.px(ARROW_W),
                rect.top,
                rect.right,
                rect.bottom,
            )
        }
    });
    Placed {
        item: index,
        size,
        rect,
        arrow,
    }
}

/// The buttons of `group` at `level` and the width the group needs.
fn arrange(group: &RibbonGroup, level: GroupShrink, mx: &Measure) -> (Vec<Placed>, i32) {
    let sizes: Vec<_> = group
        .items
        .iter()
        .map(|i| shrunk(i.size, level, !i.icon.is_empty()))
        .collect();
    let (placed, used) = columns(&sizes)
        .iter()
        .fold((Vec::new(), 0), |(mut out, x), col| {
            let w = col
                .iter()
                .map(|&i| item_width(&group.items[i], sizes[i], mx))
                .max()
                .unwrap_or(0);
            out.extend(
                col.iter()
                    .enumerate()
                    .map(|(row, &i)| place(&group.items[i], i, sizes[i], x, row, w, mx)),
            );
            (out, x + w)
        });
    (placed, used.max(mx.text(&group.caption)) + mx.px(2 * PAD))
}

fn drop_down_width(group: &RibbonGroup, mx: &Measure) -> i32 {
    (mx.text(&group.caption) + mx.px(2 * PAD)).max(mx.px(LARGE_MIN_W))
}

fn group_width(group: &RibbonGroup, level: GroupShrink, mx: &Measure) -> i32 {
    match level {
        GroupShrink::DropDown => drop_down_width(group, mx),
        _ => arrange(group, level, mx).1,
    }
}

fn place_group(
    index: usize,
    group: &RibbonGroup,
    level: GroupShrink,
    x: i32,
    mx: &Measure,
) -> GroupLayout {
    let top = mx.px(TAB_H);
    let content = (x + mx.px(PAD), top + mx.px(PAD));
    if level == GroupShrink::DropDown {
        let rect = Rect::bounds(x, top, drop_down_width(group, mx), mx.px(BODY_H));
        return GroupLayout {
            group: index,
            rect,
            caption: Rect::default(),
            shrink: level,
            items: Vec::new(),
            button: Some(Rect::new(
                rect.left,
                content.1,
                rect.right,
                rect.bottom - mx.px(PAD),
            )),
            more_from: 0,
        };
    }
    let (placed, width) = arrange(group, level, mx);
    let rect = Rect::bounds(x, top, width, mx.px(BODY_H));
    shown_group(index, group, level, rect, placed, None, mx)
}

/// A group with its buttons on the ribbon (all of them unless `button` holds the rest).
fn shown_group(
    index: usize,
    group: &RibbonGroup,
    level: GroupShrink,
    rect: Rect,
    placed: Vec<Placed>,
    button: Option<Rect>,
    mx: &Measure,
) -> GroupLayout {
    let content = (rect.left + mx.px(PAD), rect.top + mx.px(PAD));
    GroupLayout {
        group: index,
        rect,
        caption: Rect::new(
            rect.left,
            rect.bottom - mx.px(PAD + CAPTION_H),
            rect.right,
            rect.bottom - mx.px(PAD),
        ),
        shrink: level,
        more_from: placed.len(),
        items: placed
            .into_iter()
            .map(|p| ItemLayout {
                group: index,
                item: p.item,
                id: group.items[p.item].id.clone(),
                size: p.size,
                rect: p.rect.offset(content.0, content.1),
                arrow: p.arrow.map(|a| a.offset(content.0, content.1)),
            })
            .collect(),
        button,
    }
}

/// The least width of an overflow group: its caption over the drop-down button.
fn overflow_min_width(group: &RibbonGroup, mx: &Measure) -> i32 {
    mx.text(&group.caption).max(mx.px(MORE_W)) + mx.px(2 * PAD)
}

/// The width `group` asks for while the row is planned.
fn planned_width(group: &RibbonGroup, level: GroupShrink, mx: &Measure) -> i32 {
    if group.overflow {
        overflow_min_width(group, mx)
    } else {
        group_width(group, level, mx)
    }
}

/// An overflow group in at most `avail` width: whole columns of small buttons from the first,
/// while they fit, then a drop-down button for the rest.  With room for no column it is a
/// collapsed group.
fn place_overflow(
    index: usize,
    group: &RibbonGroup,
    x: i32,
    avail: i32,
    mx: &Measure,
) -> GroupLayout {
    let n = group.items.len();
    let size = |i: &RibbonItem| {
        if i.caption.is_empty() && !i.icon.is_empty() {
            RibbonItemSize::SmallIconOnly
        } else {
            RibbonItemSize::Small
        }
    };
    let sizes: Vec<_> = group.items.iter().map(size).collect();
    let (room, more_w) = (avail - mx.px(2 * PAD), mx.px(MORE_W));
    let width_of = |col: &[usize]| {
        col.iter()
            .map(|&i| item_width(&group.items[i], sizes[i], mx))
            .max()
            .unwrap_or(0)
    };
    // The longest start of `col` that fits at `cx`: the whole column, or for the last one shown, fewer rows.
    let fitting = |col: &[usize], cx: i32| {
        (1..=col.len()).rev().find(|&k| {
            let rest = col[k - 1] + 1 < n;
            cx + width_of(&col[..k]) + if rest { more_w } else { 0 } <= room
        })
    };
    let (placed, used) = columns(&sizes)
        .iter()
        .try_fold((Vec::new(), 0), |(mut out, cx), col| {
            let left = room
                - cx
                - if col.last().is_some_and(|&l| l + 1 < n) {
                    more_w
                } else {
                    0
                };
            let (part, w) = match fitting(col, cx) {
                Some(k) => (&col[..k], width_of(&col[..k])),
                // A last column of cut captions (the hint has the whole name) rather than empty room.
                None if left >= mx.px(MIN_COL_W) => (&col[..], left),
                None => return Err((out, cx)),
            };
            out.extend(
                part.iter()
                    .enumerate()
                    .map(|(row, &i)| place(&group.items[i], i, sizes[i], cx, row, w, mx)),
            );
            if part.len() < col.len() || w < width_of(col) {
                Err((out, cx + w))
            } else {
                Ok((out, cx + w))
            }
        })
        .unwrap_or_else(|e| e);
    if placed.is_empty() && n > 0 {
        return place_group(index, group, GroupShrink::DropDown, x, mx);
    }
    let hidden = placed.len() < n;
    let inner = used + if hidden { more_w } else { 0 };
    let rect = Rect::bounds(
        x,
        mx.px(TAB_H),
        inner.max(mx.text(&group.caption)) + mx.px(2 * PAD),
        mx.px(BODY_H),
    );
    let top = rect.top + mx.px(PAD);
    let button = hidden.then(|| {
        Rect::new(
            rect.right - mx.px(PAD) - more_w,
            top,
            rect.right - mx.px(PAD),
            top + mx.px(LARGE_H),
        )
    });
    shown_group(index, group, GroupShrink::Full, rect, placed, button, mx)
}

/// The key of each tip: the `&` keys of the captions made unique, then, for a caption whose
/// letters are all taken, a free letter or digit (drop-down buttons first, then left to right).
/// Only a tab of more than 36 stops leaves some without a key.
fn tip_keys(captions: &[&str], drop_downs: &[bool]) -> Vec<Option<char>> {
    let mut keys: Vec<Option<char>> = assign_access_keys(captions)
        .iter()
        .map(|c| accel_char(c))
        .collect();
    let mut free = ('a'..='z')
        .chain('0'..='9')
        .filter(|c| !keys.contains(&Some(*c)))
        .collect::<Vec<_>>()
        .into_iter();
    let bare = |first: bool| {
        (0..keys.len())
            .filter(move |&i| drop_downs.get(i) == Some(&first))
            .collect::<Vec<_>>()
    };
    for i in [bare(true), bare(false)].concat() {
        if keys[i].is_none() {
            keys[i] = free.next();
        }
    }
    keys
}

/// What the pointer or the keyboard can be on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    /// Index in the ribbon's tabs.
    Tab(usize),
    /// Group and item of the selected tab.
    Item(usize, usize),
    /// The drop-down part of a split button.
    Arrow(usize, usize),
    /// The drop-down button of a collapsed group.
    Group(usize),
}

impl Target {
    /// The target the keyboard stops at (a split button is one stop).
    fn stop(self) -> Target {
        match self {
            Target::Arrow(g, i) => Target::Item(g, i),
            t => t,
        }
    }
}

/// The level of key tips shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TipLevel {
    Tabs,
    Items,
}

/// A key tip: press `key` to open tab `id` or run button `id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyTip {
    pub id: String,
    pub key: char,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// The stops of the keyboard in tab order: the tabs, then the buttons.
fn stops(l: &Layout) -> Vec<(Target, Rect)> {
    let tabs = l.tabs.iter().map(|t| (Target::Tab(t.index), t.rect));
    let body = l.groups.iter().flat_map(|g| {
        let items = g
            .items
            .iter()
            .map(|i| (Target::Item(i.group, i.item), i.rect));
        items.chain(g.button.map(|b| (Target::Group(g.group), b)))
    });
    tabs.chain(body).collect()
}

/// What is at `p`.
fn hit(l: &Layout, p: Point) -> Option<Target> {
    let tab = l
        .tabs
        .iter()
        .find(|t| t.rect.contains(p))
        .map(|t| Target::Tab(t.index));
    let body = l.groups.iter().find_map(|g| {
        let item = g
            .items
            .iter()
            .find(|i| i.rect.contains(p))
            .map(|i| match i.arrow {
                Some(a) if a.contains(p) => Target::Arrow(i.group, i.item),
                _ => Target::Item(i.group, i.item),
            });
        item.or_else(|| {
            g.button
                .filter(|b| b.contains(p))
                .map(|_| Target::Group(g.group))
        })
    });
    tab.or(body)
}

/// The stop next to `from` in direction `dir`: right and left prefer the
/// nearest column and the closest row, up and down stay in the column.
fn neighbor(stops: &[(Target, Rect)], from: Rect, dir: Dir) -> Option<Target> {
    let column = |r: &Rect| r.left < from.right && from.left < r.right;
    stops
        .iter()
        .filter(|(_, r)| match dir {
            Dir::Right => r.left >= from.right,
            Dir::Left => r.right <= from.left,
            Dir::Down => column(r) && r.top >= from.bottom,
            Dir::Up => column(r) && r.bottom <= from.top,
        })
        .min_by_key(|(_, r)| match dir {
            Dir::Right => (r.left, (r.top - from.top).abs()),
            Dir::Left => (-r.right, (r.top - from.top).abs()),
            Dir::Down => (r.top, 0),
            Dir::Up => (-r.bottom, 0),
        })
        .map(|(t, _)| *t)
}

/// Shift, Ctrl, Alt and the Windows keys: pressed alone, they end nothing.
fn is_modifier_key(key: VirtualKey) -> bool {
    matches!(key.0, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

fn is_tip_key(key: VirtualKey) -> bool {
    matches!(key.0, 0x30..=0x39 | 0x41..=0x5A)
}

const KEY_MENU: VirtualKey = VirtualKey(0x12);

/// One entry of a menu opened from the ribbon.
struct MenuChoice {
    id: String,
    caption: String,
    enabled: bool,
    checked: bool,
}

/// The index of the entry chosen from `entries`, dropped down from `below` (form client
/// coordinates): a drop-down, not a popup at a point, so a list taller than the room below the
/// ribbon stays below it and scrolls, where a popup would be moved up over the ribbon.
fn drop_down(
    app: &mut App,
    form: ComponentId,
    below: Rect,
    owner: ComponentId,
    entries: &[MenuChoice],
) -> Option<usize> {
    let menu = app.create::<PopupMenu>(None).id();
    let items: Vec<ComponentId> = entries
        .iter()
        .map(|e| {
            let item = app.create_menu_item(None, menu, &e.caption);
            app[item].set_enabled(e.enabled);
            app[item].set_checked(e.checked);
            item.id()
        })
        .collect();
    let chosen = app.drop_down(menu, form, below, Some(owner));
    app.destroy(menu);
    chosen.and_then(|c| items.iter().position(|i| *i == c))
}

impl MenuChoice {
    fn entry(id: &str, caption: &str) -> Self {
        MenuChoice {
            id: id.to_string(),
            caption: caption.to_string(),
            enabled: true,
            checked: false,
        }
    }
    fn of_item(i: &RibbonItem) -> Self {
        MenuChoice {
            enabled: i.enabled,
            checked: i.checked,
            ..Self::entry(&i.id, &i.caption)
        }
    }
}

// ---------------------------------------------------------------------------
// The control
// ---------------------------------------------------------------------------

/// `Ribbon`: see the module documentation.
#[derive(Debug)]
pub struct Ribbon {
    pub ctl: ControlBase,
    tabs: Vec<RibbonTab>,
    hidden: BTreeSet<String>,
    /// Index of the selected tab (always a visible one, when there is one).
    selected: Option<usize>,
    collapsed: bool,
    /// While collapsed: the groups of the selected tab are shown over the form.
    overlay: bool,
    scale: f64,
    hot: Option<Target>,
    down: Option<Target>,
    focus: Option<Target>,
    tips: Option<TipLevel>,
    /// Where the keyboard goes back to when the key tips end (set by whoever moved it here).
    return_focus: Option<ComponentId>,
    pub on_command: Event<RibbonCommandArgs>,
    pub on_collapsed_changed: Event<()>,
    /// A right click on the tab strip, a group, a button or the empty part: the host shows its menu.
    pub on_context: Event<RibbonContextArgs>,
}

impl Default for Ribbon {
    fn default() -> Self {
        let mut ribbon = Ribbon {
            ctl: ControlBase::with_size(600, 0),
            tabs: Vec::new(),
            hidden: BTreeSet::new(),
            selected: None,
            collapsed: false,
            overlay: false,
            scale: 1.0,
            hot: None,
            down: None,
            focus: None,
            tips: None,
            return_focus: None,
            on_command: Event::new(),
            on_collapsed_changed: Event::new(),
            on_context: Event::new(),
        };
        ribbon.ctl.tab_stop = true;
        ribbon.sync_height();
        ribbon
    }
}

impl Ribbon {
    pub fn tabs(&self) -> &[RibbonTab] {
        &self.tabs
    }

    /// Replaces the tabs; the selected tab stays when it still exists.
    pub fn set_tabs(&mut self, tabs: Vec<RibbonTab>) {
        let keep = self.selected_tab().map(str::to_string);
        self.tabs = tabs;
        self.focus = None;
        let selected = keep
            .and_then(|id| self.visible_index(&id))
            .or_else(|| self.first_visible());
        self.set_selected(selected);
    }

    /// The ids of the tabs that show now (the contextual ones that are not hidden).
    pub fn visible_tab_ids(&self) -> Vec<&str> {
        (0..self.tabs.len())
            .filter(|&i| self.is_visible(i))
            .map(|i| self.tabs[i].id.as_str())
            .collect()
    }

    /// The entries of the menu a collapsed group `index` of the selected tab opens: each button,
    /// then the entries of its split menu.
    pub fn group_menu_entries(&self, index: usize) -> Vec<RibbonMenuEntry> {
        self.group_choices(index, 0)
            .into_iter()
            .map(|c| RibbonMenuEntry {
                id: c.id,
                caption: c.caption,
            })
            .collect()
    }

    pub fn selected_tab(&self) -> Option<&str> {
        self.selected
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.id.as_str())
    }

    /// Selects tab `id`; an unknown or hidden tab is ignored.
    pub fn select_tab(&mut self, id: &str) {
        if let Some(i) = self.visible_index(id) {
            self.set_selected(Some(i));
        }
    }

    pub fn set_tab_visible(&mut self, id: &str, visible: bool) {
        if visible {
            self.hidden.remove(id);
        } else {
            self.hidden.insert(id.to_string());
        }
        if self.selected.is_none_or(|i| !self.is_visible(i)) {
            self.set_selected(self.first_visible());
        }
        self.focus = self
            .focus
            .filter(|t| matches!(t, Target::Tab(i) if self.is_visible(*i)));
        self.ctl.invalidate();
    }

    /// Enables or disables, checks or unchecks button `id`.
    pub fn set_item_state(&mut self, id: &str, enabled: bool, checked: bool) {
        self.update_item(id, |i| RibbonItem {
            enabled,
            checked,
            ..i.clone()
        });
    }

    pub fn set_item_caption(&mut self, id: &str, caption: &str) {
        self.update_item(id, |i| RibbonItem {
            caption: caption.to_string(),
            ..i.clone()
        });
    }

    /// Shows only the tab strip (the groups of a tab open over the form
    /// when a tab is chosen, see [`Ribbon::overlay_open`]).  The control's
    /// height follows [`Ribbon::preferred_height`].
    /// While the groups show, the control is as tall as the expanded ribbon: a top-aligned
    /// ribbon pushes what is below it down (it does not cover it).
    pub fn set_collapsed(&mut self, collapsed: bool) {
        self.collapsed = collapsed;
        self.overlay = false;
        self.sync_height();
    }

    /// Whether the groups of the selected tab are shown over the form
    /// although the ribbon is collapsed.
    pub fn overlay_open(&self) -> bool {
        self.overlay
    }

    /// Shows the key tips of the tabs (the keyboard focus must be on the
    /// ribbon for the next keys to reach it).
    pub fn show_key_tips(&mut self) {
        self.tips = Some(TipLevel::Tabs);
        self.ctl.invalidate();
    }

    /// Where the keyboard goes back to when a key-tip session or a command ends.
    pub fn set_return_focus(&mut self, to: Option<ComponentId>) {
        self.return_focus = to;
    }

    /// Whether the key tips show the buttons of a tab (the tab's tip was used).
    pub fn key_tips_on_buttons(&self) -> bool {
        self.tips == Some(TipLevel::Items)
    }

    /// Puts the key tips and the groups shown over the form away, and the keyboard back where it was.
    pub fn dismiss(&mut self, app: &mut App) {
        self.close_transient();
        self.give_back_focus(app);
    }

    /// Whether Alt and `ch` open a tab: `ch` is the key tip of a tab that shows.
    pub fn has_tab_key(&self, ch: char) -> bool {
        let ch = ch.to_ascii_lowercase();
        let captions: Vec<&str> = (0..self.tabs.len())
            .filter(|&i| self.is_visible(i))
            .map(|i| self.tabs[i].caption.as_str())
            .collect();
        assign_access_keys(&captions)
            .iter()
            .any(|c| accel_char(c) == Some(ch))
    }

    /// A key for the ribbon as if it had the focus (the application routes the key tips and the
    /// Alt chords here): whether the ribbon took it.
    pub fn press_key(&mut self, app: &mut App, key: VirtualKey, shift: ShiftState) -> bool {
        self.take_key(app, key, shift)
    }

    pub fn hide_key_tips(&mut self) {
        self.tips = None;
        self.ctl.invalidate();
    }

    pub fn key_tips_visible(&self) -> bool {
        self.tips.is_some()
    }

    /// The tips shown now: one key per tab, or per button of the selected
    /// tab once a tab's tip was used.
    pub fn key_tips(&self, app: &App) -> Vec<KeyTip> {
        let l = self.layout_for(app);
        self.tip_targets(&l)
            .into_iter()
            .filter_map(|(t, _, key)| {
                Some(KeyTip {
                    id: self.id_of(t)?,
                    key,
                })
            })
            .collect()
    }

    /// The id of the tab or button with the keyboard focus (the caption of
    /// a collapsed group).
    pub fn focused_id(&self) -> Option<String> {
        self.focus_target().and_then(|t| self.id_of(t))
    }

    pub fn collapsed(&self) -> bool {
        self.collapsed
    }

    /// The UI scale of the layout (1.0: 100 percent); the metrics and the
    /// font size multiply by it.  The IDE's UI size setting does not use it: that setting
    /// enlarges the control's font, and the metrics follow that font (see [`Ribbon::font_factor`]).
    pub fn set_scale(&mut self, scale: f64) {
        self.scale = scale.max(0.5);
        self.sync_height();
    }

    /// The height the control needs: the tab strip, and the groups unless
    /// the ribbon is collapsed.
    pub fn preferred_height(&self) -> i32 {
        scaled(
            TAB_H + if self.groups_shown() { BODY_H } else { 0 },
            self.geometry_scale(self.scale),
        )
    }

    /// How much larger than the 9 point reference the control's own font is: the metrics grow with
    /// it, so text of a larger UI size fits its rows (the font is not scaled a second time).
    fn font_factor(&self) -> f64 {
        let size = self.ctl.font().size;
        if size > REFERENCE_POINTS {
            f64::from(size) / f64::from(REFERENCE_POINTS)
        } else {
            1.0
        }
    }

    fn geometry_scale(&self, scale: f64) -> f64 {
        scale * self.font_factor()
    }

    /// The rectangle of button `id` on the selected tab, if its groups are
    /// shown.
    pub fn item_rect(&self, app: &App, id: &str) -> Option<Rect> {
        self.layout_for(app).item(id).map(|i| i.rect)
    }

    /// Where everything is for a control `width` wide at UI `scale`: pure in
    /// the data, so it can be checked without painting.
    pub fn layout(&self, width: i32, scale: f64, m: &dyn TextMetrics) -> Layout {
        self.layout_with(width, scale, m, &self.ui_font(scale))
    }

    fn layout_for(&self, app: &App) -> Layout {
        self.layout(self.ctl.width(), self.scale, app.metrics())
    }

    fn layout_with(&self, width: i32, scale: f64, m: &dyn TextMetrics, font: &Font) -> Layout {
        let mx = Measure {
            m,
            font,
            scale: self.geometry_scale(scale),
        };
        Layout {
            tabs: self.tab_layouts(&mx),
            groups: if self.groups_shown() {
                self.group_layouts(width, &mx)
            } else {
                Vec::new()
            },
            height: mx.px(TAB_H + if self.groups_shown() { BODY_H } else { 0 }),
        }
    }

    fn tab_layouts(&self, mx: &Measure) -> Vec<TabLayout> {
        let visible = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, _)| self.is_visible(*i));
        visible
            .scan(mx.px(PAD), |x, (index, tab)| {
                let w = mx.text(&tab.caption) + 2 * mx.px(TAB_PAD);
                let rect = Rect::bounds(*x, 0, w, mx.px(TAB_H));
                *x += w;
                Some(TabLayout {
                    index,
                    id: tab.id.clone(),
                    rect,
                })
            })
            .collect()
    }

    fn group_layouts(&self, width: i32, mx: &Measure) -> Vec<GroupLayout> {
        let groups = self.selected_groups();
        let (margin, gap) = (mx.px(PAD), mx.px(GAP));
        let gaps = gap * (groups.len() as i32 - 1).max(0);
        let planned = |levels: &[GroupShrink]| -> i32 {
            groups
                .iter()
                .zip(levels)
                .map(|(g, l)| planned_width(g, *l, mx))
                .sum()
        };
        let levels = shrink_plan(groups.len(), |levels| {
            2 * margin + planned(levels) + gaps <= width
        });
        let spare = (width - 2 * margin - gaps - planned(&levels)).max(0);
        groups
            .iter()
            .zip(levels)
            .enumerate()
            .scan((margin, spare), |(x, spare), (i, (g, level))| {
                let placed = if g.overflow {
                    let least = overflow_min_width(g, mx);
                    let p = place_overflow(i, g, *x, least + *spare, mx);
                    *spare -= (p.rect.width() - least).max(0);
                    p
                } else {
                    place_group(i, g, level, *x, mx)
                };
                *x = placed.rect.right + gap;
                Some(placed)
            })
            .collect()
    }

    fn selected_groups(&self) -> &[RibbonGroup] {
        self.selected
            .and_then(|i| self.tabs.get(i))
            .map_or(&[], |t| t.groups.as_slice())
    }

    /// Whether the groups are drawn: when expanded or in the overlay.
    fn groups_shown(&self) -> bool {
        !self.collapsed || self.overlay
    }

    fn ui_font(&self, scale: f64) -> Font {
        let font = self.ctl.font();
        Font {
            size: if scale == 1.0 {
                font.size
            } else {
                scaled(font.size.max(9), scale)
            },
            ..font.clone()
        }
    }

    fn sync_height(&mut self) {
        self.ctl.set_height(self.preferred_height());
        self.ctl.mark_dirty(Dirty::PAINT | Dirty::LAYOUT);
    }

    fn is_visible(&self, index: usize) -> bool {
        self.tabs
            .get(index)
            .is_some_and(|t| !self.hidden.contains(&t.id))
    }

    fn first_visible(&self) -> Option<usize> {
        (0..self.tabs.len()).find(|&i| self.is_visible(i))
    }

    fn visible_index(&self, id: &str) -> Option<usize> {
        (0..self.tabs.len()).find(|&i| self.tabs[i].id == id && self.is_visible(i))
    }

    fn update_item(&mut self, id: &str, f: impl Fn(&RibbonItem) -> RibbonItem) {
        self.tabs
            .iter_mut()
            .flat_map(|t| &mut t.groups)
            .flat_map(|g| &mut g.items)
            .filter(|i| i.id == id)
            .for_each(|i| *i = f(i));
        self.ctl.invalidate();
    }
}

// ---------------------------------------------------------------------------
// Interaction
// ---------------------------------------------------------------------------

impl Ribbon {
    fn set_selected(&mut self, selected: Option<usize>) {
        if selected != self.selected {
            self.focus = self.focus.filter(|t| matches!(t, Target::Tab(_)));
        }
        self.selected = selected;
        self.ctl.invalidate();
    }

    fn focus_target(&self) -> Option<Target> {
        self.focus.or(self.selected.map(Target::Tab))
    }

    fn item_at(&self, g: usize, i: usize) -> Option<&RibbonItem> {
        self.selected_groups().get(g)?.items.get(i)
    }

    /// The id a tab, button or collapsed group is reported by.
    fn id_of(&self, t: Target) -> Option<String> {
        match t {
            Target::Tab(i) => self.tabs.get(i).map(|t| t.id.clone()),
            Target::Item(g, i) | Target::Arrow(g, i) => self.item_at(g, i).map(|i| i.id.clone()),
            Target::Group(g) => self.selected_groups().get(g).map(|g| g.caption.clone()),
        }
    }

    fn caption_of(&self, t: Target) -> &str {
        match t {
            Target::Tab(i) => self.tabs.get(i).map(|t| t.caption.as_str()),
            Target::Item(g, i) | Target::Arrow(g, i) => {
                self.item_at(g, i).map(|i| i.caption.as_str())
            }
            Target::Group(g) => self.selected_groups().get(g).map(|g| g.caption.as_str()),
        }
        .unwrap_or_default()
    }

    /// The stops with the key each shows at the current tip level: the
    /// `&` keys of the captions, made unique ([`tip_keys`]).
    fn tip_targets(&self, l: &Layout) -> Vec<(Target, Rect, char)> {
        let Some(level) = self.tips else {
            return Vec::new();
        };
        let stops: Vec<_> = stops(l)
            .into_iter()
            .filter(|(t, _)| matches!(t, Target::Tab(_)) == (level == TipLevel::Tabs))
            .collect();
        let captions: Vec<&str> = stops.iter().map(|(t, _)| self.caption_of(*t)).collect();
        let drop_downs: Vec<bool> = stops
            .iter()
            .map(|(t, _)| matches!(t, Target::Group(_)))
            .collect();
        stops
            .into_iter()
            .zip(tip_keys(&captions, &drop_downs))
            .filter_map(|((t, r), k)| Some((t, r, k?)))
            .collect()
    }

    fn close_transient(&mut self) {
        self.tips = None;
        if std::mem::take(&mut self.overlay) {
            self.sync_height();
        }
        self.ctl.invalidate();
    }

    /// Reports command `id`, then puts the key tips and the overlay away.
    fn run(&mut self, app: &mut App, id: String) {
        let mut args = RibbonCommandArgs { id };
        crate::fire!(self.on_command, app, self, &mut args);
        self.close_transient();
        self.give_back_focus(app);
    }

    /// Returns the keyboard to where a key-tip session found it, if it is still here.
    fn give_back_focus(&mut self, app: &mut App) {
        if let Some(back) = self.return_focus.take()
            && app.focused() == Some(self.ctl.base.id())
        {
            app.set_focus(back);
        }
    }

    /// Chooses tab `i`: while collapsed it shows or hides the groups.
    fn choose_tab(&mut self, i: usize) {
        let again = self.selected == Some(i);
        self.set_selected(Some(i));
        self.overlay = self.collapsed && !(again && self.overlay);
        self.sync_height();
    }

    fn activate(&mut self, app: &mut App, t: Target) {
        self.focus = Some(t.stop());
        match t {
            Target::Tab(i) => self.choose_tab(i),
            Target::Item(g, i) => {
                if let Some(item) = self.item_at(g, i).filter(|i| i.enabled) {
                    let id = item.id.clone();
                    self.run(app, id);
                }
            }
            Target::Arrow(g, i) => {
                let entries = match self.item_at(g, i).map(|i| &i.kind) {
                    Some(RibbonItemKind::Split(e)) => e
                        .iter()
                        .map(|e| MenuChoice::entry(&e.id, &e.caption))
                        .collect(),
                    _ => return,
                };
                let anchor = self.layout_for(app).item_at(g, i).map(|i| i.rect);
                self.run_menu(app, anchor, entries);
            }
            Target::Group(g) => {
                let l = self.layout_for(app);
                let Some(gl) = l.groups.get(g) else { return };
                let entries = self.group_choices(g, gl.more_from);
                // Under the ribbon, as Office opens a group's menu: an overflow group's button is a
                // small one in the top rows, and its own bottom would open the menu over the ribbon.
                let anchor = gl
                    .button
                    .map(|b| Rect::new(b.left, b.top, b.right, gl.rect.bottom));
                self.run_menu(app, anchor, entries);
            }
        }
    }

    /// The menu of group `g`'s drop-down: its buttons from `from` on, each followed by its split entries.
    fn group_choices(&self, g: usize, from: usize) -> Vec<MenuChoice> {
        self.selected_groups().get(g).map_or_else(Vec::new, |g| {
            g.items[from.min(g.items.len())..]
                .iter()
                .flat_map(|i| {
                    let subs = match &i.kind {
                        RibbonItemKind::Split(e) => e
                            .iter()
                            .map(|e| MenuChoice::entry(&e.id, &e.caption))
                            .collect(),
                        _ => Vec::new(),
                    };
                    std::iter::once(MenuChoice::of_item(i)).chain(subs)
                })
                .collect()
        })
    }

    /// Drops `entries` down from `anchor` and runs the one chosen.  The menu runs once the
    /// ribbon is back in the application (after the click or key that opened it): run from
    /// inside the handler, the ribbon was out of it for as long as the menu was open, so it
    /// was not painted, and the ribbon area stayed blank under the menu.
    fn run_menu(&mut self, app: &mut App, anchor: Option<Rect>, entries: Vec<MenuChoice>) {
        let (Some(anchor), Some(parent)) = (anchor, self.ctl.parent()) else {
            return;
        };
        let Some(form) = app.nearest_form(parent) else {
            return;
        };
        let b = self.ctl.bounds();
        let tl = app.client_to_form(parent, Point::new(b.left + anchor.left, b.top + anchor.top));
        let below = anchor.offset(tl.x - anchor.left, tl.y - anchor.top);
        let me = self.ctl.base.id();
        app.defer_until_back(me, move |app| {
            let Some(chosen) = drop_down(app, form, below, me, &entries) else {
                return;
            };
            let id = entries[chosen].id.clone();
            app.with_taken_as::<Ribbon, _>(me, |app, r| r.run(app, id));
        });
    }

    /// Collapses or expands the ribbon as Ctrl+F1 does (fires `on_collapsed_changed`).
    pub fn toggle_collapsed(&mut self, app: &mut App) {
        self.set_collapsed(!self.collapsed);
        crate::fire!(self.on_collapsed_changed, app, self, &mut ());
    }

    fn focus_on(&mut self, t: Target) {
        self.focus = Some(t);
        if let Target::Tab(i) = t {
            self.set_selected(Some(i));
        }
        self.ctl.invalidate();
    }

    /// Arrow keys: along the tabs, over the buttons, between the two rows.
    fn move_focus(&mut self, app: &App, dir: Dir) -> bool {
        let stops = stops(&self.layout_for(app));
        let Some(cur) = self.focus_target() else {
            return false;
        };
        let on_tabs = matches!(cur, Target::Tab(_));
        let Some(from) = stops.iter().find(|(t, _)| *t == cur).map(|(_, r)| *r) else {
            return false;
        };
        let (tabs, body): (Vec<_>, Vec<_>) = stops
            .iter()
            .copied()
            .partition(|(t, _)| matches!(t, Target::Tab(_)));
        let next = match (on_tabs, dir) {
            (true, Dir::Down) => body.first().map(|(t, _)| *t),
            (true, Dir::Up) => None,
            (true, _) => neighbor(&tabs, from, dir),
            (false, Dir::Up) => neighbor(&body, from, dir).or(self.selected.map(Target::Tab)),
            (false, _) => neighbor(&body, from, dir),
        };
        next.is_some_and(|t| {
            self.focus_on(t);
            true
        })
    }

    /// Tab and Shift+Tab: to the next stop; `false` at either end, where the
    /// focus leaves the ribbon.
    fn step_focus(&mut self, app: &App, forward: bool) -> bool {
        let stops = stops(&self.layout_for(app));
        let cur = self.focus_target();
        let at = stops.iter().position(|(t, _)| Some(*t) == cur);
        let next = at.and_then(|i| {
            if forward {
                stops.get(i + 1)
            } else {
                i.checked_sub(1).and_then(|j| stops.get(j))
            }
        });
        next.is_some_and(|(t, _)| {
            self.focus_on(*t);
            true
        })
    }

    /// A letter or digit while key tips are shown (or with Alt held): the
    /// tip it names opens its tab or runs its button.
    fn tip_key(&mut self, app: &mut App, key: VirtualKey) -> bool {
        let letter = char::from(key.0 as u8).to_ascii_lowercase();
        let l = self.layout_for(app);
        let Some((target, _, _)) = self
            .tip_targets(&l)
            .into_iter()
            .find(|(_, _, k)| *k == letter)
        else {
            return false;
        };
        match target {
            Target::Tab(i) => {
                self.set_selected(Some(i));
                self.overlay = self.collapsed;
                self.sync_height();
                self.focus = Some(target);
                self.tips = Some(TipLevel::Items);
            }
            t => {
                self.tips = None;
                self.activate(app, t);
            }
        }
        self.ctl.invalidate();
        true
    }

    /// Esc: one tip level back, then the tips and the overlay away (and the keyboard back).
    fn escape(&mut self, app: &mut App) -> bool {
        match self.tips {
            Some(TipLevel::Items) => self.tips = Some(TipLevel::Tabs),
            Some(TipLevel::Tabs) => self.close_transient(),
            None if self.overlay => self.close_transient(),
            None => return false,
        }
        if self.tips.is_none() {
            self.give_back_focus(app);
        }
        self.ctl.invalidate();
        true
    }

    /// [`Self::handle_key`], and a key it took types nothing and is released nowhere: a key tip or Space that
    /// opens a box would otherwise type its letter into the box.
    fn take_key(&mut self, app: &mut App, key: VirtualKey, shift: ShiftState) -> bool {
        let used = self.handle_key(app, key, shift);
        if used && !is_modifier_key(key) {
            app.consume_key(key);
        }
        used
    }

    /// A key with the ribbon's meaning, or `false`: chords with Ctrl or Alt are never the ribbon's
    /// own (Alt+Left, Shift+Alt+F, AltGr+letter belong to the shortcuts and the focused control),
    /// except Alt and a tab's letter, and Ctrl+F1.
    fn handle_key(&mut self, app: &mut App, key: VirtualKey, shift: ShiftState) -> bool {
        let (ctrl, alt, shifted) = (
            shift.contains(ShiftKey::Ctrl),
            shift.contains(ShiftKey::Alt),
            shift.contains(ShiftKey::Shift),
        );
        let plain = !ctrl && !alt;
        let tip_chord = !ctrl && !shifted && (self.tips.is_some() || alt);
        match key {
            // A shortcut the program or the user bound to Ctrl+F1 wins over the ribbon's own.
            VirtualKey::F1 if ctrl && !alt && app.shortcut_owner(key, shift).is_none() => {
                self.toggle_collapsed(app);
                true
            }
            KEY_MENU if !ctrl && !shifted => {
                self.show_key_tips();
                true
            }
            _ if is_tip_key(key) && tip_chord => {
                let alt_start = self.tips.is_none();
                if alt_start {
                    self.show_key_tips();
                }
                let used = self.tip_key(app, key);
                if !used {
                    self.hide_key_tips();
                }
                used
            }
            VirtualKey::ESCAPE if plain => self.escape(app),
            VirtualKey::LEFT
            | VirtualKey::RIGHT
            | VirtualKey::UP
            | VirtualKey::DOWN
            | VirtualKey::TAB
                if plain =>
            {
                self.tips = None;
                match key {
                    VirtualKey::LEFT => self.move_focus(app, Dir::Left),
                    VirtualKey::RIGHT => self.move_focus(app, Dir::Right),
                    VirtualKey::UP => self.move_focus(app, Dir::Up),
                    VirtualKey::DOWN => self.move_focus(app, Dir::Down),
                    _ => self.step_focus(app, !shifted),
                }
            }
            VirtualKey::RETURN | VirtualKey::SPACE if plain && !shifted => {
                match self.focus_target() {
                    Some(t) => {
                        self.activate(app, t);
                        true
                    }
                    None => false,
                }
            }
            _ => {
                if self.tips.is_some() && !is_modifier_key(key) {
                    self.hide_key_tips();
                }
                false
            }
        }
    }

    fn hit_at(&self, app: &App, x: i32, y: i32) -> Option<Target> {
        hit(&self.layout_for(app), Point::new(x, y))
    }
}

// ---------------------------------------------------------------------------
// Painting
// ---------------------------------------------------------------------------

/// The state an item is drawn in.
#[derive(Clone, Copy, Default)]
struct Look {
    enabled: bool,
    hot: bool,
    down: bool,
    focused: bool,
}

impl Ribbon {
    fn look_of(&self, t: Target, info: &PaintInfo) -> Look {
        let is = |x: Option<Target>| x.map(Target::stop) == Some(t.stop());
        Look {
            enabled: info.enabled,
            hot: is(self.hot),
            down: is(self.down),
            focused: crate::visuals::focus_visible(info) && self.focus_target() == Some(t.stop()),
        }
    }

    fn paint_tab(
        &self,
        c: &mut dyn Canvas,
        t: &TabLayout,
        font: &Font,
        body_bg: Color,
        look: Look,
    ) {
        let tab = &self.tabs[t.index];
        let selected = self.selected == Some(t.index);
        let edge = crate::visuals::border_color(Color::System(SystemColor::BtnShadow));
        if selected {
            c.fill_rect(t.rect, body_bg);
            c.frame_rect(t.rect, edge);
            c.fill_rect(
                Rect::new(
                    t.rect.left + 1,
                    t.rect.bottom - 1,
                    t.rect.right - 1,
                    t.rect.bottom,
                ),
                body_bg,
            );
        } else if look.hot {
            c.fill_rect(
                t.rect,
                crate::visuals::mix(body_bg, Color::WINDOW_TEXT, 0.08),
            );
        }
        if tab.contextual {
            c.fill_rect(
                Rect::new(t.rect.left, t.rect.top, t.rect.right, t.rect.top + 3),
                Color::HIGHLIGHT,
            );
        }
        c.text_rect(
            t.rect,
            &strip_accel(&tab.caption),
            font,
            crate::visuals::text_color(look.enabled),
            Alignment::Center,
            TextLayout::Center,
        );
        if look.focused {
            crate::visuals::draw_focus_ring(c, t.rect.inflate(-1, -1), 0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_button(
        &self,
        c: &mut dyn Canvas,
        r: Rect,
        item: &RibbonItem,
        size: RibbonItemSize,
        arrow: Option<Rect>,
        look: Look,
        font: &Font,
        body_bg: Color,
    ) {
        let enabled = look.enabled && item.enabled;
        let colors = crate::visuals::item_colors(
            crate::visuals::ItemState {
                selected: item.checked,
                down: look.down,
                hot: if look.hot { 1.0 } else { 0.0 },
                enabled,
            },
            body_bg,
        );
        // The face is a little smaller than the button, so stacked buttons stay apart.
        let inset = scaled(FACE_INSET, self.geometry_scale(self.scale));
        let face = r.inflate(-inset, -inset);
        c.fill_rect(face, colors.fill);
        if let Some(f) = colors.frame {
            c.frame_rect(face, f);
        }
        let scale = self.geometry_scale(self.scale);
        let pad = scaled(PAD, scale);
        let arrow_w = arrow
            .filter(|_| size != RibbonItemSize::Large)
            .map_or(0, |a| a.width());
        let icon_side = scaled(
            if size == RibbonItemSize::Large {
                ICON_L
            } else {
                ICON_S
            },
            scale,
        );
        let caption = |c: &mut dyn Canvas, area: Rect, align: Alignment| {
            let shown = crate::stdctrls::label::ellipsize(
                c,
                &strip_accel(&item.caption),
                area.width(),
                font,
                crate::stdctrls::label::EllipsisPosition::EndEllipsis,
            );
            c.text_rect(area, &shown, font, colors.text, align, TextLayout::Center);
        };
        match size {
            RibbonItemSize::Large => {
                let icon = Rect::bounds(
                    r.left + (r.width() - icon_side) / 2,
                    r.top + pad,
                    icon_side,
                    icon_side,
                );
                crate::iconhook::draw_icon(c, &item.icon, icon, colors.text);
                caption(
                    c,
                    Rect::new(
                        r.left,
                        icon.bottom,
                        r.right,
                        arrow.map_or(r.bottom, |a| a.top),
                    ),
                    Alignment::Center,
                );
            }
            RibbonItemSize::Small if item.icon.is_empty() => {
                caption(
                    c,
                    Rect::new(r.left + pad, r.top, r.right - arrow_w - pad, r.bottom),
                    Alignment::LeftJustify,
                );
            }
            RibbonItemSize::Small => {
                let icon = Rect::bounds(
                    r.left + pad,
                    r.top + (r.height() - icon_side) / 2,
                    icon_side,
                    icon_side,
                );
                crate::iconhook::draw_icon(c, &item.icon, icon, colors.text);
                caption(
                    c,
                    Rect::new(icon.right + pad, r.top, r.right - arrow_w - pad, r.bottom),
                    Alignment::LeftJustify,
                );
            }
            RibbonItemSize::SmallIconOnly => {
                let x = r.left + (r.width() - arrow_w - icon_side) / 2;
                let icon = Rect::bounds(
                    x,
                    r.top + (r.height() - icon_side) / 2,
                    icon_side,
                    icon_side,
                );
                crate::iconhook::draw_icon(c, &item.icon, icon, colors.text);
            }
        }
        if let Some(a) = arrow {
            crate::containers::draw_chevron(c, a, true, colors.text);
        }
        if look.focused {
            crate::visuals::draw_focus_ring(c, face.inflate(-1, -1), 0);
        }
    }

    fn paint_group_button(
        &self,
        c: &mut dyn Canvas,
        g: &GroupLayout,
        font: &Font,
        body_bg: Color,
        look: Look,
    ) {
        let (Some(r), Some(group)) = (g.button, self.selected_groups().get(g.group)) else {
            return;
        };
        let first = group
            .items
            .first()
            .map(|i| i.icon.clone())
            .unwrap_or_default();
        let proxy = RibbonItem::new(&group.caption, &group.caption).icon(first);
        let arrow = Rect::new(
            r.left,
            r.bottom - scaled(ARROW_ROW_H, self.geometry_scale(self.scale)),
            r.right,
            r.bottom,
        );
        self.paint_button(
            c,
            r,
            &proxy,
            RibbonItemSize::Large,
            Some(arrow),
            look,
            font,
            body_bg,
        );
    }

    /// The key tips: a small badge at the lower middle of each stop.
    fn paint_tips(&self, c: &mut dyn Canvas, l: &Layout, font: &Font) {
        let side = scaled(ICON_S, self.geometry_scale(self.scale));
        for (_, r, key) in self.tip_targets(l) {
            let badge = Rect::bounds(r.left + (r.width() - side) / 2, r.bottom - side, side, side);
            c.fill_rect(badge, Color::HIGHLIGHT);
            c.text_rect(
                badge,
                &key.to_ascii_uppercase().to_string(),
                font,
                Color::HIGHLIGHT_TEXT,
                Alignment::Center,
                TextLayout::Center,
            );
        }
    }
}

crate::impl_component!(Ribbon, class = "Ribbon", control = ctl);
impl Component for Ribbon {}

impl Control for Ribbon {
    fn accepts_children(&self) -> bool {
        false
    }

    fn wants_key(&self, key: VirtualKey, shift: ShiftState) -> bool {
        let plain = !shift.contains(ShiftKey::Ctrl) && !shift.contains(ShiftKey::Alt);
        plain
            && (matches!(
                key,
                VirtualKey::LEFT
                    | VirtualKey::RIGHT
                    | VirtualKey::UP
                    | VirtualKey::DOWN
                    | VirtualKey::RETURN
                    | VirtualKey::SPACE
            ) || (key == VirtualKey::ESCAPE && (self.tips.is_some() || self.overlay)))
    }

    /// A click on the ribbon runs a command; it does not move the keyboard (as in Office).
    fn takes_click_focus(&self) -> bool {
        false
    }

    fn font_changed(&mut self, _app: &mut App) {
        self.sync_height();
    }

    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            self.down = self.hit_at(app, args.x, args.y);
            self.ctl.invalidate();
        }
    }

    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if let Some(t) = self.down.take() {
            self.ctl.invalidate();
            if self.hit_at(app, args.x, args.y) == Some(t) {
                self.activate(app, t);
            }
        }
    }

    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let hot = self.hit_at(app, args.x, args.y);
        if hot != self.hot {
            self.hot = hot;
            self.ctl.invalidate();
        }
    }

    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.hot.take().is_some() {
            self.ctl.invalidate();
        }
    }

    /// A right click is the host's to answer (one ribbon-wide menu, on a button too).
    fn context_popup(&mut self, app: &mut App, args: &mut ContextPopupArgs) {
        let mut at = RibbonContextArgs {
            pos: app.client_to_form(self.ctl.base.id(), args.mouse_pos),
        };
        crate::fire!(self.on_context, app, self, &mut at);
        args.handled = self.on_context.is_assigned();
    }

    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        if let Some(key) = args.key
            && self.take_key(app, key, args.shift)
        {
            args.key = None;
        }
    }

    fn do_enter(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_enter, app, self, &mut ());
        self.focus = self.focus_target();
        self.ctl.invalidate();
    }

    /// Losing the focus puts the overlay and the key tips away.
    fn do_exit(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
        self.return_focus = None;
        self.close_transient();
    }

    fn paint_with_app(&self, _app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let font = self.ui_font(self.scale);
        let l = self.layout_with(self.ctl.width(), self.scale, &*c, &font);
        let body_bg = crate::visuals::mix(info.color, Color::WINDOW_TEXT, 0.05);
        let (w, strip_h) = (
            self.ctl.width(),
            scaled(TAB_H, self.geometry_scale(self.scale)),
        );
        let edge = crate::visuals::border_color(Color::System(SystemColor::BtnShadow));
        c.fill_rect(Rect::new(0, 0, w, l.height), info.color);
        if self.groups_shown() {
            c.fill_rect(Rect::new(0, strip_h, w, l.height), body_bg);
            c.line(
                Point::new(0, l.height - 1),
                Point::new(w, l.height - 1),
                edge,
                PenStyle::Solid,
            );
        }
        c.line(
            Point::new(0, strip_h - 1),
            Point::new(w, strip_h - 1),
            edge,
            PenStyle::Solid,
        );
        for t in &l.tabs {
            self.paint_tab(
                c,
                t,
                &font,
                body_bg,
                self.look_of(Target::Tab(t.index), info),
            );
        }
        let groups = self.selected_groups();
        for g in &l.groups {
            if g.shrink == GroupShrink::DropDown {
                self.paint_group_button(
                    c,
                    g,
                    &font,
                    body_bg,
                    self.look_of(Target::Group(g.group), info),
                );
                continue;
            }
            c.text_rect(
                g.caption,
                &strip_accel(&groups[g.group].caption),
                &font,
                Color::GRAY_TEXT,
                Alignment::Center,
                TextLayout::Center,
            );
            for il in &g.items {
                let look = self.look_of(Target::Item(il.group, il.item), info);
                self.paint_button(
                    c,
                    il.rect,
                    &groups[il.group].items[il.item],
                    il.size,
                    il.arrow,
                    look,
                    &font,
                    body_bg,
                );
            }
            if let Some(b) = g.button {
                // The rest of an overflow group: a narrow button that is all chevron.
                let more = RibbonItem::new(&groups[g.group].caption, "");
                self.paint_button(
                    c,
                    b,
                    &more,
                    RibbonItemSize::SmallIconOnly,
                    Some(b),
                    self.look_of(Target::Group(g.group), info),
                    &font,
                    body_bg,
                );
                c.frame_rect(b.inflate(-1, -1), crate::visuals::mix(body_bg, edge, 0.6));
            }
        }
        for pair in l.groups.windows(2) {
            let x = (pair[0].rect.right + pair[1].rect.left) / 2;
            c.line(
                Point::new(x, strip_h + 4),
                Point::new(x, l.height - 4),
                edge,
                PenStyle::Solid,
            );
        }
        self.paint_tips(c, &l, &font);
    }
}

// ---------------------------------------------------------------------------
// Accessibility
// ---------------------------------------------------------------------------

/// Item keys of the accessibility tree: a tab is its index, a group `GROUP | group`, a button
/// `BUTTON | group << 16 | item` (16 bits for the item, 14 for the group).
#[cfg(feature = "accessibility")]
mod access_keys {
    pub const GROUP: u32 = 0x4000_0000;
    pub const BUTTON: u32 = 0x8000_0000;
}

#[cfg(feature = "accessibility")]
impl Ribbon {
    fn access_items(&self, app: &App) -> Vec<crate::access::tree::AccessibleItem> {
        use crate::access::AccessibleRole as R;
        use crate::access::tree::{AccessActions, AccessibleItem};
        let l = self.layout_for(app);
        let focused = self.focus_target();
        let tabs = l.tabs.iter().map(|t| {
            let mut it = AccessibleItem::new(
                t.index as u32,
                R::PageTab,
                strip_accel(&self.tabs[t.index].caption),
            )
            .with_bounds(t.rect)
            .with_actions(AccessActions::CLICK)
            .selected(self.selected == Some(t.index));
            it.states.focused = focused == Some(Target::Tab(t.index));
            it
        });
        let groups = l.groups.iter().map(|g| {
            let group = &self.selected_groups()[g.group];
            let mut it = AccessibleItem::new(
                access_keys::GROUP | g.group as u32,
                R::Grouping,
                strip_accel(&group.caption),
            )
            .with_bounds(g.rect);
            it.children = group
                .items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    let rect = l
                        .item_at(g.group, i)
                        .map(|x| x.rect)
                        .or(g.button)
                        .unwrap_or(g.rect);
                    self.access_button(
                        g.group,
                        i,
                        item,
                        rect,
                        focused == Some(Target::Item(g.group, i)),
                    )
                })
                .collect();
            it
        });
        tabs.chain(groups).collect()
    }

    fn access_button(
        &self,
        g: usize,
        i: usize,
        item: &RibbonItem,
        rect: Rect,
        focused: bool,
    ) -> crate::access::tree::AccessibleItem {
        use crate::access::AccessibleRole as R;
        use crate::access::tree::{AccessActions, AccessibleItem};
        let role = match item.kind {
            RibbonItemKind::Button => R::PushButton,
            RibbonItemKind::Toggle => R::CheckButton,
            RibbonItemKind::Split(_) => R::SplitButton,
        };
        let key = access_keys::BUTTON | ((g as u32) & 0x3FFF) << 16 | (i as u32 & 0xFFFF);
        let mut it = AccessibleItem::new(key, role, strip_accel(&item.caption))
            .with_bounds(rect)
            .with_actions(AccessActions::CLICK);
        it.description = item.hint.clone();
        it.states.unavailable = !item.enabled;
        it.states.focused = focused;
        it.states.checked = matches!(item.kind, RibbonItemKind::Toggle).then_some(item.checked);
        it
    }

    /// The stop an item key of the accessibility tree names.
    fn access_target(&self, key: u32) -> Option<Target> {
        let target = match key {
            k if k & access_keys::BUTTON != 0 => {
                Target::Item(((k >> 16) & 0x3FFF) as usize, (k & 0xFFFF) as usize)
            }
            k if k & access_keys::GROUP != 0 => Target::Group((k & 0xFFFF) as usize),
            k => Target::Tab(k as usize),
        };
        let known = match target {
            Target::Tab(i) => self.is_visible(i),
            Target::Item(g, i) => self.item_at(g, i).is_some(),
            _ => self.id_of(target).is_some(),
        };
        known.then_some(target)
    }
}

#[cfg(feature = "accessibility")]
fn register_accessibility() {
    use crate::access::AccessibleRole as R;
    use crate::access::tree::{
        AccessAction, set_class_accessible_action, set_class_accessible_items,
    };
    crate::access::set_class_accessible_info::<Ribbon>(|_, _, info| {
        info.role = R::ToolBar;
        if info.name.is_empty() {
            info.name = "Ribbon".to_string();
        }
    });
    set_class_accessible_items::<Ribbon>(|r, app, out| out.extend(r.access_items(app)));
    set_class_accessible_action::<Ribbon>(|r, app, item, a| {
        let target = r.access_target(item?).filter(|_| *a == AccessAction::Click);
        target.map(|t| r.activate(app, t)).is_some().then_some(true)
    });
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<Ribbon>();
    crate::event::register_args_type::<RibbonCommandArgs>("ccl::ribbon::RibbonCommandArgs");
    #[cfg(feature = "accessibility")]
    register_accessibility();
}

crate::published! {
    impl Ribbon {
        @base ctl;
        Collapsed: Bool (collapsed, set_collapsed);
        OnCommand: Event (on_command);
        OnCollapsedChanged: Event (on_collapsed_changed);
    }
}
