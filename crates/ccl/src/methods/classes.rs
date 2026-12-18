//! The method tables of the library's classes: a curated surface per class
//! (what a program calls on a list, a tree, a grid, a form), not every
//! function.  Each `impl` table is reached only from its class's vtable;
//! [`COMPONENT`], [`CONTROL`] and [`FORM`] are the shared bases.

#![allow(clippy::unnecessary_cast)]

use super::{MethodError, fail};
use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::Control;
use crate::forms::FormControl;
use crate::types::{EnumValue, ModalResult, Point};

/// Index `i` of a list of `len` items.
pub(super) fn ix(i: i64, len: usize) -> Result<usize, MethodError> {
    match usize::try_from(i) {
        Ok(u) if u < len => Ok(u),
        _ => Err(fail(format!("index {i} out of range (count {len})"))),
    }
}

/// An index up to `len` (where an insert may go).
pub(super) fn ix_end(i: i64, len: usize) -> Result<usize, MethodError> {
    match usize::try_from(i) {
        Ok(u) if u <= len => Ok(u),
        _ => Err(fail(format!("index {i} out of range (count {len})"))),
    }
}

/// `-1` for none.
pub(super) fn opt_ix(i: i64) -> Option<usize> {
    usize::try_from(i).ok()
}

fn io(r: std::io::Result<()>) -> Result<bool, MethodError> {
    r.map(|_| true).map_err(|e| fail(e.to_string()))
}

// ---------------------------------------------------------------------------
// Shared bases
// ---------------------------------------------------------------------------

crate::reflect_methods! {
    static pub COMPONENT = "Component" as dyn Component = |c| c;
    {
        fn ClassName(s, app) -> Str { s.class_name() }
        fn Owner(s, app) -> Ref { s.base().owner() }
        fn ComponentCount(s, app) -> Int { s.base().owned().len() }
        fn Components(s, app, index: Int) -> Ref {
            let owned = s.base().owned();
            owned[ix(index, owned.len())?]
        }
    }
    app {
        /// The component `name` owned by this one (a form's component).
        fn FindComponent(app, id, name: Str) -> Ref { app.find_component(id, &name) }
        /// `Free`: destroys the component and what it owns.
        fn Free(app, id) { app.destroy(id) }
    }
}

crate::reflect_methods! {
    static pub CONTROL = "Control" as dyn Control = |c| c.as_control_mut().ok_or(MethodError::NoComponent)?, base = COMPONENT;
    {
        fn Show(s, app) { s.ctl_mut().show() }
        fn Hide(s, app) { s.ctl_mut().hide() }
        fn SetBounds(s, app, left: Int, top: Int, width: Int, height: Int) {
            s.ctl_mut().set_bounds(left as i32, top as i32, width as i32, height as i32)
        }
        fn BoundsRect(s, app) -> Rect { s.ctl().bounds() }
        fn ClientRect(s, app) -> Rect { s.client_rect() }
        fn Parent(s, app) -> Ref { s.ctl().parent() }
        fn ControlCount(s, app) -> Int { s.ctl().children().len() }
        fn Controls(s, app, index: Int) -> Ref {
            let ch = s.ctl().children();
            ch[ix(index, ch.len())?]
        }
    }
    app {
        fn SetFocus(app, id) -> Bool { app.set_focus(id) }
        fn Focused(app, id) -> Bool { app.focused() == Some(id) }
        fn CanFocus(app, id) -> Bool { app.can_focus(id) }
        fn Invalidate(app, id) { app.invalidate(id) }
        fn Repaint(app, id) { app.invalidate(id) }
        fn BringToFront(app, id) { app.bring_to_front(id) }
        fn SendToBack(app, id) { app.send_to_back(id) }
        /// Clicks it as the user would (`OnClick`, its action).
        fn Click(app, id) { app.click(id) }
        /// A point of the control in form coordinates.
        fn ClientToForm(app, id, p: Point) -> Point { app.client_to_form(id, p) }
        fn FormOf(app, id) -> Ref { app.parent_form(id) }
    }
}

crate::reflect_methods! {
    static pub FORM = "Form" as dyn FormControl = |c| c.as_form_mut().ok_or(MethodError::NoComponent)?, base = CONTROL;
    {
        fn ModalResult(s, app) -> Int { s.form().modal_result().ord() }
        /// Ends `ShowModal` with result `result` (`mrOk` is 1).
        fn SetModalResult(s, app, result: Int) {
            s.form_mut().set_modal_result(ModalResult::from_ord(result.max(0) as usize).unwrap_or(ModalResult::None))
        }
        fn ActiveControl(s, app) -> Ref { s.form().active_control() }
    }
    app {
        fn Show(app, id) { app.show_form(id) }
        fn Hide(app, id) { app.hide_form(id) }
        /// Shows it modally; its modal result (`mrOk` is 1).
        fn ShowModal(app, id) -> Int { app.show_modal(id).ord() }
        /// `Close` (asks `OnCloseQuery`); whether it closed.
        fn Close(app, id) -> Bool { app.close_form(id) }
        /// `Release`: destroys it once its events are done.
        fn Release(app, id) { app.release(id) }
        fn BringToFront(app, id) { app.bring_to_front(id) }
        fn SetFocus(app, id) -> Bool { app.set_focus(id) }
    }
}

// ---------------------------------------------------------------------------
// Lists
// ---------------------------------------------------------------------------

use crate::stdctrls::{ComboBox, Edit, ListBox, Memo};

crate::reflect_methods! {
    impl ListBox : CONTROL {
        /// `Items.Add`: the new item's index (its place in a sorted list).
        fn Add(s, app, text: Str) -> Int { s.items_mut().add(text) }
        fn AddObject(s, app, text: Str, object: Int) -> Int { s.items_mut().add_object(text, object as u64) }
        fn Insert(s, app, index: Int, text: Str) {
            let n = s.count();
            s.items_mut().insert(ix_end(index, n)?, text)
        }
        fn Delete(s, app, index: Int) {
            let n = s.count();
            s.items_mut().delete(ix(index, n)?);
        }
        fn Clear(s, app) { s.items_mut().clear() }
        fn Count(s, app) -> Int { s.count() }
        fn Item(s, app, index: Int) -> Str { s.items().get(ix(index, s.count())?).unwrap_or_default().to_string() }
        fn SetItem(s, app, index: Int, text: Str) {
            let i = ix(index, s.count())?;
            s.items_mut().set(i, text)
        }
        fn Object(s, app, index: Int) -> Int { s.items().object(ix(index, s.count())?) }
        fn IndexOf(s, app, text: Str) -> Int { s.items().index_of(&text) }
        fn Items(s, app) -> List { s.items().to_vec() }
        fn SetItems(s, app, items: List) { s.items_mut().set_from_vec(items) }
        fn Exchange(s, app, a: Int, b: Int) {
            let n = s.count();
            let (a, b) = (ix(a, n)?, ix(b, n)?);
            s.items_mut().exchange(a, b)
        }
        fn Sort(s, app) { s.items_mut().sort() }
        fn Selected(s, app, index: Int) -> Bool { s.selected(ix(index, s.count())?) }
        fn SetSelected(s, app, index: Int, selected: Bool) {
            let i = ix(index, s.count())?;
            s.set_selected(i, selected)
        }
        fn SelCount(s, app) -> Int { s.sel_count() }
        fn SelectAll(s, app) { s.select_all() }
        fn ClearSelection(s, app) { s.clear_selection() }
        fn DeleteSelected(s, app) { s.delete_selected() }
        /// The selected item's text ("" when none).
        fn SelectedText(s, app) -> Str { s.selected_text().unwrap_or_default().to_string() }
        fn ItemAtPos(s, app, x: Int, y: Int) -> Int { s.item_at_pos(app, Point::new(x as i32, y as i32), true) }
        fn ItemRect(s, app, index: Int) -> Rect { s.item_rect(app, index as i32) }
    }
}

crate::reflect_methods! {
    impl ComboBox : CONTROL {
        fn Add(s, app, text: Str) -> Int { s.items_mut().add(text) }
        fn AddObject(s, app, text: Str, object: Int) -> Int { s.items_mut().add_object(text, object as u64) }
        fn Insert(s, app, index: Int, text: Str) {
            let n = s.items().count();
            s.items_mut().insert(ix_end(index, n)?, text)
        }
        fn Delete(s, app, index: Int) {
            let n = s.items().count();
            s.items_mut().delete(ix(index, n)?);
        }
        fn Clear(s, app) { s.items_mut().clear() }
        fn Count(s, app) -> Int { s.items().count() }
        fn Item(s, app, index: Int) -> Str { s.items().get(ix(index, s.items().count())?).unwrap_or_default().to_string() }
        fn SetItem(s, app, index: Int, text: Str) {
            let i = ix(index, s.items().count())?;
            s.items_mut().set(i, text)
        }
        fn Object(s, app, index: Int) -> Int { s.items().object(ix(index, s.items().count())?) }
        fn IndexOf(s, app, text: Str) -> Int { s.items().index_of(&text) }
        fn Items(s, app) -> List { s.items().to_vec() }
        fn SetItems(s, app, items: List) { s.items_mut().set_from_vec(items) }
        fn Sort(s, app) { s.items_mut().sort() }
        fn SelectedText(s, app) -> Str { s.selected_text().unwrap_or_default().to_string() }
        fn SelectAll(s, app) { s.select_all() }
        fn SelText(s, app) -> Str { s.sel_text() }
        fn SetSelText(s, app, text: Str) { s.set_sel_text(&text) }
        fn DroppedDown(s, app) -> Bool { s.dropped_down() }
        fn SetDroppedDown(s, app, dropped: Bool) { s.set_dropped_down(dropped) }
    }
}

crate::reflect_methods! {
    impl crate::checklst::CheckListBox : CONTROL {
        fn Add(s, app, text: Str) -> Int { s.add(text) }
        fn Delete(s, app, index: Int) {
            let i = ix(index, s.items().count())?;
            s.delete(i)
        }
        fn Clear(s, app) { s.clear() }
        fn Count(s, app) -> Int { s.items().count() }
        fn Item(s, app, index: Int) -> Str { s.items().get(ix(index, s.items().count())?).unwrap_or_default().to_string() }
        fn Items(s, app) -> List { s.items().to_vec() }
        fn SetItems(s, app, items: List) { s.set_items(items) }
        fn Checked(s, app, index: Int) -> Bool { s.checked(ix(index, s.items().count())?) }
        fn SetChecked(s, app, index: Int, checked: Bool) {
            let i = ix(index, s.items().count())?;
            s.set_checked(i, checked)
        }
        /// 0 unchecked, 1 checked, 2 grayed.
        fn State(s, app, index: Int) -> Int { s.state(ix(index, s.items().count())?).ord() }
        fn SetState(s, app, index: Int, state: Int) {
            let i = ix(index, s.items().count())?;
            let st = crate::stdctrls::CheckBoxState::from_ord(state.max(0) as usize).ok_or_else(|| fail("state is 0, 1 or 2"))?;
            s.set_state(i, st)
        }
        fn CheckAll(s, app, checked: Bool) {
            let st = if checked { crate::stdctrls::CheckBoxState::Checked } else { crate::stdctrls::CheckBoxState::Unchecked };
            s.check_all(st, true, true)
        }
        /// The checked items' indexes, as text lines.
        fn CheckedIndexes(s, app) -> List { s.checked_indexes().iter().map(|i| i.to_string()).collect::<Vec<String>>() }
        fn ItemEnabled(s, app, index: Int) -> Bool { s.item_enabled(ix(index, s.items().count())?) }
        fn SetItemEnabled(s, app, index: Int, enabled: Bool) {
            let i = ix(index, s.items().count())?;
            s.set_item_enabled(i, enabled)
        }
        fn Header(s, app, index: Int) -> Bool { s.header(ix(index, s.items().count())?) }
        fn SetHeader(s, app, index: Int, header: Bool) {
            let i = ix(index, s.items().count())?;
            s.set_header(i, header)
        }
        /// Toggles item `index` as a click would (fires `OnClickCheck`).
        fn Toggle(s, app, index: Int) {
            let i = ix(index, s.items().count())?;
            s.toggle(app, i)
        }
        fn Sort(s, app) { s.sort() }
    }
}

// ---------------------------------------------------------------------------
// Edits
// ---------------------------------------------------------------------------

crate::reflect_methods! {
    impl Edit : CONTROL {
        fn Clear(s, app) { s.clear() }
        fn SelectAll(s, app) { s.select_all() }
        fn Select(s, app, start: Int, length: Int) { s.select(start.max(0) as usize, length.max(0) as usize) }
        fn SelText(s, app) -> Str { s.sel_text() }
        fn SetSelText(s, app, text: Str) { s.set_sel_text(app, &text) }
        fn ClearSelection(s, app) { s.clear_selection(app) }
        fn CopyToClipboard(s, app) { s.copy_to_clipboard(app) }
        fn CutToClipboard(s, app) { s.cut_to_clipboard(app) }
        fn PasteFromClipboard(s, app) { s.paste_from_clipboard(app) }
        fn Undo(s, app) { s.undo(app) }
        fn CanUndo(s, app) -> Bool { s.can_undo() }
        fn ClearUndo(s, app) { s.clear_undo() }
        fn CaretPos(s, app) -> Point { s.caret_pos() }
        fn SetCaretPos(s, app, p: Point) { s.set_caret_pos(p) }
    }
}

crate::reflect_methods! {
    impl Memo : CONTROL {
        fn Lines(s, app) -> List { s.lines().to_vec() }
        fn SetLines(s, app, lines: List) { s.lines_mut().set_from_vec(lines) }
        /// `Lines.Add` (`Append`).
        fn Append(s, app, line: Str) { s.append(line) }
        fn LineCount(s, app) -> Int { s.lines().count() }
        fn Line(s, app, index: Int) -> Str { s.lines().get(ix(index, s.lines().count())?).unwrap_or_default().to_string() }
        fn SetLine(s, app, index: Int, text: Str) {
            let i = ix(index, s.lines().count())?;
            s.lines_mut().set(i, text)
        }
        fn InsertLine(s, app, index: Int, text: Str) {
            let i = ix_end(index, s.lines().count())?;
            s.lines_mut().insert(i, text)
        }
        fn DeleteLine(s, app, index: Int) {
            let i = ix(index, s.lines().count())?;
            s.lines_mut().delete(i);
        }
        fn Clear(s, app) { s.clear() }
        fn SelectAll(s, app) { s.select_all() }
        fn Select(s, app, start: Int, length: Int) { s.select(start.max(0) as usize, length.max(0) as usize) }
        fn SelText(s, app) -> Str { s.sel_text() }
        fn SetSelText(s, app, text: Str) { s.set_sel_text(app, &text) }
        fn ClearSelection(s, app) { s.clear_selection(app) }
        fn CopyToClipboard(s, app) { s.copy_to_clipboard(app) }
        fn CutToClipboard(s, app) { s.cut_to_clipboard(app) }
        fn PasteFromClipboard(s, app) { s.paste_from_clipboard(app) }
        fn Undo(s, app) { s.undo(app) }
        fn CanUndo(s, app) -> Bool { s.can_undo() }
        fn CaretPos(s, app) -> Point { s.caret_pos() }
        fn SetCaretPos(s, app, p: Point) { s.set_caret_pos(p) }
        fn LoadFromFile(s, app, path: Str) -> Bool { io(s.lines_mut().load_from_file(std::path::Path::new(&path)))? }
        fn SaveToFile(s, app, path: Str) -> Bool { io(s.lines().save_to_file(std::path::Path::new(&path)))? }
    }
}

// ---------------------------------------------------------------------------
// Trees and list views
// ---------------------------------------------------------------------------

use crate::comctrls::{ListItem, ListView, NodeId, PageControl, TabControl, TreeView};
use crate::stdctrls::CheckBoxState;

fn node(s: &TreeView, n: i64) -> Result<NodeId, MethodError> {
    match usize::try_from(n) {
        Ok(id) if s.items().is_alive(id) => Ok(id),
        _ => Err(fail(format!("no node {n}"))),
    }
}

/// A parent node: `-1` for the top level.
fn parent_node(s: &TreeView, n: i64) -> Result<Option<NodeId>, MethodError> {
    if n < 0 {
        Ok(None)
    } else {
        node(s, n).map(Some)
    }
}

crate::reflect_methods! {
    impl TreeView : CONTROL {
        /// `Items.AddChild(parent, text)` (`parent` -1: a top-level node);
        /// the new node's id.
        fn AddNode(s, app, parent: Int, text: Str) -> Int {
            let p = parent_node(s, parent)?;
            s.add_node(app, p, text)
        }
        /// `Items.AddChildFirst`.
        fn AddNodeFirst(s, app, parent: Int, text: Str) -> Int {
            let p = parent_node(s, parent)?;
            s.items_mut().add_first(p, text)
        }
        /// `Items.Insert(before, text)`: a sibling before `before`.
        fn InsertNode(s, app, before: Int, text: Str) -> Int {
            let b = node(s, before)?;
            s.items_mut().insert(b, text)
        }
        fn DeleteNode(s, app, node_: Int) {
            let n = node(s, node_)?;
            s.delete_node(app, n)
        }
        fn Clear(s, app) { s.items_mut().clear() }
        fn NodeCount(s, app) -> Int { s.items().count() }
        fn NodeText(s, app, node_: Int) -> Str {
            let n = node(s, node_)?;
            s.items().get(n).map(|x| x.text.clone()).unwrap_or_default()
        }
        fn SetNodeText(s, app, node_: Int, text: Str) {
            let n = node(s, node_)?;
            if let Some(x) = s.items_mut().get_mut(n) {
                x.text = text;
            }
        }
        fn NodeData(s, app, node_: Int) -> Int {
            let n = node(s, node_)?;
            s.items().get(n).map_or(0, |x| x.data)
        }
        fn SetNodeData(s, app, node_: Int, data: Int) {
            let n = node(s, node_)?;
            if let Some(x) = s.items_mut().get_mut(n) {
                x.data = data as u64;
            }
        }
        fn SetNodeImage(s, app, node_: Int, image_index: Int, selected_index: Int) {
            let n = node(s, node_)?;
            if let Some(x) = s.items_mut().get_mut(n) {
                x.image_index = image_index as i32;
                x.selected_index = selected_index as i32;
            }
        }
        /// The parent (-1: a top-level node).
        fn NodeParent(s, app, node_: Int) -> Int {
            let n = node(s, node_)?;
            s.items().get(n).and_then(|x| x.parent())
        }
        /// The number of children (`node` -1: of the top level).
        fn NodeChildCount(s, app, node_: Int) -> Int {
            let p = parent_node(s, node_)?;
            match p {
                Some(n) => s.items().get(n).map_or(0, |x| x.children().len()),
                None => s.items().roots().len(),
            }
        }
        /// Child `index` (`node` -1: a top-level node).
        fn NodeChild(s, app, node_: Int, index: Int) -> Int {
            let p = parent_node(s, node_)?;
            let kids: Vec<NodeId> = match p {
                Some(n) => s.items().get(n).map(|x| x.children().to_vec()).unwrap_or_default(),
                None => s.items().roots().to_vec(),
            };
            kids[ix(index, kids.len())?]
        }
        fn NodeLevel(s, app, node_: Int) -> Int {
            let n = node(s, node_)?;
            s.items().level(n)
        }
        fn NodeExpanded(s, app, node_: Int) -> Bool {
            let n = node(s, node_)?;
            s.items().get(n).is_some_and(|x| x.expanded)
        }
        fn Expand(s, app, node_: Int, expanded: Bool) {
            let n = node(s, node_)?;
            s.set_expanded(app, n, expanded)
        }
        fn FullExpand(s, app) { s.full_expand() }
        fn FullCollapse(s, app) { s.full_collapse() }
        /// The selected node (-1: none).
        fn Selected(s, app) -> Int { s.selected() }
        /// Selects `node` (-1: none), firing `OnChanging`/`OnChange`.
        fn Select(s, app, node_: Int) {
            let n = parent_node(s, node_)?;
            s.select(app, n)
        }
        /// The first node with text `text` (-1: none).
        fn FindNode(s, app, text: Str) -> Int { s.items().find(&text) }
        fn FindData(s, app, data: Int) -> Int { s.items().find_data(data as u64) }
        fn NodeChecked(s, app, node_: Int) -> Bool {
            let n = node(s, node_)?;
            s.check_state(n) == CheckBoxState::Checked
        }
        fn SetNodeChecked(s, app, node_: Int, checked: Bool) {
            let n = node(s, node_)?;
            s.set_check_state(app, n, if checked { CheckBoxState::Checked } else { CheckBoxState::Unchecked })
        }
        fn AlphaSort(s, app, recurse: Bool) { s.alpha_sort(app, recurse) }
        fn BeginUpdate(s, app) { s.begin_update() }
        fn EndUpdate(s, app) { s.end_update() }
        /// The node at a point (-1: none).
        fn NodeAt(s, app, x: Int, y: Int) -> Int { s.get_node_at(app, x as i32, y as i32) }
        /// The nodes as indented text lines (`Items.SaveToStream`'s form).
        fn Lines(s, app) -> List { s.items().to_lines() }
        fn SetLines(s, app, lines: List) { s.items_mut().set_lines(&lines) }
        fn SaveToFile(s, app, path: Str) -> Bool { io(s.items().save_to_file(std::path::Path::new(&path)))? }
        fn LoadFromFile(s, app, path: Str) -> Bool { io(s.items_mut().load_from_file(std::path::Path::new(&path)))? }
    }
}

fn item(s: &ListView, i: i64) -> Result<usize, MethodError> {
    ix(i, s.item_count())
}

crate::reflect_methods! {
    impl ListView : CONTROL {
        /// `Items.Add` with its caption and the other columns' texts; its index.
        fn AddItem(s, app, caption: Str, sub_items: List) -> Int {
            s.add_item(ListItem { caption, sub_items, ..ListItem::default() })
        }
        fn InsertItem(s, app, index: Int, caption: Str, sub_items: List) -> Int {
            let i = ix_end(index, s.item_count())?;
            s.insert_item(app, i, ListItem { caption, sub_items, ..ListItem::default() })
        }
        fn DeleteItem(s, app, index: Int) {
            let i = item(s, index)?;
            s.delete(app, i)
        }
        fn Clear(s, app) { s.clear() }
        fn ItemCount(s, app) -> Int { s.item_count() }
        fn Caption(s, app, index: Int) -> Str {
            let i = item(s, index)?;
            s.items()[i].caption.clone()
        }
        fn SetCaption(s, app, index: Int, text: Str) {
            let i = item(s, index)?;
            if let Some(it) = s.item_mut(i) {
                it.caption = text;
            }
        }
        /// The text of column `col` (0: the caption).
        fn SubItem(s, app, index: Int, col: Int) -> Str {
            let i = item(s, index)?;
            s.items()[i].text(col.max(0) as usize).to_string()
        }
        fn SetSubItem(s, app, index: Int, col: Int, text: Str) {
            let i = item(s, index)?;
            if let Some(it) = s.item_mut(i) {
                match col {
                    c if c <= 0 => it.caption = text,
                    c => {
                        let c = c as usize - 1;
                        if it.sub_items.len() <= c {
                            it.sub_items.resize(c + 1, String::new());
                        }
                        it.sub_items[c] = text;
                    }
                }
            }
        }
        fn ItemData(s, app, index: Int) -> Int {
            let i = item(s, index)?;
            s.items()[i].data
        }
        fn SetItemData(s, app, index: Int, data: Int) {
            let i = item(s, index)?;
            if let Some(it) = s.item_mut(i) {
                it.data = data as u64;
            }
        }
        fn ItemChecked(s, app, index: Int) -> Bool {
            let i = item(s, index)?;
            s.items()[i].checked
        }
        fn SetItemChecked(s, app, index: Int, checked: Bool) {
            let i = item(s, index)?;
            if let Some(it) = s.item_mut(i) {
                it.checked = checked;
            }
        }
        fn SetItemImage(s, app, index: Int, image_index: Int) {
            let i = item(s, index)?;
            if let Some(it) = s.item_mut(i) {
                it.image_index = image_index as i32;
            }
        }
        fn AddColumn(s, app, caption: Str, width: Int) { s.add_column(caption, width as i32) }
        fn ColumnCount(s, app) -> Int { s.columns().len() }
        /// The selected item (-1: none).
        fn Selected(s, app) -> Int { s.selected() }
        fn SetSelected(s, app, index: Int) { s.set_selected(opt_ix(index)) }
        fn IsSelected(s, app, index: Int) -> Bool {
            let i = item(s, index)?;
            s.is_selected(i)
        }
        fn SetItemSelected(s, app, index: Int, selected: Bool) {
            let i = item(s, index)?;
            s.set_item_selected(i, selected)
        }
        fn SelCount(s, app) -> Int { s.sel_count() }
        fn SelectAll(s, app) { s.select_all() }
        fn ClearSelection(s, app) { s.clear_selection() }
        /// Sorts by column `col` (0: the captions).
        fn Sort(s, app, col: Int, descending: Bool) {
            s.sort(col.max(0) as usize, if descending { crate::comctrls::SortDirection::Descending } else { crate::comctrls::SortDirection::Ascending })
        }
        fn AlphaSort(s, app) { s.alpha_sort(app) }
        /// The first item from `start` whose caption is (or starts with) `text`.
        fn FindCaption(s, app, start: Int, text: Str, partial: Bool) -> Int {
            s.find_caption(app, start.max(0) as usize, &text, partial, true, false)
        }
        fn FindData(s, app, start: Int, data: Int) -> Int { s.find_data(start.max(0) as usize, data as u64, true, false) }
        fn ItemAt(s, app, x: Int, y: Int) -> Int { s.get_item_at(app, x as i32, y as i32) }
        fn ItemRect(s, app, index: Int) -> Rect { s.item_rect(app, index.max(0) as usize).unwrap_or_default() }
    }
}

crate::reflect_methods! {
    impl PageControl : CONTROL {
        fn PageCount(s, app) -> Int { s.page_count(app) }
        fn Pages(s, app, index: Int) -> Ref {
            let pages = s.pages(app);
            pages[ix(index, pages.len())?]
        }
        fn ActivePage(s, app) -> Ref { s.active_page() }
        /// -1 when there is none.
        fn ActivePageIndex(s, app) -> Int { s.active_page_index(app) }
        fn SelectPage(s, app, page: Ref) -> Bool { s.select_page(app, page) }
        fn SelectPageIndex(s, app, index: Int) -> Bool { s.select_page_index(app, index.max(0) as usize) }
        fn SelectNextPage(s, app, forward: Bool) { s.select_next_page(app, forward) }
        fn MovePage(s, app, page: Ref, to: Int) {
            let p = page.ok_or_else(|| fail("no page"))?;
            s.move_page(app, p, to.max(0) as usize)
        }
        fn IndexOfTabAt(s, app, x: Int, y: Int) -> Int { s.index_of_tab_at(app, x as i32, y as i32) }
    }
    app {
        /// A new `TabSheet` with `caption` at the end; the page.
        fn AddPage(app, id, caption: Str) -> Ref {
            let owner = app.get_dyn(id).and_then(|c| c.base().owner()).or(Some(id));
            let h = app.create_control::<crate::comctrls::TabSheet>(owner, id);
            if let Some(p) = app.get_mut::<crate::comctrls::TabSheet>(h) {
                p.set_caption(caption);
            }
            h.id()
        }
    }
}

crate::reflect_methods! {
    impl TabControl : CONTROL {
        fn Tabs(s, app) -> List { s.tabs().to_vec() }
        fn SetTabs(s, app, tabs: List) { s.set_tabs(tabs) }
        fn AddTab(s, app, caption: Str) -> Int {
            let mut t = s.tabs().to_vec();
            t.push(caption);
            let n = t.len() - 1;
            s.set_tabs(t);
            n
        }
        fn TabIndex(s, app) -> Int { s.tab_index() }
        /// Selects tab `index`, firing `OnChanging`/`OnChange`.
        fn SelectTab(s, app, index: Int) -> Bool { s.select_tab(app, index as i32) }
        fn IndexOfTabAt(s, app, x: Int, y: Int) -> Int { s.index_of_tab_at(app, x as i32, y as i32) }
    }
}

// ---------------------------------------------------------------------------
// Grids
// ---------------------------------------------------------------------------

use crate::grids::{DrawGrid, StringGrid};

macro_rules! grid_methods {
    ($ty:ty) => {
        crate::reflect_methods! {
            impl $ty : CONTROL {
                /// `Cells[col, row]`.
                fn Cell(s, app, col: Int, row: Int) -> Str {
                    let (c, r) = (ix(col, s.col_count())?, ix(row, s.row_count())?);
                    s.cell(c, r).to_string()
                }
                fn SetCell(s, app, col: Int, row: Int, text: Str) {
                    let (c, r) = (ix(col, s.col_count())?, ix(row, s.row_count())?);
                    s.set_cell(c, r, text)
                }
                fn Object(s, app, col: Int, row: Int) -> Int {
                    let (c, r) = (ix(col, s.col_count())?, ix(row, s.row_count())?);
                    s.object(c, r)
                }
                fn SetObject(s, app, col: Int, row: Int, object: Int) {
                    let (c, r) = (ix(col, s.col_count())?, ix(row, s.row_count())?);
                    s.set_object(c, r, object as u64)
                }
                fn ColCount(s, app) -> Int { s.col_count() }
                fn RowCount(s, app) -> Int { s.row_count() }
                fn SetColCount(s, app, n: Int) { s.set_col_count(n.max(0) as usize) }
                fn SetRowCount(s, app, n: Int) { s.set_row_count(n.max(0) as usize) }
                /// `Rows[row]` as a list.
                fn RowStrings(s, app, row: Int) -> List {
                    let r = ix(row, s.row_count())?;
                    s.row_strings(r).to_vec()
                }
                fn SetRowStrings(s, app, row: Int, values: List) {
                    let r = ix(row, s.row_count())?;
                    s.set_row_strings(r, &crate::strings::Strings::from(values))
                }
                fn ColStrings(s, app, col: Int) -> List {
                    let c = ix(col, s.col_count())?;
                    s.col_strings(c).to_vec()
                }
                fn Clear(s, app) { s.clear() }
                fn InsertRow(s, app, row: Int) {
                    let r = ix_end(row, s.row_count())?;
                    s.insert_row(r)
                }
                fn DeleteRow(s, app, row: Int) {
                    let r = ix(row, s.row_count())?;
                    s.delete_row(r)
                }
                fn InsertCol(s, app, col: Int) {
                    let c = ix_end(col, s.col_count())?;
                    s.insert_col_row(true, c)
                }
                fn DeleteCol(s, app, col: Int) {
                    let c = ix(col, s.col_count())?;
                    s.delete_col_row(true, c)
                }
                fn MoveRow(s, app, from: Int, to: Int) {
                    let n = s.row_count();
                    let (f, t) = (ix(from, n)?, ix(to, n)?);
                    s.move_col_row(false, f, t)
                }
                fn MoveCol(s, app, from: Int, to: Int) {
                    let n = s.col_count();
                    let (f, t) = (ix(from, n)?, ix(to, n)?);
                    s.move_col_row(true, f, t)
                }
                /// Sorts the non-fixed rows by column `col`.
                fn SortByColumn(s, app, col: Int, descending: Bool) {
                    let c = ix(col, s.col_count())?;
                    let (from, to) = (s.fixed_rows(), s.row_count().saturating_sub(1));
                    if from < to {
                        s.sort_col_row_with(app, true, c, from, to, descending)
                    }
                }
                fn Col(s, app) -> Int { s.col() }
                fn Row(s, app) -> Int { s.row() }
                /// Moves the focus to a cell (`OnSelectCell` may refuse).
                fn Select(s, app, col: Int, row: Int) -> Bool { s.select(app, col.max(0) as usize, row.max(0) as usize) }
                fn ColWidth(s, app, col: Int) -> Int { s.col_width(ix(col, s.col_count())?) }
                fn SetColWidth(s, app, col: Int, width: Int) {
                    let c = ix(col, s.col_count())?;
                    s.set_col_width(c, width as i32)
                }
                fn RowHeight(s, app, row: Int) -> Int { s.row_height(ix(row, s.row_count())?) }
                fn SetRowHeight(s, app, row: Int, height: Int) {
                    let r = ix(row, s.row_count())?;
                    s.set_row_height(r, height as i32)
                }
                fn AutoSizeColumns(s, app) { s.auto_size_columns(app.metrics()) }
                fn AddColumn(s, app, title: Str, width: Int) -> Int { s.add_column(&title, width as i32) }
                fn CellRect(s, app, col: Int, row: Int) -> Rect { s.cell_rect(col.max(0) as usize, row.max(0) as usize) }
                /// The cell at a point, as (col, row); (-1, -1) for none.
                fn MouseToCell(s, app, x: Int, y: Int) -> Point {
                    s.mouse_to_cell(Point::new(x as i32, y as i32)).map_or(Point::new(-1, -1), |(c, r)| Point::new(c as i32, r as i32))
                }
                fn SelectionText(s, app) -> Str { s.selection_text() }
                fn CopyToClipboard(s, app) { s.copy_to_clipboard(app) }
                fn TopRow(s, app) -> Int { s.top_row() }
                fn SetTopRow(s, app, row: Int) { s.set_top_row(row.max(0) as usize) }
            }
        }
    };
}
grid_methods!(StringGrid);
grid_methods!(DrawGrid);

// ---------------------------------------------------------------------------
// Non-visual components and dialogs
// ---------------------------------------------------------------------------

crate::reflect_methods! {
    impl crate::extctrls::Timer : COMPONENT {
        fn Start(s, app) { s.set_enabled(true) }
        fn Stop(s, app) { s.set_enabled(false) }
        /// Runs `OnTimer` now.
        fn FireNow(s, app) { s.fire_now(app) }
    }
}

crate::reflect_methods! {
    impl crate::trayicon::TrayIcon : COMPONENT {
        fn Show(s, app) { s.show(app) }
        fn Hide(s, app) { s.hide(app) }
        /// A balloon notification with `title` and `hint`.
        fn ShowBalloonHint(s, app, title: Str, hint: Str) {
            s.set_balloon_title(title);
            s.set_balloon_hint(hint);
            s.show_balloon_hint(app)
        }
        /// Hides `form` (nil: the main form), showing the icon.
        fn MinimizeToTray(s, app, form: Ref) { s.minimize_to_tray(app, form) }
        fn Restore(s, app) { s.restore(app) }
    }
}

macro_rules! dialog_methods {
    ($($ty:ty),*) => {$(
        crate::reflect_methods! {
            impl $ty : COMPONENT {
                /// Shows the dialog; whether the user accepted it.
                fn Execute(s, app) -> Bool { s.execute(app) }
            }
        }
    )*};
}
dialog_methods!(
    crate::dialogs::ColorDialog,
    crate::dialogs::SelectDirectoryDialog,
    crate::extdlgs::FontDialog,
    crate::extdlgs::FindDialog,
    crate::extdlgs::ReplaceDialog,
    crate::extdlgs::PrintDialog,
    crate::extdlgs::PrinterSetupDialog,
    crate::extdlgs::PageSetupDialog,
    crate::extdlgs::TaskDialog
);

crate::reflect_methods! {
    impl crate::dialogs::OpenDialog : COMPONENT {
        fn Execute(s, app) -> Bool { s.execute(app) }
        /// The files chosen (`Files`).
        fn Files(s, app) -> List { s.files().to_vec() }
    }
}

crate::reflect_methods! {
    impl crate::dialogs::SaveDialog : COMPONENT {
        fn Execute(s, app) -> Bool { s.execute(app) }
    }
}

#[cfg(feature = "ext-dialogs")]
dialog_methods!(
    crate::extra::duallist::DualListDialog,
    crate::extra::logindialog::LoginDialog,
    crate::extra::progressdlg::ProgressDialog
);

#[cfg(feature = "ext-dialogs")]
crate::reflect_methods! {
    impl crate::extra::dsadialog::DSADialog : COMPONENT {
        /// Shows the dialog; its modal result (`mrOk` is 1), the remembered
        /// one when "don't show again" was chosen.
        fn Execute(s, app) -> Int { s.execute(app).ord() }
    }
}

#[cfg(feature = "notifications")]
crate::reflect_methods! {
    impl crate::notifier::DesktopAlert : COMPONENT {
        /// Shows the alert.
        fn Execute(s, app) { s.execute(app) }
    }
}

#[cfg(feature = "notifications")]
use crate::balloonhint::BalloonHint;

#[cfg(feature = "notifications")]
crate::reflect_methods! {
    impl BalloonHint : COMPONENT {
        /// Sets the title and the text of the balloon.
        fn SetContent(s, app, title: Str, description: Str) {
            s.set_title(title);
            s.set_description(description)
        }
        /// The balloon pointing at `control`.
        fn ShowHint(s, app, control: Ref) {
            let c = control.ok_or_else(|| fail("no control"))?;
            s.show_hint(app, c)
        }
        /// The balloon pointing at a screen position.
        fn ShowHintAt(s, app, x: Int, y: Int) { s.show_hint_at(app, Point::new(x as i32, y as i32)) }
        fn HideHint(s, app) { s.hide_hint(app) }
        fn Showing(s, app) -> Bool { s.showing() }
        fn SetHideAfter(s, app, milliseconds: Int) { s.set_hide_after(milliseconds as i32) }
    }
}

#[cfg(feature = "native-notifications")]
use crate::toast::Toast;

#[cfg(feature = "native-notifications")]
crate::reflect_methods! {
    impl Toast : COMPONENT {
        /// Shows the toast; whether it was delivered.
        fn Show(s, app) -> Bool { s.show(app) }
        fn Hide(s, app) { s.hide(app) }
        fn IsShown(s, app) -> Bool { s.is_shown() }
        fn SetContent(s, app, title: Str, text: Str) {
            s.set_title(title);
            s.set_text(text)
        }
        /// The action buttons, left to right.
        fn SetButtons(s, app, buttons: List) { s.set_buttons(buttons) }
        fn SetSilent(s, app, silent: Bool) { s.set_silent(silent) }
    }
}

#[cfg(feature = "help-provider")]
use crate::helpprovider::HelpProvider;

#[cfg(feature = "help-provider")]
crate::reflect_methods! {
    impl HelpProvider : COMPONENT {
        fn HelpString(s, app, control: Ref) -> Str {
            let c = control.ok_or_else(|| fail("no control"))?;
            s.help_string(app, c)
        }
        /// The popup text of `control` (a named control).
        fn SetHelpString(s, app, control: Ref, text: Str) {
            let c = control.ok_or_else(|| fail("no control"))?;
            s.set_help_string(app, c, &text)
        }
        fn HelpKeyword(s, app, control: Ref) -> Str {
            let c = control.ok_or_else(|| fail("no control"))?;
            s.help_keyword(app, c)
        }
        /// The topic of `control` in `HelpNamespace`.
        fn SetHelpKeyword(s, app, control: Ref, keyword: Str) {
            let c = control.ok_or_else(|| fail("no control"))?;
            s.set_help_keyword(app, c, &keyword)
        }
        fn SetShowHelp(s, app, control: Ref, show: Bool) {
            let c = control.ok_or_else(|| fail("no control"))?;
            s.set_show_help(app, c, show)
        }
        /// What `keyword` opens in `HelpNamespace` ("" for nothing).
        fn TopicFor(s, app, keyword: Str) -> Str { s.topic_for(&keyword) }
        /// F1 on `control`: shows its help; whether a control with help was found.
        fn ShowHelp(s, app, control: Ref) -> Bool {
            let c = control.ok_or_else(|| fail("no control"))?;
            s.show_help_for(app, c)
        }
        fn SetHelpNamespace(s, app, namespace: Str) { s.set_help_namespace(namespace) }
    }
}

// ---------------------------------------------------------------------------
// Services: threads, processes, directory watching
// ---------------------------------------------------------------------------

crate::reflect_methods! {
    impl crate::extra::thread::ThreadComponent : COMPONENT {
        /// Asks every worker to stop.
        fn Terminate(s, app) { s.terminate() }
        /// The number of running workers.
        fn Count(s, app) -> Int { s.count() }
        fn OneThreadIsRunning(s, app) -> Bool { s.one_thread_is_running() }
        fn SetExclusive(s, app, exclusive: Bool) { s.set_exclusive(exclusive) }
    }
}

#[cfg(feature = "process")]
use crate::extra::process::Process;

#[cfg(feature = "process")]
crate::reflect_methods! {
    impl Process : COMPONENT {
        fn SetExecutable(s, app, path: Str) { s.executable = path }
        /// The command line arguments, one per item.
        fn SetParameters(s, app, parameters: List) { s.parameters.set_from_vec(parameters) }
        fn SetCurrentDirectory(s, app, directory: Str) { s.current_directory = directory }
        /// Starts the program.
        fn Execute(s, app) -> Bool { io(s.execute(app))? }
        /// Ends the program; whether it was running.
        fn Terminate(s, app) -> Bool { s.terminate() }
        fn Running(s, app) -> Bool { s.running() }
        /// The exit code (-1 while unknown).
        fn ExitCode(s, app) -> Int { s.exit_code().unwrap_or(-1) }
        fn ProcessID(s, app) -> Int { s.process_id() }
        /// What the program wrote to its output so far.
        fn Output(s, app) -> Str { s.output.clone() }
        fn ErrorOutput(s, app) -> Str { s.stderr.clone() }
        fn ClearOutput(s, app) {
            s.output.clear();
            s.stderr.clear()
        }
        /// Sends text to the program's input (`poUsePipes`).
        fn WriteInput(s, app, text: Str) -> Bool { io(s.write_input(&text))? }
        fn CloseInput(s, app) { s.close_input() }
    }
}

#[cfg(feature = "fswatch")]
use crate::extra::changenotify::{ChangeNotify, ChangeNotifyItem};

#[cfg(feature = "fswatch")]
crate::reflect_methods! {
    impl ChangeNotify : COMPONENT {
        /// Watches `directory` too (file names, folder names, last write).
        fn AddDirectory(s, app, directory: Str, include_subtrees: Bool) {
            s.add(&directory, include_subtrees, ChangeNotifyItem::default().actions)
        }
        fn Clear(s, app) { s.notifications_mut().clear() }
        fn Active(s, app) -> Bool { s.active() }
        /// Starts or stops watching.
        fn SetActive(s, app, active: Bool) { s.set_active(app, active) }
    }
}

// ---------------------------------------------------------------------------
// Rich and code editors
// ---------------------------------------------------------------------------

use crate::richedit::{RichEdit, SearchType};

crate::reflect_methods! {
    impl RichEdit : CONTROL {
        fn Text(s, app) -> Str { s.text() }
        /// Replaces everything with plain text.
        fn SetText(s, app, text: Str) { s.set_text(&text) }
        fn Clear(s, app) { s.set_text("") }
        fn Lines(s, app) -> List { s.lines() }
        fn LineCount(s, app) -> Int { s.paragraph_count() }
        fn Rtf(s, app) -> Str { s.rtf() }
        fn LoadRtf(s, app, rtf: Str) { s.load_rtf(&rtf) }
        /// RTF unless `PlainText` (or not RTF).
        fn LoadFromFile(s, app, path: Str) -> Bool { io(s.load_from_file(std::path::Path::new(&path)))? }
        fn SaveToFile(s, app, path: Str) -> Bool { io(s.save_to_file(std::path::Path::new(&path)))? }
        fn SelectAll(s, app) { s.select_all() }
        fn Select(s, app, start: Int, length: Int) { s.select(start.max(0) as usize, length.max(0) as usize) }
        fn SelStart(s, app) -> Int { s.sel_start() }
        fn SelLength(s, app) -> Int { s.sel_length() }
        fn SelText(s, app) -> Str { s.selected_text() }
        /// Types `text` at the caret (replacing the selection).
        fn InsertText(s, app, text: Str) { s.insert_text(app, &text) }
        fn DeleteSelection(s, app) { s.delete_selection(app) }
        fn ClearSelection(s, app) { s.clear_selection(app) }
        fn CopyToClipboard(s, app) { s.copy_to_clipboard(app) }
        fn CutToClipboard(s, app) { s.cut_to_clipboard(app) }
        fn PasteFromClipboard(s, app) { s.paste_from_clipboard(app) }
        fn Undo(s, app) { s.undo() }
        fn Redo(s, app) { s.redo() }
        fn CanUndo(s, app) -> Bool { s.can_undo() }
        fn ClearUndo(s, app) { s.clear_undo() }
        /// The selection's (or typed) style.
        fn SetSelBold(s, app, bold: Bool) { s.set_sel_attributes(app, move |a| a.bold = bold) }
        fn SetSelItalic(s, app, italic: Bool) { s.set_sel_attributes(app, move |a| a.italic = italic) }
        fn SetSelUnderline(s, app, underline: Bool) { s.set_sel_attributes(app, move |a| a.underline = underline) }
        fn SetSelColor(s, app, color: Color) { s.set_sel_attributes(app, move |a| a.color = color) }
        fn SetSelFontSize(s, app, size: Int) { s.set_sel_attributes(app, move |a| a.size = size as i32) }
        fn SetSelFontName(s, app, name: Str) { s.set_sel_attributes(app, move |a| a.name = name.clone()) }
        /// The offset of the first match from `start` (-1: none).
        fn FindText(s, app, search: Str, start: Int, length: Int, match_case: Bool, whole_word: Bool) -> Int {
            let mut o = crate::types::EnumSet::<SearchType>::empty();
            if match_case {
                o.include(SearchType::MatchCase);
            }
            if whole_word {
                o.include(SearchType::WholeWord);
            }
            s.find_text(&search, start.max(0) as usize, length.max(0) as usize, o)
        }
        fn Zoom(s, app) -> Int { s.zoom() }
        fn SetZoom(s, app, percent: Int) { s.set_zoom(percent as i32) }
        fn WordWrap(s, app) -> Bool { s.word_wrap() }
        fn SetWordWrap(s, app, wrap: Bool) { s.set_word_wrap(wrap) }
    }
}

#[cfg(feature = "code-editor-core")]
use crate::extra::{CodeEdit, SearchOptions, TextPos};

#[cfg(feature = "code-editor-core")]
crate::reflect_methods! {
    impl CodeEdit : CONTROL {
        fn Text(s, app) -> Str { s.text() }
        fn SetText(s, app, text: Str) { s.set_text(&text) }
        /// Empties the text (and its undo history).
        fn Clear(s, app) { s.set_text("") }
        fn Lines(s, app) -> List { s.lines() }
        fn LineCount(s, app) -> Int { s.line_count() }
        /// Line `index` (0-based) without its line break.
        fn LineText(s, app, index: Int) -> Str {
            let i = ix(index, s.line_count())?;
            s.line_text(i)
        }
        fn LoadFromFile(s, app, path: Str) -> Bool {
            let text = std::fs::read_to_string(&path).map_err(|e| fail(format!("{path}: {e}")))?;
            s.set_text(&text);
            true
        }
        fn SaveToFile(s, app, path: Str) -> Bool { io(std::fs::write(&path, s.text()))? }
        fn Modified(s, app) -> Bool { s.modified() }
        fn SetModified(s, app, modified: Bool) { s.set_modified(modified) }
        fn Undo(s, app) { s.undo(app) }
        fn Redo(s, app) { s.redo(app) }
        fn CanUndo(s, app) -> Bool { s.can_undo() }
        fn CanRedo(s, app) -> Bool { s.can_redo() }
        fn SelectAll(s, app) { s.select_all() }
        fn HasSelection(s, app) -> Bool { s.has_selection() }
        fn SelectedText(s, app) -> Str { s.selected_text() }
        fn DeleteSelection(s, app) { s.delete_selection(app) }
        /// Types `text` at the caret (replacing the selection).
        fn InsertText(s, app, text: Str) { s.insert_text(app, &text) }
        fn Copy(s, app) { s.copy(app) }
        fn Cut(s, app) { s.cut(app) }
        fn Paste(s, app) { s.paste(app) }
        /// The caret to line `line` (0-based), column 0, shown in view.
        fn GoToLine(s, app, line: Int) { s.goto(TextPos::new(line.max(0) as usize, 0)) }
        fn SetCaret(s, app, line: Int, column: Int) { s.goto(TextPos::new(line.max(0) as usize, column.max(0) as usize)) }
        fn CaretLine(s, app) -> Int { s.caret().line }
        fn CaretColumn(s, app) -> Int { s.caret().col }
        fn ScrollToLine(s, app, line: Int) { s.scroll_to_line(line.max(0) as usize) }
        fn TopLine(s, app) -> Int { s.top_line() }
        /// Highlights every match of `query`; the number of matches.
        fn Find(s, app, query: Str, match_case: Bool, whole_word: Bool, regex: Bool) -> Int {
            let opts = SearchOptions { match_case, whole_word, regex, ..SearchOptions::default() };
            s.set_search(&query, opts).map_err(fail)?
        }
        /// Goes to the next (or previous) match; whether there is one.
        fn FindNext(s, app, forward: Bool) -> Bool { s.find_next(forward) }
        fn ClearSearch(s, app) { s.clear_search() }
        fn ReplaceCurrent(s, app, replacement: Str) -> Bool { s.replace_current(app, &replacement) }
        /// Replaces every match; how many.
        fn ReplaceAll(s, app, replacement: Str) -> Int { s.replace_all(app, &replacement) }
        fn WordWrap(s, app) -> Bool { s.word_wrap() }
        fn SetWordWrap(s, app, wrap: Bool) { s.set_word_wrap(wrap) }
        /// Points added to the font size (-8 to 32).
        fn Zoom(s, app) -> Int { s.zoom() }
        fn SetZoom(s, app, points: Int) { s.set_zoom(points as i32) }
        fn FoldAll(s, app) { s.fold_all() }
        fn UnfoldAll(s, app) { s.unfold_all() }
        fn SortLines(s, app, descending: Bool) -> Bool { s.sort_lines(app, descending) }
        fn TrimTrailingWhitespace(s, app) -> Int { s.trim_trailing_whitespace(app) }
    }
}

// ---------------------------------------------------------------------------
// Log view, web view, media player
// ---------------------------------------------------------------------------

#[cfg(feature = "log-view")]
use crate::logview::{LogLevel, LogView};

/// A `LogLevel` from its ordinal (`llTrace` 0 ... `llCritical` 5).
#[cfg(feature = "log-view")]
fn log_level(i: i64) -> Result<LogLevel, MethodError> {
    usize::try_from(i)
        .ok()
        .and_then(LogLevel::from_ord)
        .ok_or_else(|| fail("level is 0 (trace) to 5 (critical)"))
}

#[cfg(feature = "log-view")]
crate::reflect_methods! {
    impl LogView : CONTROL {
        /// Appends a record (`llTrace` 0, `llDebug` 1, `llInfo` 2,
        /// `llWarning` 3, `llError` 4, `llCritical` 5); its sequence number.
        fn Add(s, app, level: Int, source: Str, message: Str) -> Int {
            let l = log_level(level)?;
            s.add(app, l, source, message)
        }
        /// An `llInfo` record without a source.
        fn Log(s, app, message: Str) -> Int { s.add(app, LogLevel::Info, "", message) }
        fn Clear(s, app) { s.clear() }
        fn RecordCount(s, app) -> Int { s.record_count() }
        /// The records shown (after the filters).
        fn RowCount(s, app) -> Int { s.row_count() }
        fn RowText(s, app, row: Int) -> Str {
            let r = s.row_record(row as i32).ok_or_else(|| fail(format!("no row {row}")))?;
            s.record_text(r)
        }
        /// The shown records as text lines.
        fn Text(s, app) -> Str { s.text() }
        fn SaveToFile(s, app, path: Str) -> Bool { io(std::fs::write(&path, s.text()))? }
        fn MinLevel(s, app) -> Int { s.min_level().ord() }
        fn SetMinLevel(s, app, level: Int) {
            let l = log_level(level)?;
            s.set_min_level_now(app, l)
        }
        fn LevelVisible(s, app, level: Int) -> Bool { s.level_visible(log_level(level)?) }
        fn SetLevelVisible(s, app, level: Int, visible: Bool) {
            let l = log_level(level)?;
            s.set_level_visible(app, l, visible)
        }
        fn Filter(s, app) -> Str { s.filter().to_string() }
        fn SetFilter(s, app, text: Str) { s.set_filter_now(app, text) }
        fn SearchText(s, app) -> Str { s.search_text().to_string() }
        fn SetSearchText(s, app, text: Str) { s.set_search_text(text) }
        /// The row of the next match (-1: none).
        fn FindNext(s, app) -> Int { s.find_next(app).unwrap_or(-1) }
        fn FindPrev(s, app) -> Int { s.find_prev(app).unwrap_or(-1) }
        fn MaxRecords(s, app) -> Int { s.max_records() }
        fn SetMaxRecords(s, app, count: Int) { s.set_max_records(count as i32) }
        fn SelectAll(s, app) { s.select_all() }
        fn SelectedText(s, app) -> Str { s.selected_text() }
        fn CopyToClipboard(s, app) -> Bool { s.copy_to_clipboard(app) }
        fn TopRow(s, app) -> Int { s.top_row() }
        fn SetTopRow(s, app, row: Int) { s.set_top_row(row as i32) }
        /// Scrolls `row` into view.
        fn MakeVisible(s, app, row: Int) { s.make_visible(row as i32) }
    }
}

use crate::webview::WebView;

crate::reflect_methods! {
    impl WebView : CONTROL {
        fn Navigate(s, app, url: Str) { s.navigate(url) }
        fn Url(s, app) -> Str { s.url().to_string() }
        /// The address the page is at now.
        fn LocationUrl(s, app) -> Str { s.location_url().to_string() }
        fn DocumentTitle(s, app) -> Str { s.document_title().to_string() }
        /// Shows `html` as the page.
        fn LoadHtml(s, app, html: Str) { s.load_html(&html) }
        fn Html(s, app) -> Str { s.html() }
        fn GoBack(s, app) { s.go_back() }
        fn GoForward(s, app) { s.go_forward() }
        fn CanGoBack(s, app) -> Bool { s.can_go_back() }
        fn CanGoForward(s, app) -> Bool { s.can_go_forward() }
        fn Reload(s, app) { s.reload_page() }
        fn Stop(s, app) { s.stop() }
        /// Runs JavaScript in the page (`OnExecuteScript` gets no result here).
        fn ExecuteScript(s, app, script: Str) { s.execute_script(&script) }
        fn ZoomFactor(s, app) -> Float { s.zoom_factor() }
        fn SetZoomFactor(s, app, factor: Float) { s.set_zoom_factor(factor) }
        fn Print(s, app) { s.print() }
        /// Opens the page in the system's browser (web and mail links only).
        fn OpenExternally(s, app) { s.open_externally() }
        /// Whether a real browser shows the page.
        fn IsNative(s, app) -> Bool { s.is_native() }
    }
}

#[cfg(feature = "media-player")]
use crate::media::{MediaPlayer, MediaState};

#[cfg(feature = "media-player")]
crate::reflect_methods! {
    impl MediaPlayer : CONTROL {
        /// Opens `FileName`.
        fn Open(s, app) { s.open(app) }
        /// Opens `path` (a file or URL).
        fn Load(s, app, path: Str) {
            s.set_file_name(path);
            s.open(app)
        }
        fn Play(s, app) { s.play(app) }
        fn Pause(s, app) { s.pause(app) }
        fn TogglePlay(s, app) { s.toggle_play(app) }
        fn Stop(s, app) { s.stop(app) }
        fn Close(s, app) { s.close(app) }
        /// To `ms` milliseconds.
        fn Seek(s, app, ms: Int) { s.seek(app, ms) }
        fn Position(s, app) -> Int { s.position() }
        fn SetPosition(s, app, ms: Int) { s.set_position(ms) }
        /// In milliseconds (0: unknown).
        fn Duration(s, app) -> Int { s.duration() }
        fn Volume(s, app) -> Int { s.volume() }
        /// 0 to 100.
        fn SetVolume(s, app, volume: Int) { s.set_volume(volume as i32) }
        fn Muted(s, app) -> Bool { s.muted() }
        fn SetMuted(s, app, muted: Bool) { s.set_muted(muted) }
        /// `msClosed` 0, `msOpening` 1, `msStopped` 2, `msPlaying` 3, `msPaused` 4, `msEnded` 5, `msError` 6.
        fn State(s, app) -> Int { s.state().ord() }
        fn IsPlaying(s, app) -> Bool { s.state() == MediaState::Playing }
        fn FileName(s, app) -> Str { s.file_name().to_string() }
        fn SetFileName(s, app, name: Str) { s.set_file_name(name) }
        fn ErrorText(s, app) -> Str { s.error_text().to_string() }
        fn HasVideo(s, app) -> Bool { s.has_video() }
    }
}

#[allow(dead_code)]
fn _uses(_: &App, _: ComponentId) {}
