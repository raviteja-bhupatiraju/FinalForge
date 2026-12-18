//! Reflection of every event argument type of the library: each field by
//! name ([`ArgsReflect`]).  An implementation is linked only into a
//! program that binds a dynamic handler to an event of that type.
//!
//! Conventions: enumerations are their ordinal (`Int`), a shift state is a
//! bit per `ShiftKey` ordinal, an optional index or node is `-1` when
//! absent, a virtual key `0` when swallowed.

#![allow(clippy::unnecessary_cast)]

use super::{ArgKind, ArgsType, enum_ord};
use crate::comctrls::UpDownButton;
use crate::ownerdraw::OwnerDrawState;
use crate::types::Color;
use crate::types::{EnumSet, EnumValue, Point, ShiftKey, ShiftState, VirtualKey};

fn shift_bits(s: &ShiftState) -> i64 {
    s.iter().fold(0, |b, k| b | (1 << k.ord()))
}
fn shift_from(b: i64) -> ShiftState {
    EnumSet::of(
        &ShiftKey::ALL
            .iter()
            .copied()
            .filter(|k| b & (1 << k.ord()) != 0)
            .collect::<Vec<_>>(),
    )
}
/// selected 1, focused 2, disabled 4, hot 8, checked 16, default 32.
fn draw_state_bits(s: &OwnerDrawState) -> i64 {
    [
        s.selected, s.focused, s.disabled, s.hot, s.checked, s.default,
    ]
    .iter()
    .enumerate()
    .fold(0, |b, (i, on)| if *on { b | (1 << i) } else { b })
}
/// LineUp 0, LineDown 1, PageUp 2, PageDown 3, Track 4, Top 5, Bottom 6.
fn scroll_code_ord(c: crate::messages::ScrollCode) -> i64 {
    use crate::messages::ScrollCode::*;
    match c {
        LineUp => 0,
        LineDown => 1,
        PageUp => 2,
        PageDown => 3,
        Track(_) => 4,
        Top => 5,
        Bottom => 6,
    }
}
fn scroll_code_of(v: i64) -> Option<crate::messages::ScrollCode> {
    use crate::messages::ScrollCode::*;
    Some(match v {
        0 => LineUp,
        1 => LineDown,
        2 => PageUp,
        3 => PageDown,
        4 => Track(0),
        5 => Top,
        6 => Bottom,
        _ => return None,
    })
}
#[allow(dead_code)]
fn points_text(p: &[Point]) -> Vec<String> {
    p.iter().map(|p| format!("{},{}", p.x, p.y)).collect()
}
#[allow(dead_code)]
fn points_of(l: &[String]) -> Vec<Point> {
    l.iter()
        .filter_map(|s| {
            let (x, y) = s.split_once(',')?;
            Some(Point::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
        })
        .collect()
}
/// `Name=clRed` lines.
fn colors_of(l: &[String]) -> Vec<(String, Color)> {
    l.iter()
        .filter_map(|s| {
            s.split_once('=')
                .and_then(|(n, c)| Some((n.to_string(), Color::from_rfm(c.trim())?)))
        })
        .collect()
}

// The argument types that are not structs.
crate::reflect_args! {
    "()" => () {}
    "String" => String {
        value: Str { get(a) a.clone(); set(a, v) *a = v; }
    }
    "usize" => usize {
        value: Int { get(a) *a; set(a, v) if v >= 0 { *a = v as usize }; }
    }
    "ComponentId" => crate::component::ComponentId {
        id: Ref { get(a) Some(*a); set(a, v) if let Some(v) = v { *a = v }; }
    }
    "WebNavigationArgs" => crate::webview::WebNavigationArgs {
        uri: Str (uri);
        cancel: Bool (cancel);
        is_success: Bool (is_success);
        handled: Bool (handled);
    }
}
#[cfg(feature = "db")]
crate::reflect_args! {
    "FilterRecordArgs" => crate::db::FilterRecordArgs {
        accept: Bool (accept);
    }
    "DataSetErrorArgs" => crate::db::DataSetErrorArgs {
        message: Str (message);
        kind: Int { get(a) a.kind.ord(); }
        action: Int { get(a) a.action.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.action = e }; }
    }
    "UpdateRecordArgs" => crate::db::UpdateRecordArgs {
        kind: Int { get(a) a.kind.ord(); }
        action: Int { get(a) a.action.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.action = e }; }
    }
    "UpdateErrorArgs" => crate::db::UpdateErrorArgs {
        message: Str (message);
        kind: Int { get(a) a.kind.ord(); }
        action: Int { get(a) a.action.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.action = e }; }
    }
    "ReconcileErrorArgs" => crate::db::ReconcileErrorArgs {
        message: Str (message);
        kind: Int { get(a) a.kind.ord(); }
        action: Int { get(a) a.action.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.action = e }; }
    }
    "FieldTextArgs" => crate::db::FieldTextArgs {
        field: Str { get(a) a.field.clone(); }
        value: Str { get(a) a.value.display(); set(a, v) a.value = crate::db::FieldValue::Text(v); }
        text: Str (text);
        display_text: Bool { get(a) a.display_text; }
        handled: Bool (handled);
    }
    "FieldValidateArgs" => crate::db::FieldValidateArgs {
        field: Str { get(a) a.field.clone(); }
        value: Str { get(a) a.value.display(); }
        error: Str { get(a) a.error.clone().unwrap_or_default(); set(a, v) a.error = if v.is_empty() { None } else { Some(v) }; }
    }
}
#[cfg(feature = "cardpanel")]
crate::reflect_args! {
    "CardChangeArgs" => crate::cardpanel::CardChangeArgs {
        prev_card: Ref (prev_card);
        next_card: Ref (next_card);
    }
}
// `richedit::LinkClickArgs`, named apart from `markuplabel::LinkClickArgs`.
crate::reflect_args! {
    "RichEditLinkClickArgs" => crate::richedit::LinkClickArgs {
        url: Str (url);
        handled: Bool (handled);
    }
}
#[cfg(feature = "db")]
crate::reflect_args! {
    "NavigateButton" => crate::db::NavigateButton {
        button: Int { get(a) a.ord(); set(a, v) if let Some(e) = enum_ord(v) { *a = e }; }
    }
}

#[cfg(feature = "db")]
crate::reflect_args! {
    "AbortArgs" => crate::db::AbortArgs {
        abort: Bool (abort);
    }
}
#[cfg(feature = "db-events")]
crate::reflect_args! {
    "EventAlertArgs" => crate::db::events::EventAlertArgs {
        name: Str (name);
        payload: Str (payload);
    }
}
#[cfg(feature = "db-login")]
crate::reflect_args! {
    "LoginArgs" => crate::db::login::LoginArgs {
        user_name: Str (user_name);
        password: Str (password);
        handled: Bool (handled);
    }
}
#[cfg(feature = "db-reconnect")]
crate::reflect_args! {
    "RecoverArgs" => crate::db::reconnect::RecoverArgs {
        message: Str { get(a) a.message.clone(); }
        attempt: Int { get(a) a.attempt as i64; }
        action: Int { get(a) a.action.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.action = e }; }
    }
}
#[cfg(feature = "db-async")]
crate::reflect_args! {
    "ExecuteArgs" => crate::db::async_exec::ExecuteArgs {
        kind: Str (kind);
        data_set: Str (data_set);
        sql: Str (sql);
        rows: Int { get(a) a.rows as i64; }
        elapsed_ms: Int { get(a) a.elapsed_ms as i64; }
    }
    "ExecuteErrorArgs" => crate::db::async_exec::ExecuteErrorArgs {
        kind: Str (kind);
        data_set: Str (data_set);
        sql: Str (sql);
        message: Str (message);
        error_kind: Int { get(a) a.error_kind.ord(); }
        handled: Bool (handled);
    }
}
#[cfg(feature = "dateedit")]
crate::reflect_args! {
    "AcceptDateArgs" => crate::dateedit::AcceptDateArgs {
        date: Str { get(a) a.date.to_string(); }
        accept: Bool (accept);
    }
}
#[cfg(feature = "dateedit")]
crate::reflect_args! {
    "AcceptTimeArgs" => crate::dateedit::AcceptTimeArgs {
        time: Str { get(a) format!("{:02}:{:02}:{:02}", a.time.hour, a.time.minute, a.time.second); }
        accept: Bool (accept);
    }
}
#[cfg(feature = "calcedit")]
crate::reflect_args! {
    "AcceptValueArgs" => crate::calcedit::AcceptValueArgs {
        value: Float (value);
        accept: Bool (accept);
    }
}
crate::reflect_args! {
    "ActionArgs" => crate::actnlist::ActionArgs {
        action: Ref (action);
        handled: Bool (handled);
    }
}
crate::reflect_args! {
    "ActionHintArgs" => crate::actnlist::ActionHintArgs {
        hint: Str (hint);
        can_show: Bool (can_show);
    }
}
#[cfg(feature = "notifications")]
crate::reflect_args! {
    "AlertButtonArgs" => crate::notifier::AlertButtonArgs {
        index: Int (index);
        caption: Str (caption);
    }
}
#[cfg(feature = "buttongroup")]
crate::reflect_args! {
    "ButtonClickedArgs" => crate::buttongroup::ButtonClickedArgs {
        category: Int (category);
        index: Int (index);
    }
}
#[cfg(feature = "buttonpanel")]
crate::reflect_args! {
    "ButtonPanelArgs" => crate::buttonpanel::ButtonPanelArgs {
        button: Int { get(a) a.button.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.button = e }; }
    }
}
crate::reflect_args! {
    "CanCloseArgs" => crate::dialogs::CanCloseArgs {
        can_close: Bool (can_close);
    }
}
crate::reflect_args! {
    "CanResizeArgs" => crate::extctrls::splitter::CanResizeArgs {
        new_size: Int (new_size);
        accept: Bool (accept);
    }
}
#[cfg(feature = "captionpanel")]
crate::reflect_args! {
    "CaptionButtonArgs" => crate::captionpanel::CaptionButtonArgs {
        button: Int { get(a) a.button.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.button = e }; }
        handled: Bool (handled);
    }
}
#[cfg(feature = "fswatch")]
crate::reflect_args! {
    "ChangeNotifyArgs" => crate::extra::changenotify::ChangeNotifyArgs {
        directory: Str (directory);
        action: Int { get(a) a.action.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.action = e }; }
        path: Str (path);
    }
}
#[cfg(feature = "comboex")]
crate::reflect_args! {
    "CheckComboItemArgs" => crate::comboex::CheckComboItemArgs {
        index: Int (index);
    }
}
crate::reflect_args! {
    "CheckItemArgs" => crate::checklst::CheckItemArgs {
        index: Int (index);
    }
}
crate::reflect_args! {
    "CheckboxToggledArgs" => crate::grids::args::CheckboxToggledArgs {
        col: Int (col);
        row: Int (row);
        checked: Bool (checked);
    }
}
crate::reflect_args! {
    "CloseArgs" => crate::messages::CloseArgs {
        action: Int { get(a) a.action.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.action = e }; }
    }
}
crate::reflect_args! {
    "CloseQueryArgs" => crate::messages::CloseQueryArgs {
        can_close: Bool (can_close);
    }
}
#[cfg(feature = "app-services")]
crate::reflect_args! {
    "CmdLineArgs" => crate::extra::instances::CmdLineArgs {
        args: List (args);
    }
}
crate::reflect_args! {
    "ColRowMovedArgs" => crate::grids::args::ColRowMovedArgs {
        is_column: Bool (is_column);
        from: Int (from);
        to: Int (to);
    }
}
#[cfg(feature = "db")]
crate::reflect_args! {
    "ColumnArgs" => crate::db::grid::ColumnArgs {
        column: Int (column);
        field_name: Str (field_name);
    }
}
crate::reflect_args! {
    "ColumnClickArgs" => crate::comctrls::listview::ColumnClickArgs {
        column: Int (column);
    }
}
crate::reflect_args! {
    "CompareCellsArgs" => crate::grids::args::CompareCellsArgs {
        a_col: Int (a_col);
        a_row: Int (a_row);
        b_col: Int (b_col);
        b_row: Int (b_row);
        result: Int (result);
    }
}
#[cfg(feature = "code-editor-core")]
crate::reflect_args! {
    "CompletionRequestArgs" => crate::extra::codeedit::CompletionRequestArgs {
        line: Int { get(a) a.pos.line; }
        col: Int { get(a) a.pos.col; }
        trigger: Str { get(a) a.trigger.map(String::from).unwrap_or_default(); }
        manual: Bool (manual);
    }
}
crate::reflect_args! {
    "ContextPopupArgs" => crate::controls::ContextPopupArgs {
        mouse_pos: Point (mouse_pos);
        handled: Bool (handled);
    }
}
#[cfg(feature = "controllist")]
crate::reflect_args! {
    "ControlListItemArgs" => crate::controllist::ControlListItemArgs {
        index: Int (index);
        rect: Rect (rect);
        state: Int { get(a) draw_state_bits(&a.state); }
        selected: Bool { get(a) a.state.selected; }
    }
}
crate::reflect_args! {
    "CustomValidateArgs" => crate::extra::validators::CustomValidateArgs {
        value: Str { get(a) a.value.to_text(); set(a, v) a.value = crate::reflect::Value::Str(v); }
        valid: Bool (valid);
    }
}
crate::reflect_args! {
    "DragDropArgs" => crate::dragdrop::DragDropArgs {
        source: Ref (source);
        x: Int (x);
        y: Int (y);
    }
}
crate::reflect_args! {
    "DragOverArgs" => crate::dragdrop::DragOverArgs {
        source: Ref (source);
        x: Int (x);
        y: Int (y);
        state: Int { get(a) a.state.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.state = e }; }
        accept: Bool (accept);
    }
}
crate::reflect_args! {
    "DrawCellArgs" => crate::ownerdraw::DrawCellArgs {
        col: Int (col);
        row: Int (row);
        rect: Rect (rect);
        state: Int { get(a) draw_state_bits(&a.state); }
        selected: Bool { get(a) a.state.selected; }
        handled: Bool (handled);
    }
}
#[cfg(feature = "db")]
crate::reflect_args! {
    "DrawColumnCellArgs" => crate::db::grid::DrawColumnCellArgs {
        rect: Rect (rect);
        column: Int (column);
        record: Int (record);
        field_name: Str (field_name);
        value: Str { get(a) a.value.display(); }
        text: Str (text);
        alignment: Int { get(a) a.alignment.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.alignment = e }; }
        font_name: Str { get(a) a.font.name.clone(); }
        font_size: Int { get(a) a.font.size; }
        state: Int { get(a) draw_state_bits(&a.state); }
        selected: Bool { get(a) a.state.selected; }
        handled: Bool (handled);
    }
}
crate::reflect_args! {
    "DrawItemArgs" => crate::ownerdraw::DrawItemArgs {
        index: Int (index);
        rect: Rect (rect);
        state: Int { get(a) draw_state_bits(&a.state); }
        selected: Bool { get(a) a.state.selected; }
        handled: Bool (handled);
    }
}
crate::reflect_args! {
    "DropFilesArgs" => crate::appevents::DropFilesArgs {
        files: List (files);
        pos: Point (pos);
        form: Ref (form);
    }
}
crate::reflect_args! {
    "EndDragArgs" => crate::dragdrop::EndDragArgs {
        target: Ref (target);
        x: Int (x);
        y: Int (y);
    }
}
crate::reflect_args! {
    "ExceptionArgs" => crate::app::ExceptionArgs {
        message: Str (message);
    }
}
#[cfg(feature = "filteredit")]
crate::reflect_args! {
    "FilterItemArgs" => crate::filteredit::FilterItemArgs {
        index: Int (index);
        text: Str (text);
        accept: Bool (accept);
    }
}
#[cfg(feature = "app-services")]
crate::reflect_args! {
    "FoundArgs" => crate::extra::searchfiles::FoundArgs {
        path: Str (path);
        abort: Bool (abort);
    }
}
crate::reflect_args! {
    "GetColorsArgs" => crate::colorbox::GetColorsArgs {
        items: List { get(a) a.items.iter().map(|(n, c)| format!("{n}={}", c.to_rfm())).collect::<Vec<String>>(); set(a, v) a.items = colors_of(&v); }
    }
}
crate::reflect_args! {
    "GetEditMaskArgs" => crate::grids::args::GetEditMaskArgs {
        col: Int (col);
        row: Int (row);
        value: Str (value);
    }
}
crate::reflect_args! {
    "GetEditTextArgs" => crate::grids::args::GetEditTextArgs {
        col: Int (col);
        row: Int (row);
        value: Str (value);
    }
}
crate::reflect_args! {
    "GetPickListArgs" => crate::valedit::GetPickListArgs {
        key: Str (key);
        values: List (values);
    }
}
crate::reflect_args! {
    "GridCellArgs" => crate::grids::args::GridCellArgs {
        col: Int (col);
        row: Int (row);
    }
}
crate::reflect_args! {
    "HeaderClickArgs" => crate::grids::args::HeaderClickArgs {
        is_column: Bool (is_column);
        index: Int (index);
    }
}
crate::reflect_args! {
    "HeaderSectionArgs" => crate::headerctrl::HeaderSectionArgs {
        section: Int (section);
        width: Int (width);
    }
}
crate::reflect_args! {
    "HeaderSectionDragArgs" => crate::headerctrl::HeaderSectionDragArgs {
        from: Int (from);
        to: Int (to);
        allow: Bool (allow);
    }
}
crate::reflect_args! {
    "HelpArgs" => crate::appevents::HelpArgs {
        help_type: Int { get(a) a.help_type.map_or(-1, |e| e.ord() as i64); set(a, v) a.help_type = enum_ord(v); }
        context: Int (context);
        keyword: Str (keyword);
        control: Ref (control);
        handled: Bool (handled);
    }
}
crate::reflect_args! {
    "IdleArgs" => crate::app::IdleArgs {
        done: Bool (done);
    }
}
crate::reflect_args! {
    "ItemClickArgs" => crate::extctrls::radiogroup::ItemClickArgs {
        index: Int (index);
    }
}
crate::reflect_args! {
    "KeyArgs" => crate::messages::KeyArgs {
        key: Int { get(a) a.key.map_or(0, |k| k.0 as i64); set(a, v) a.key = if v == 0 { None } else { Some(VirtualKey(v as u16)) }; }
        shift: Int { get(a) shift_bits(&a.shift); set(a, v) a.shift = shift_from(v); }
    }
}
crate::reflect_args! {
    "KeyPressArgs" => crate::messages::KeyPressArgs {
        ch: Int { get(a) a.ch.map_or(0, |c| c as i64); set(a, v) a.ch = if v == 0 { None } else { char::from_u32(v as u32) }; }
        text: Str { get(a) a.ch.map(String::from).unwrap_or_default(); set(a, v) a.ch = v.chars().next(); }
    }
}
#[cfg(feature = "markuplabel")]
crate::reflect_args! {
    "LinkClickArgs" => crate::markuplabel::LinkClickArgs {
        link: Str (link);
        index: Int (index);
    }
}
crate::reflect_args! {
    "ListDataArgs" => crate::stdctrls::listbox::ListDataArgs {
        index: Int (index);
        text: Str (text);
    }
}
crate::reflect_args! {
    "ListItemArgs" => crate::comctrls::listview::ListItemArgs {
        index: Int (index);
    }
}
crate::reflect_args! {
    "ListViewChangingArgs" => crate::comctrls::listview::ListViewChangingArgs {
        index: Int (index);
        allow: Bool (allow);
    }
}
crate::reflect_args! {
    "ListViewCompareArgs" => crate::comctrls::listview::ListViewCompareArgs {
        caption1: Str { get(a) a.item1.caption.clone(); }
        data1: Int { get(a) a.item1.data; }
        caption2: Str { get(a) a.item2.caption.clone(); }
        data2: Int { get(a) a.item2.data; }
        compare: Int (compare);
    }
}
crate::reflect_args! {
    "ListViewDataArgs" => crate::comctrls::listview::ListViewDataArgs {
        index: Int (index);
        caption: Str { get(a) a.item.caption.clone(); set(a, v) a.item.caption = v; }
        sub_items: List { get(a) a.item.sub_items.clone(); set(a, v) a.item.sub_items = v; }
        image_index: Int { get(a) a.item.image_index; set(a, v) a.item.image_index = v as i32; }
        checked: Bool { get(a) a.item.checked; set(a, v) a.item.checked = v; }
        data: Int { get(a) a.item.data; set(a, v) a.item.data = v as u64; }
    }
}
crate::reflect_args! {
    "ListViewDataFindArgs" => crate::comctrls::listview::ListViewDataFindArgs {
        find: Str (find);
        start: Int (start);
        partial: Bool (partial);
        wrap: Bool (wrap);
        index: Int (index);
    }
}
crate::reflect_args! {
    "ListViewDataHintArgs" => crate::comctrls::listview::ListViewDataHintArgs {
        start: Int (start);
        end: Int (end);
    }
}
crate::reflect_args! {
    "ListViewEditedArgs" => crate::comctrls::listview::ListViewEditedArgs {
        index: Int (index);
        text: Str (text);
        accept: Bool (accept);
    }
}
crate::reflect_args! {
    "ListViewEditingArgs" => crate::comctrls::listview::ListViewEditingArgs {
        index: Int (index);
        allow: Bool (allow);
    }
}
crate::reflect_args! {
    "ListViewInfoTipArgs" => crate::comctrls::listview::ListViewInfoTipArgs {
        index: Int (index);
        tip: Str (tip);
    }
}
#[cfg(feature = "ext-dialogs")]
crate::reflect_args! {
    "LoginCheckArgs" => crate::extra::logindialog::LoginCheckArgs {
        user_name: Str (user_name);
        password: Str (password);
        valid: Bool (valid);
    }
}
crate::reflect_args! {
    "MeasureItemArgs" => crate::ownerdraw::MeasureItemArgs {
        index: Int (index);
        width: Int (width);
        height: Int (height);
    }
}
crate::reflect_args! {
    "MouseArgs" => crate::messages::MouseArgs {
        button: Int { get(a) a.button.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.button = e }; }
        shift: Int { get(a) shift_bits(&a.shift); set(a, v) a.shift = shift_from(v); }
        x: Int (x);
        y: Int (y);
    }
}
crate::reflect_args! {
    "MouseMoveArgs" => crate::messages::MouseMoveArgs {
        shift: Int { get(a) shift_bits(&a.shift); set(a, v) a.shift = shift_from(v); }
        x: Int (x);
        y: Int (y);
    }
}
crate::reflect_args! {
    "MouseWheelArgs" => crate::messages::MouseWheelArgs {
        shift: Int { get(a) shift_bits(&a.shift); set(a, v) a.shift = shift_from(v); }
        delta: Int (delta);
        pos: Point (pos);
        handled: Bool (handled);
    }
}
#[cfg(feature = "db")]
crate::reflect_args! {
    "NavigateClickArgs" => crate::db::navigator::NavigateClickArgs {
        button: Int { get(a) a.button.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.button = e }; }
        abort: Bool (abort);
    }
}
crate::reflect_args! {
    "NodeImageArgs" => crate::comctrls::treeview::NodeImageArgs {
        node: Int (node);
        image_index: Int (image_index);
    }
}
crate::reflect_args! {
    "PaintArgs" => crate::ownerdraw::PaintArgs {
        rect: Rect (rect);
        font_name: Str { get(a) a.font.name.clone(); }
        font_size: Int { get(a) a.font.size; }
        color: Color (color);
        enabled: Bool (enabled);
        focused: Bool (focused);
    }
}
crate::reflect_args! {
    "PanelClickArgs" => crate::comctrls::statusbar::PanelClickArgs {
        index: Int (index);
    }
}
crate::reflect_args! {
    "PrepareCanvasArgs" => crate::grids::args::PrepareCanvasArgs {
        col: Int (col);
        row: Int (row);
        rect: Rect (rect);
        state: Int { get(a) draw_state_bits(&a.state); }
        selected: Bool { get(a) a.state.selected; }
        color: Color (color);
        font_name: Str { get(a) a.font.name.clone(); set(a, v) a.font.name = v; }
        font_size: Int { get(a) a.font.size; set(a, v) a.font.size = v as i32; }
        font_style: Str { get(a) crate::reflect::Value::Set(a.font.style.idents()).to_text(); set(a, v) if let Some(s) = crate::reflect::Value::Str(v).as_set() { a.font.style = s }; }
        text_color: Color (text_color);
    }
}
#[cfg(feature = "process")]
crate::reflect_args! {
    "ProcessDataArgs" => crate::extra::process::ProcessDataArgs {
        data: Str (data);
        stderr: Bool (stderr);
    }
}
#[cfg(feature = "ext-dialogs")]
crate::reflect_args! {
    "ProgressArgs" => crate::extra::progressdlg::ProgressArgs {
        position: Int (position);
        continue_: Bool (continue_);
    }
}
crate::reflect_args! {
    "QueryEndSessionArgs" => crate::appevents::QueryEndSessionArgs {
        can_end: Bool (can_end);
    }
}
#[cfg(feature = "app-services")]
crate::reflect_args! {
    "RecentFileArgs" => crate::extra::mru::RecentFileArgs {
        file_name: Str (file_name);
    }
}
crate::reflect_args! {
    "ScriptResultArgs" => crate::webview::ScriptResultArgs {
        result: Str (result);
        succeeded: Bool (succeeded);
    }
}
crate::reflect_args! {
    "ScrollEventArgs" => crate::stdctrls::scrollbar::ScrollEventArgs {
        code: Int { get(a) scroll_code_ord(a.code); set(a, v) if let Some(c) = scroll_code_of(v) { a.code = c }; }
        position: Int (position);
    }
}
crate::reflect_args! {
    "SelectCellArgs" => crate::grids::args::SelectCellArgs {
        col: Int (col);
        row: Int (row);
        can_select: Bool (can_select);
    }
}
crate::reflect_args! {
    "SetEditTextArgs" => crate::grids::args::SetEditTextArgs {
        col: Int (col);
        row: Int (row);
        value: Str (value);
    }
}
crate::reflect_args! {
    "SettingChangeArgs" => crate::appevents::SettingChangeArgs {
        section: Str (section);
        dark_mode: Bool (dark_mode);
    }
}
crate::reflect_args! {
    "ShapePointsArgs" => crate::extctrls::shape::ShapePointsArgs {
        rect: Rect (rect);
        points: List { get(a) points_text(&a.points); set(a, v) a.points = points_of(&v); }
    }
}
crate::reflect_args! {
    "ShortCutArgs" => crate::appevents::ShortCutArgs {
        key: Int { get(a) a.key.0 as i64; set(a, v) a.key = VirtualKey(v as u16); }
        shift: Int { get(a) shift_bits(&a.shift); set(a, v) a.shift = shift_from(v); }
        handled: Bool (handled);
    }
}
crate::reflect_args! {
    "ShowHintArgs" => crate::appevents::ShowHintArgs {
        hint_str: Str (hint_str);
        can_show: Bool (can_show);
        hint_pos: Point { get(a) a.info.hint_pos; set(a, v) a.info.hint_pos = v; }
        hint_control: Ref { get(a) a.info.hint_control; }
    }
}
#[cfg(feature = "code-editor-core")]
crate::reflect_args! {
    "SignatureRequestArgs" => crate::extra::codeedit::SignatureRequestArgs {
        line: Int { get(a) a.pos.line; }
        col: Int { get(a) a.pos.col; }
        trigger: Str { get(a) a.trigger.map(String::from).unwrap_or_default(); }
        retrigger: Bool (retrigger);
    }
}
#[cfg(feature = "splitview")]
crate::reflect_args! {
    "SplitViewArgs" => crate::splitview::SplitViewArgs {
        allow: Bool (allow);
    }
}
crate::reflect_args! {
    "StartDragArgs" => crate::dragdrop::StartDragArgs {
        dragging: Bool { get(a) a.drag_object.is_some(); }
    }
}
crate::reflect_args! {
    "StorageErrorArgs" => crate::extra::appstorage::StorageErrorArgs {
        message: Str (message);
    }
}
#[cfg(feature = "tabbar")]
crate::reflect_args! {
    "TabBarArgs" => crate::tabbar::TabBarArgs {
        index: Int (index);
        allow: Bool (allow);
    }
}
crate::reflect_args! {
    "TabChangingArgs" => crate::comctrls::pages::TabChangingArgs {
        new_page: Ref (new_page);
        allow: Bool (allow);
    }
}
crate::reflect_args! {
    "TabCloseArgs" => crate::comctrls::pages::TabCloseArgs {
        page: Ref (page);
        allow: Bool (allow);
    }
}
/// Begin 0, Move 1, Drop 2, Cancel 3.
fn tab_drag_phase(v: i64) -> crate::comctrls::pages::TabDragPhase {
    use crate::comctrls::pages::TabDragPhase::*;
    match v {
        0 => Begin,
        1 => Move,
        2 => Drop,
        _ => Cancel,
    }
}
crate::reflect_args! {
    "TabDragArgs" => crate::comctrls::pages::TabDragArgs {
        phase: Int { get(a) a.phase as i64; set(a, v) a.phase = tab_drag_phase(v); }
        page: Ref (page);
        pos: Point (pos);
        allow: Bool (allow);
    }
}
crate::reflect_args! {
    "TabImageArgs" => crate::comctrls::pages::TabImageArgs {
        tab_index: Int (tab_index);
        image_index: Int (image_index);
    }
}
crate::reflect_args! {
    "TabIndexChangingArgs" => crate::comctrls::pages::TabIndexChangingArgs {
        new_index: Int (new_index);
        allow: Bool (allow);
    }
}
crate::reflect_args! {
    "TabMovedArgs" => crate::comctrls::pages::TabMovedArgs {
        from_index: Int (from_index);
        to_index: Int (to_index);
    }
}
crate::reflect_args! {
    "TaskDialogButtonArgs" => crate::extdlgs::TaskDialogButtonArgs {
        modal_result: Int (modal_result);
        can_close: Bool (can_close);
    }
}
crate::reflect_args! {
    "TaskDialogTimerArgs" => crate::extdlgs::TaskDialogTimerArgs {
        tick_count: Int (tick_count);
        reset: Bool (reset);
    }
}
#[cfg(feature = "code-editor-core")]
crate::reflect_args! {
    "TextPos" => crate::extra::codeedit::TextPos {
        line: Int (line);
        col: Int (col);
    }
}
crate::reflect_args! {
    "ThreadArgs" => crate::extra::thread::ThreadArgs {
        thread_id: Int (thread_id);
    }
}
crate::reflect_args! {
    "ThreadExceptionArgs" => crate::extra::thread::ThreadExceptionArgs {
        thread_id: Int (thread_id);
        message: Str (message);
    }
}
crate::reflect_args! {
    "TreeChangingArgs" => crate::comctrls::treeview::TreeChangingArgs {
        node: Int (node);
        allow: Bool (allow);
    }
}
crate::reflect_args! {
    "TreeCheckArgs" => crate::comctrls::treeview::TreeCheckArgs {
        node: Int (node);
        state: Int { get(a) a.state.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.state = e }; }
    }
}
crate::reflect_args! {
    "TreeCompareArgs" => crate::comctrls::treeview::TreeCompareArgs {
        node1: Int (node1);
        node2: Int (node2);
        compare: Int (compare);
    }
}
crate::reflect_args! {
    "TreeEditedArgs" => crate::comctrls::treeview::TreeEditedArgs {
        node: Int (node);
        text: Str (text);
    }
}
crate::reflect_args! {
    "TreeEditingArgs" => crate::comctrls::treeview::TreeEditingArgs {
        node: Int (node);
        allow: Bool (allow);
    }
}
crate::reflect_args! {
    "TreeExpandArgs" => crate::comctrls::treeview::TreeExpandArgs {
        node: Int (node);
        allow: Bool (allow);
    }
}
crate::reflect_args! {
    "TreeNodeArgs" => crate::comctrls::treeview::TreeNodeArgs {
        node: Int (node);
    }
}
crate::reflect_args! {
    "UpDownChangingArgs" => crate::comctrls::trackbar::UpDownChangingArgs {
        new_position: Int (new_position);
        allow: Bool (allow);
    }
}
crate::reflect_args! {
    "UpDownClickArgs" => crate::comctrls::trackbar::UpDownClickArgs {
        button: Int { get(a) (a.button == UpDownButton::Prev) as i64; set(a, v) a.button = if v == 0 { UpDownButton::Next } else { UpDownButton::Prev }; }
    }
}
crate::reflect_args! {
    "ValidateArgs" => crate::valedit::ValidateArgs {
        row: Int (row);
        key: Str (key);
        value: Str (value);
        valid: Bool (valid);
    }
}
crate::reflect_args! {
    "ValidateEntryArgs" => crate::grids::args::ValidateEntryArgs {
        col: Int (col);
        row: Int (row);
        old_value: Str (old_value);
        new_value: Str (new_value);
        valid: Bool (valid);
    }
}
crate::reflect_args! {
    "ValidateFailArgs" => crate::extra::validators::ValidateFailArgs {
        validator: Ref (validator);
        continue_: Bool (continue_);
    }
}
crate::reflect_args! {
    "WebMessageArgs" => crate::webview::WebMessageArgs {
        message: Str (message);
    }
}
#[cfg(feature = "wizard")]
crate::reflect_args! {
    "WizardButtonArgs" => crate::wizard::WizardButtonArgs {
        allow: Bool (allow);
    }
}
#[cfg(feature = "wizard")]
crate::reflect_args! {
    "WizardChangingArgs" => crate::wizard::WizardChangingArgs {
        current: Ref (current);
        new_page: Ref (new_page);
        allow: Bool (allow);
    }
}

// Argument types of the later widgets and services (read-only fields unless
// the handler may change them).
#[cfg(feature = "avatar")]
crate::reflect_args! {
    "AvatarClickArgs" => crate::avatar::AvatarClickArgs {
        index: Int (index);
    }
}
#[cfg(feature = "breadcrumb")]
crate::reflect_args! {
    "BreadcrumbClickArgs" => crate::breadcrumb::BreadcrumbClickArgs {
        index: Int (index);
    }
}
#[cfg(feature = "chip")]
crate::reflect_args! {
    "ChipClickArgs" => crate::chip::ChipClickArgs {
        index: Int (index);
    }
}
#[cfg(feature = "chip")]
crate::reflect_args! {
    "ChipCloseArgs" => crate::chip::ChipCloseArgs {
        index: Int (index);
        allow: Bool (allow);
    }
}
#[cfg(feature = "stepper")]
crate::reflect_args! {
    "StepClickArgs" => crate::stepper::StepClickArgs {
        index: Int (index);
        allow: Bool (allow);
    }
}
#[cfg(feature = "gantt")]
crate::reflect_args! {
    "GanttTaskArgs" => crate::dashboard::gantt::GanttTaskArgs {
        index: Int (index);
    }
}
#[cfg(feature = "gantt")]
crate::reflect_args! {
    "GanttTaskChangeArgs" => crate::dashboard::gantt::GanttTaskChangeArgs {
        index: Int (index);
        start: Str { get(a) a.start.to_string(); }
        finish: Str { get(a) a.finish.to_string(); }
        allow: Bool (allow);
    }
}
#[cfg(feature = "heatmap")]
crate::reflect_args! {
    "HeatMapCellArgs" => crate::dashboard::heatmap::HeatMapCellArgs {
        row: Int (row);
        col: Int (col);
        value: Float (value);
    }
}
#[cfg(feature = "flame-graph")]
crate::reflect_args! {
    "FlameFrameArgs" => crate::dashboard::flamegraph::FlameFrameArgs {
        id: Int (id);
        name: Str (name);
        total: Float (total);
        self_value: Float (self_value);
        percent: Float (percent);
        tag: Int (tag);
    }
}
#[cfg(feature = "dock-host")]
crate::reflect_args! {
    "PaneArgs" => crate::dockhost::PaneArgs {
        name: Str (name);
        sheet: Ref { get(a) Some(a.sheet); }
        allow: Bool (allow);
    }
}
#[cfg(all(feature = "db", feature = "db-batchmove"))]
crate::reflect_args! {
    "BatchMoveProgressArgs" => crate::db::batchmove::BatchMoveProgressArgs {
        read: Int (read);
        written: Int (written);
        errors: Int (errors);
        total: Int (total);
        abort: Bool (abort);
    }
}
#[cfg(all(feature = "db", feature = "db-batchmove"))]
crate::reflect_args! {
    "BatchMoveErrorArgs" => crate::db::batchmove::BatchMoveErrorArgs {
        record: Int (record);
        message: Str (message);
        skip: Bool (skip);
    }
}
#[cfg(feature = "binding")]
crate::reflect_args! {
    "BindingCompleteArgs" => crate::binding::BindingCompleteArgs {
        to_source: Bool (to_source);
        error: Str { get(a) a.error.clone().unwrap_or_default(); }
    }
}
#[cfg(feature = "binding")]
crate::reflect_args! {
    "ConvertArgs" => crate::binding::ConvertArgs {
        value: Str { get(a) a.value.to_text(); set(a, v) a.value = crate::reflect::Value::Str(v); }
    }
}
#[cfg(feature = "grid-extras")]
crate::reflect_args! {
    "CellTextArgs" => crate::grids::CellTextArgs {
        col: Int (col);
        row: Int (row);
        value: Str (value);
        text: Str (text);
    }
}
#[cfg(feature = "grid-extras")]
crate::reflect_args! {
    "CellParseArgs" => crate::grids::CellParseArgs {
        col: Int (col);
        row: Int (row);
        value: Str (value);
        text: Str (text);
    }
}
#[cfg(feature = "code-editor-core")]
crate::reflect_args! {
    "CharTypedArgs" => crate::extra::codeedit::CharTypedArgs {
        ch: Str { get(a) a.ch.to_string(); }
        line: Int { get(a) a.pos.line; }
        col: Int { get(a) a.pos.col; }
    }
}
#[cfg(feature = "code-editor-core")]
crate::reflect_args! {
    "TextRange" => crate::extra::codeedit::TextRange {
        start_line: Int { get(a) a.start.line; }
        start_col: Int { get(a) a.start.col; }
        end_line: Int { get(a) a.end.line; }
        end_col: Int { get(a) a.end.col; }
    }
}
#[cfg(feature = "code-editor-core")]
crate::reflect_args! {
    "GutterClickArgs" => crate::extra::codeedit::GutterClickArgs {
        line: Int (line);
        button: Int { get(a) a.button.ord(); }
        area: Int { get(a) a.area as i64; }
        shift: Int { get(a) shift_bits(&a.shift); }
        marks: List { get(a) a.marks.iter().map(|(l, t)| format!("{l}={t}")).collect::<Vec<String>>(); }
        handled: Bool (handled);
    }
}
#[cfg(feature = "code-editor-core")]
crate::reflect_args! {
    "GutterDragArgs" => crate::extra::codeedit::GutterDragArgs {
        layer: Str (layer);
        tag: Int (tag);
        from: Int (from);
        to: Int (to);
    }
}
#[cfg(feature = "code-editor-core")]
crate::reflect_args! {
    "GhostClickArgs" => crate::extra::codeedit::GhostClickArgs {
        line: Int (line);
        text: Str (text);
    }
}
#[cfg(feature = "code-editor-core")]
crate::reflect_args! {
    "VirtualLineClickArgs" => crate::extra::codeedit::VirtualLineClickArgs {
        line: Int (line);
        layer: Str (layer);
        tag: Int (tag);
        text: Str (text);
        button: Int { get(a) a.button.ord(); }
        part: Int { get(a) a.part; }
    }
}
#[cfg(feature = "code-editor-core")]
crate::reflect_args! {
    "KeyCommandArgs" => crate::extra::codeedit::KeyCommandArgs {
        command: Str (command);
        handled: Bool (handled);
    }
}
#[cfg(feature = "code-editor-core")]
crate::reflect_args! {
    "MarkdownButtonArgs" => crate::extra::markdownview::ButtonArgs {
        action: Int { get(a) a.action as i64; }
        item: Int { get(a) a.item; }
        block: Int { get(a) a.block; }
        code: Str { get(a) a.code.clone(); }
        lang: Str { get(a) a.lang.clone(); }
        path: Str { get(a) a.path.clone().unwrap_or_default(); }
    }
}
#[cfg(feature = "code-editor-core")]
crate::reflect_args! {
    "MarkdownRowArgs" => crate::extra::markdownview::RowArgs {
        item: Int { get(a) a.item; }
        tag: Int { get(a) a.tag; }
    }
}
#[cfg(feature = "undo")]
crate::reflect_args! {
    "CleanChangedArgs" => crate::undo::CleanChangedArgs {
        clean: Bool (clean);
    }
}
crate::reflect_args! {
    "ConfigurationArgs" => crate::layout::services::ConfigurationArgs {
        width: Int { get(a) a.config.size.cx; }
        height: Int { get(a) a.config.size.cy; }
        size_class_w: Int { get(a) a.config.size_class_w.ord(); }
        size_class_h: Int { get(a) a.config.size_class_h.ord(); }
        orientation: Int { get(a) a.config.orientation.ord(); }
        dark_mode: Bool { get(a) a.config.dark_mode; }
        changed: Int { get(a) a.changed.0; }
    }
}
#[cfg(feature = "validation")]
crate::reflect_args! {
    "ErrorClickArgs" => crate::validation::ErrorClickArgs {
        control: Ref (control);
        message: Str (message);
        handled: Bool (handled);
    }
}
#[cfg(feature = "help-provider")]
crate::reflect_args! {
    "HelpRequestedArgs" => crate::helpprovider::HelpRequestedArgs {
        control: Ref (control);
        help_string: Str (help_string);
        help_keyword: Str (help_keyword);
        topic: Str (topic);
        handled: Bool (handled);
    }
}
#[cfg(feature = "log-view")]
crate::reflect_args! {
    "LogFilterArgs" => crate::logview::LogFilterArgs {
        level: Int { get(a) a.level.ord(); }
        source: Str (source);
        message: Str (message);
        accept: Bool (accept);
    }
}
#[cfg(feature = "log-view")]
crate::reflect_args! {
    "LogRecordArgs" => crate::logview::LogRecordArgs {
        row: Int (row);
        seq: Int (seq);
        level: Int { get(a) a.level.ord(); }
        source: Str (source);
        message: Str (message);
    }
}
#[cfg(feature = "media-player")]
crate::reflect_args! {
    "MediaErrorArgs" => crate::media::MediaErrorArgs {
        message: Str (message);
    }
}
#[cfg(feature = "command-palette")]
crate::reflect_args! {
    "PaletteExecuteArgs" => crate::cmdpalette::PaletteExecuteArgs {
        index: Int (index);
        tag: Int (tag);
        caption: Str (caption);
    }
}
#[cfg(feature = "print-document")]
crate::reflect_args! {
    "PrintEventArgs" => crate::printdoc::PrintEventArgs {
        cancel: Bool (cancel);
        page_count: Int (page_count);
        preview: Bool (preview);
    }
}
#[cfg(feature = "print-document")]
crate::reflect_args! {
    "QueryPageSettingsArgs" => crate::printdoc::QueryPageSettingsArgs {
        page: Int (page);
        paper: Int { get(a) a.settings.paper.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.settings.paper = e }; }
        orientation: Int { get(a) a.settings.orientation.ord(); set(a, v) if let Some(e) = enum_ord(v) { a.settings.orientation = e }; }
        margin_left: Int { get(a) a.settings.margins.left; set(a, v) a.settings.margins.left = v as i32; }
        margin_top: Int { get(a) a.settings.margins.top; set(a, v) a.settings.margins.top = v as i32; }
        margin_right: Int { get(a) a.settings.margins.right; set(a, v) a.settings.margins.right = v as i32; }
        margin_bottom: Int { get(a) a.settings.margins.bottom; set(a, v) a.settings.margins.bottom = v as i32; }
        cancel: Bool (cancel);
    }
}
#[cfg(feature = "print-document")]
crate::reflect_args! {
    "PrintPageArgs" => crate::printdoc::PrintPageArgs {
        page: Int (page);
        page_bounds: Rect (page_bounds);
        margin_bounds: Rect (margin_bounds);
        margin_left: Int { get(a) a.margins.left; }
        margin_top: Int { get(a) a.margins.top; }
        margin_right: Int { get(a) a.margins.right; }
        margin_bottom: Int { get(a) a.margins.bottom; }
        has_more_pages: Bool (has_more_pages);
        cancel: Bool (cancel);
    }
}
#[cfg(feature = "property-grid")]
crate::reflect_args! {
    "PropertyValueChangedArgs" => crate::propgrid::PropertyValueChangedArgs {
        property: Str (property);
        old_value: Str { get(a) a.old_value.to_text(); }
        new_value: Str { get(a) a.new_value.to_text(); }
    }
}
#[cfg(feature = "app-lifecycle")]
crate::reflect_args! {
    "RestartingArgs" => crate::lifecycle::RestartingArgs {
        args: List (args);
        can_restart: Bool (can_restart);
    }
}
#[cfg(feature = "settings")]
crate::reflect_args! {
    "SettingChangedArgs" => crate::settings::SettingChangedArgs {
        name: Str (name);
    }
}
#[cfg(feature = "settings")]
crate::reflect_args! {
    "SettingsUpgradeArgs" => crate::settings::SettingsUpgradeArgs {
        from: Str { get(a) a.from.clone(); }
        to: Str { get(a) a.to.clone(); }
    }
}
#[cfg(feature = "settings")]
crate::reflect_args! {
    "SettingsErrorArgs" => crate::settings::SettingsErrorArgs {
        message: Str (message);
    }
}
crate::reflect_args! {
    "TabClickArgs" => crate::comctrls::pages::TabClickArgs {
        page: Ref (page);
    }
}
crate::reflect_args! {
    "TabListArgs" => crate::comctrls::pages::TabListArgs {
        pos: Point (pos);
        handled: Bool (handled);
    }
}
crate::reflect_args! {
    "TreeItemDragArgs" => crate::comctrls::treeview::TreeItemDragArgs {
        phase: Int { get(a) a.phase as i64; set(a, v) a.phase = tab_drag_phase(v); }
        node: Int (node);
        pos: Point (pos);
        allow: Bool (allow);
    }
}
#[cfg(feature = "terminal")]
crate::reflect_args! {
    "TerminalLinkArgs" => crate::extra::terminal::TerminalLinkArgs {
        target: Str { get(a) a.link.target.clone(); }
        line: Int { get(a) a.link.line; }
        col: Int { get(a) a.link.col; }
        url: Bool { get(a) a.link.url; }
        cwd: Str { get(a) a.cwd.clone().unwrap_or_default(); }
    }
}
#[cfg(feature = "native-notifications")]
crate::reflect_args! {
    "ToastActivatedArgs" => crate::toast::ToastActivatedArgs {
        button: Int (button);
        caption: Str (caption);
    }
}
#[cfg(feature = "native-notifications")]
crate::reflect_args! {
    "ToastDismissedArgs" => crate::toast::ToastDismissedArgs {
        reason: Int { get(a) a.reason.ord(); }
    }
}
#[cfg(feature = "native-notifications")]
crate::reflect_args! {
    "ToastFailedArgs" => crate::toast::ToastFailedArgs {
        message: Str (message);
    }
}
crate::reflect_args! {
    "ValidatingArgs" => crate::ctlext::ValidatingArgs {
        cancel: Bool (cancel);
        message: Str (message);
    }
}

/// Every argument type above, by name with its fields.
pub(super) fn all() -> Vec<(&'static str, &'static [(&'static str, ArgKind)])> {
    #[allow(unused_mut)]
    let mut v: Vec<(&'static str, &'static [(&'static str, ArgKind)])> = vec![
        (<() as ArgsType>::NAME, <() as ArgsType>::FIELDS),
        (<String as ArgsType>::NAME, <String as ArgsType>::FIELDS),
        (<usize as ArgsType>::NAME, <usize as ArgsType>::FIELDS),
        (
            <crate::component::ComponentId as ArgsType>::NAME,
            <crate::component::ComponentId as ArgsType>::FIELDS,
        ),
        (
            <crate::webview::WebNavigationArgs as ArgsType>::NAME,
            <crate::webview::WebNavigationArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::actnlist::ActionArgs as ArgsType>::NAME,
            <crate::actnlist::ActionArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::actnlist::ActionHintArgs as ArgsType>::NAME,
            <crate::actnlist::ActionHintArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::dialogs::CanCloseArgs as ArgsType>::NAME,
            <crate::dialogs::CanCloseArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::extctrls::splitter::CanResizeArgs as ArgsType>::NAME,
            <crate::extctrls::splitter::CanResizeArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::checklst::CheckItemArgs as ArgsType>::NAME,
            <crate::checklst::CheckItemArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::grids::args::CheckboxToggledArgs as ArgsType>::NAME,
            <crate::grids::args::CheckboxToggledArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::messages::CloseArgs as ArgsType>::NAME,
            <crate::messages::CloseArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::messages::CloseQueryArgs as ArgsType>::NAME,
            <crate::messages::CloseQueryArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::grids::args::ColRowMovedArgs as ArgsType>::NAME,
            <crate::grids::args::ColRowMovedArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::listview::ColumnClickArgs as ArgsType>::NAME,
            <crate::comctrls::listview::ColumnClickArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::grids::args::CompareCellsArgs as ArgsType>::NAME,
            <crate::grids::args::CompareCellsArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::controls::ContextPopupArgs as ArgsType>::NAME,
            <crate::controls::ContextPopupArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::extra::validators::CustomValidateArgs as ArgsType>::NAME,
            <crate::extra::validators::CustomValidateArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::dragdrop::DragDropArgs as ArgsType>::NAME,
            <crate::dragdrop::DragDropArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::dragdrop::DragOverArgs as ArgsType>::NAME,
            <crate::dragdrop::DragOverArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::ownerdraw::DrawCellArgs as ArgsType>::NAME,
            <crate::ownerdraw::DrawCellArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::ownerdraw::DrawItemArgs as ArgsType>::NAME,
            <crate::ownerdraw::DrawItemArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::appevents::DropFilesArgs as ArgsType>::NAME,
            <crate::appevents::DropFilesArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::dragdrop::EndDragArgs as ArgsType>::NAME,
            <crate::dragdrop::EndDragArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::app::ExceptionArgs as ArgsType>::NAME,
            <crate::app::ExceptionArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::colorbox::GetColorsArgs as ArgsType>::NAME,
            <crate::colorbox::GetColorsArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::grids::args::GetEditMaskArgs as ArgsType>::NAME,
            <crate::grids::args::GetEditMaskArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::grids::args::GetEditTextArgs as ArgsType>::NAME,
            <crate::grids::args::GetEditTextArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::valedit::GetPickListArgs as ArgsType>::NAME,
            <crate::valedit::GetPickListArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::grids::args::GridCellArgs as ArgsType>::NAME,
            <crate::grids::args::GridCellArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::grids::args::HeaderClickArgs as ArgsType>::NAME,
            <crate::grids::args::HeaderClickArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::headerctrl::HeaderSectionArgs as ArgsType>::NAME,
            <crate::headerctrl::HeaderSectionArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::headerctrl::HeaderSectionDragArgs as ArgsType>::NAME,
            <crate::headerctrl::HeaderSectionDragArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::appevents::HelpArgs as ArgsType>::NAME,
            <crate::appevents::HelpArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::app::IdleArgs as ArgsType>::NAME,
            <crate::app::IdleArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::extctrls::radiogroup::ItemClickArgs as ArgsType>::NAME,
            <crate::extctrls::radiogroup::ItemClickArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::messages::KeyArgs as ArgsType>::NAME,
            <crate::messages::KeyArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::messages::KeyPressArgs as ArgsType>::NAME,
            <crate::messages::KeyPressArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::stdctrls::listbox::ListDataArgs as ArgsType>::NAME,
            <crate::stdctrls::listbox::ListDataArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::listview::ListItemArgs as ArgsType>::NAME,
            <crate::comctrls::listview::ListItemArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::listview::ListViewChangingArgs as ArgsType>::NAME,
            <crate::comctrls::listview::ListViewChangingArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::listview::ListViewCompareArgs as ArgsType>::NAME,
            <crate::comctrls::listview::ListViewCompareArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::listview::ListViewDataArgs as ArgsType>::NAME,
            <crate::comctrls::listview::ListViewDataArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::listview::ListViewDataFindArgs as ArgsType>::NAME,
            <crate::comctrls::listview::ListViewDataFindArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::listview::ListViewDataHintArgs as ArgsType>::NAME,
            <crate::comctrls::listview::ListViewDataHintArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::listview::ListViewEditedArgs as ArgsType>::NAME,
            <crate::comctrls::listview::ListViewEditedArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::listview::ListViewEditingArgs as ArgsType>::NAME,
            <crate::comctrls::listview::ListViewEditingArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::listview::ListViewInfoTipArgs as ArgsType>::NAME,
            <crate::comctrls::listview::ListViewInfoTipArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::ownerdraw::MeasureItemArgs as ArgsType>::NAME,
            <crate::ownerdraw::MeasureItemArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::messages::MouseArgs as ArgsType>::NAME,
            <crate::messages::MouseArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::messages::MouseMoveArgs as ArgsType>::NAME,
            <crate::messages::MouseMoveArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::messages::MouseWheelArgs as ArgsType>::NAME,
            <crate::messages::MouseWheelArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::treeview::NodeImageArgs as ArgsType>::NAME,
            <crate::comctrls::treeview::NodeImageArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::ownerdraw::PaintArgs as ArgsType>::NAME,
            <crate::ownerdraw::PaintArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::statusbar::PanelClickArgs as ArgsType>::NAME,
            <crate::comctrls::statusbar::PanelClickArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::grids::args::PrepareCanvasArgs as ArgsType>::NAME,
            <crate::grids::args::PrepareCanvasArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::appevents::QueryEndSessionArgs as ArgsType>::NAME,
            <crate::appevents::QueryEndSessionArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::webview::ScriptResultArgs as ArgsType>::NAME,
            <crate::webview::ScriptResultArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::stdctrls::scrollbar::ScrollEventArgs as ArgsType>::NAME,
            <crate::stdctrls::scrollbar::ScrollEventArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::grids::args::SelectCellArgs as ArgsType>::NAME,
            <crate::grids::args::SelectCellArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::grids::args::SetEditTextArgs as ArgsType>::NAME,
            <crate::grids::args::SetEditTextArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::appevents::SettingChangeArgs as ArgsType>::NAME,
            <crate::appevents::SettingChangeArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::extctrls::shape::ShapePointsArgs as ArgsType>::NAME,
            <crate::extctrls::shape::ShapePointsArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::appevents::ShortCutArgs as ArgsType>::NAME,
            <crate::appevents::ShortCutArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::appevents::ShowHintArgs as ArgsType>::NAME,
            <crate::appevents::ShowHintArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::dragdrop::StartDragArgs as ArgsType>::NAME,
            <crate::dragdrop::StartDragArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::extra::appstorage::StorageErrorArgs as ArgsType>::NAME,
            <crate::extra::appstorage::StorageErrorArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::pages::TabChangingArgs as ArgsType>::NAME,
            <crate::comctrls::pages::TabChangingArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::pages::TabCloseArgs as ArgsType>::NAME,
            <crate::comctrls::pages::TabCloseArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::pages::TabDragArgs as ArgsType>::NAME,
            <crate::comctrls::pages::TabDragArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::pages::TabImageArgs as ArgsType>::NAME,
            <crate::comctrls::pages::TabImageArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::pages::TabIndexChangingArgs as ArgsType>::NAME,
            <crate::comctrls::pages::TabIndexChangingArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::pages::TabMovedArgs as ArgsType>::NAME,
            <crate::comctrls::pages::TabMovedArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::extdlgs::TaskDialogButtonArgs as ArgsType>::NAME,
            <crate::extdlgs::TaskDialogButtonArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::extdlgs::TaskDialogTimerArgs as ArgsType>::NAME,
            <crate::extdlgs::TaskDialogTimerArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::extra::thread::ThreadArgs as ArgsType>::NAME,
            <crate::extra::thread::ThreadArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::extra::thread::ThreadExceptionArgs as ArgsType>::NAME,
            <crate::extra::thread::ThreadExceptionArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::treeview::TreeChangingArgs as ArgsType>::NAME,
            <crate::comctrls::treeview::TreeChangingArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::treeview::TreeCheckArgs as ArgsType>::NAME,
            <crate::comctrls::treeview::TreeCheckArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::treeview::TreeCompareArgs as ArgsType>::NAME,
            <crate::comctrls::treeview::TreeCompareArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::treeview::TreeEditedArgs as ArgsType>::NAME,
            <crate::comctrls::treeview::TreeEditedArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::treeview::TreeEditingArgs as ArgsType>::NAME,
            <crate::comctrls::treeview::TreeEditingArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::treeview::TreeExpandArgs as ArgsType>::NAME,
            <crate::comctrls::treeview::TreeExpandArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::treeview::TreeNodeArgs as ArgsType>::NAME,
            <crate::comctrls::treeview::TreeNodeArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::trackbar::UpDownChangingArgs as ArgsType>::NAME,
            <crate::comctrls::trackbar::UpDownChangingArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::comctrls::trackbar::UpDownClickArgs as ArgsType>::NAME,
            <crate::comctrls::trackbar::UpDownClickArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::valedit::ValidateArgs as ArgsType>::NAME,
            <crate::valedit::ValidateArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::grids::args::ValidateEntryArgs as ArgsType>::NAME,
            <crate::grids::args::ValidateEntryArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::extra::validators::ValidateFailArgs as ArgsType>::NAME,
            <crate::extra::validators::ValidateFailArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::webview::WebMessageArgs as ArgsType>::NAME,
            <crate::webview::WebMessageArgs as ArgsType>::FIELDS,
        ),
    ];
    #[cfg(feature = "db")]
    v.push((
        <crate::db::AbortArgs as ArgsType>::NAME,
        <crate::db::AbortArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "dateedit")]
    v.push((
        <crate::dateedit::AcceptDateArgs as ArgsType>::NAME,
        <crate::dateedit::AcceptDateArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "dateedit")]
    v.push((
        <crate::dateedit::AcceptTimeArgs as ArgsType>::NAME,
        <crate::dateedit::AcceptTimeArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "calcedit")]
    v.push((
        <crate::calcedit::AcceptValueArgs as ArgsType>::NAME,
        <crate::calcedit::AcceptValueArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "notifications")]
    v.push((
        <crate::notifier::AlertButtonArgs as ArgsType>::NAME,
        <crate::notifier::AlertButtonArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "buttongroup")]
    v.push((
        <crate::buttongroup::ButtonClickedArgs as ArgsType>::NAME,
        <crate::buttongroup::ButtonClickedArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "buttonpanel")]
    v.push((
        <crate::buttonpanel::ButtonPanelArgs as ArgsType>::NAME,
        <crate::buttonpanel::ButtonPanelArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "captionpanel")]
    v.push((
        <crate::captionpanel::CaptionButtonArgs as ArgsType>::NAME,
        <crate::captionpanel::CaptionButtonArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "fswatch")]
    v.push((
        <crate::extra::changenotify::ChangeNotifyArgs as ArgsType>::NAME,
        <crate::extra::changenotify::ChangeNotifyArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "comboex")]
    v.push((
        <crate::comboex::CheckComboItemArgs as ArgsType>::NAME,
        <crate::comboex::CheckComboItemArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "app-services")]
    v.push((
        <crate::extra::instances::CmdLineArgs as ArgsType>::NAME,
        <crate::extra::instances::CmdLineArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "db")]
    v.push((
        <crate::db::grid::ColumnArgs as ArgsType>::NAME,
        <crate::db::grid::ColumnArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "code-editor-core")]
    v.push((
        <crate::extra::codeedit::CompletionRequestArgs as ArgsType>::NAME,
        <crate::extra::codeedit::CompletionRequestArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "controllist")]
    v.push((
        <crate::controllist::ControlListItemArgs as ArgsType>::NAME,
        <crate::controllist::ControlListItemArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "db")]
    v.push((
        <crate::db::grid::DrawColumnCellArgs as ArgsType>::NAME,
        <crate::db::grid::DrawColumnCellArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "filteredit")]
    v.push((
        <crate::filteredit::FilterItemArgs as ArgsType>::NAME,
        <crate::filteredit::FilterItemArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "app-services")]
    v.push((
        <crate::extra::searchfiles::FoundArgs as ArgsType>::NAME,
        <crate::extra::searchfiles::FoundArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "markuplabel")]
    v.push((
        <crate::markuplabel::LinkClickArgs as ArgsType>::NAME,
        <crate::markuplabel::LinkClickArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "ext-dialogs")]
    v.push((
        <crate::extra::logindialog::LoginCheckArgs as ArgsType>::NAME,
        <crate::extra::logindialog::LoginCheckArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "db")]
    v.push((
        <crate::db::navigator::NavigateClickArgs as ArgsType>::NAME,
        <crate::db::navigator::NavigateClickArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "db-events")]
    v.push((
        <crate::db::events::EventAlertArgs as ArgsType>::NAME,
        <crate::db::events::EventAlertArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "db-login")]
    v.push((
        <crate::db::login::LoginArgs as ArgsType>::NAME,
        <crate::db::login::LoginArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "db-reconnect")]
    v.push((
        <crate::db::reconnect::RecoverArgs as ArgsType>::NAME,
        <crate::db::reconnect::RecoverArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "db-async")]
    v.push((
        <crate::db::async_exec::ExecuteArgs as ArgsType>::NAME,
        <crate::db::async_exec::ExecuteArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "db-async")]
    v.push((
        <crate::db::async_exec::ExecuteErrorArgs as ArgsType>::NAME,
        <crate::db::async_exec::ExecuteErrorArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "process")]
    v.push((
        <crate::extra::process::ProcessDataArgs as ArgsType>::NAME,
        <crate::extra::process::ProcessDataArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "ext-dialogs")]
    v.push((
        <crate::extra::progressdlg::ProgressArgs as ArgsType>::NAME,
        <crate::extra::progressdlg::ProgressArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "app-services")]
    v.push((
        <crate::extra::mru::RecentFileArgs as ArgsType>::NAME,
        <crate::extra::mru::RecentFileArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "code-editor-core")]
    v.push((
        <crate::extra::codeedit::SignatureRequestArgs as ArgsType>::NAME,
        <crate::extra::codeedit::SignatureRequestArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "splitview")]
    v.push((
        <crate::splitview::SplitViewArgs as ArgsType>::NAME,
        <crate::splitview::SplitViewArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "tabbar")]
    v.push((
        <crate::tabbar::TabBarArgs as ArgsType>::NAME,
        <crate::tabbar::TabBarArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "code-editor-core")]
    v.push((
        <crate::extra::codeedit::TextPos as ArgsType>::NAME,
        <crate::extra::codeedit::TextPos as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "wizard")]
    v.push((
        <crate::wizard::WizardButtonArgs as ArgsType>::NAME,
        <crate::wizard::WizardButtonArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "wizard")]
    v.push((
        <crate::wizard::WizardChangingArgs as ArgsType>::NAME,
        <crate::wizard::WizardChangingArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "db")]
    v.push((
        <crate::db::NavigateButton as ArgsType>::NAME,
        <crate::db::NavigateButton as ArgsType>::FIELDS,
    ));
    v.push((
        <crate::richedit::LinkClickArgs as ArgsType>::NAME,
        <crate::richedit::LinkClickArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "code-editor-core")]
    v.push((
        <crate::extra::markdownview::LinkArgs as ArgsType>::NAME,
        <crate::extra::markdownview::LinkArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "code-editor-core")]
    v.push((
        <crate::extra::markdownview::HoverArgs as ArgsType>::NAME,
        <crate::extra::markdownview::HoverArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "richtext")]
    v.push((
        <crate::extra::richtext::RichLinkArgs as ArgsType>::NAME,
        <crate::extra::richtext::RichLinkArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "cardpanel")]
    v.push((
        <crate::cardpanel::CardChangeArgs as ArgsType>::NAME,
        <crate::cardpanel::CardChangeArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "db")]
    v.extend([
        (
            <crate::db::FilterRecordArgs as ArgsType>::NAME,
            <crate::db::FilterRecordArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::db::DataSetErrorArgs as ArgsType>::NAME,
            <crate::db::DataSetErrorArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::db::UpdateRecordArgs as ArgsType>::NAME,
            <crate::db::UpdateRecordArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::db::UpdateErrorArgs as ArgsType>::NAME,
            <crate::db::UpdateErrorArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::db::ReconcileErrorArgs as ArgsType>::NAME,
            <crate::db::ReconcileErrorArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::db::FieldTextArgs as ArgsType>::NAME,
            <crate::db::FieldTextArgs as ArgsType>::FIELDS,
        ),
        (
            <crate::db::FieldValidateArgs as ArgsType>::NAME,
            <crate::db::FieldValidateArgs as ArgsType>::FIELDS,
        ),
    ]);
    #[cfg(feature = "avatar")]
    v.push((
        <crate::avatar::AvatarClickArgs as ArgsType>::NAME,
        <crate::avatar::AvatarClickArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "breadcrumb")]
    v.push((
        <crate::breadcrumb::BreadcrumbClickArgs as ArgsType>::NAME,
        <crate::breadcrumb::BreadcrumbClickArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "chip")]
    v.push((
        <crate::chip::ChipClickArgs as ArgsType>::NAME,
        <crate::chip::ChipClickArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "chip")]
    v.push((
        <crate::chip::ChipCloseArgs as ArgsType>::NAME,
        <crate::chip::ChipCloseArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "stepper")]
    v.push((
        <crate::stepper::StepClickArgs as ArgsType>::NAME,
        <crate::stepper::StepClickArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "gantt")]
    v.push((
        <crate::dashboard::gantt::GanttTaskArgs as ArgsType>::NAME,
        <crate::dashboard::gantt::GanttTaskArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "gantt")]
    v.push((
        <crate::dashboard::gantt::GanttTaskChangeArgs as ArgsType>::NAME,
        <crate::dashboard::gantt::GanttTaskChangeArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "heatmap")]
    v.push((
        <crate::dashboard::heatmap::HeatMapCellArgs as ArgsType>::NAME,
        <crate::dashboard::heatmap::HeatMapCellArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "flame-graph")]
    v.push((
        <crate::dashboard::flamegraph::FlameFrameArgs as ArgsType>::NAME,
        <crate::dashboard::flamegraph::FlameFrameArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "dock-host")]
    v.push((
        <crate::dockhost::PaneArgs as ArgsType>::NAME,
        <crate::dockhost::PaneArgs as ArgsType>::FIELDS,
    ));
    #[cfg(all(feature = "db", feature = "db-batchmove"))]
    v.push((
        <crate::db::batchmove::BatchMoveProgressArgs as ArgsType>::NAME,
        <crate::db::batchmove::BatchMoveProgressArgs as ArgsType>::FIELDS,
    ));
    #[cfg(all(feature = "db", feature = "db-batchmove"))]
    v.push((
        <crate::db::batchmove::BatchMoveErrorArgs as ArgsType>::NAME,
        <crate::db::batchmove::BatchMoveErrorArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "binding")]
    v.push((
        <crate::binding::BindingCompleteArgs as ArgsType>::NAME,
        <crate::binding::BindingCompleteArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "binding")]
    v.push((
        <crate::binding::ConvertArgs as ArgsType>::NAME,
        <crate::binding::ConvertArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "grid-extras")]
    v.push((
        <crate::grids::CellTextArgs as ArgsType>::NAME,
        <crate::grids::CellTextArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "grid-extras")]
    v.push((
        <crate::grids::CellParseArgs as ArgsType>::NAME,
        <crate::grids::CellParseArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "code-editor-core")]
    v.push((
        <crate::extra::codeedit::CharTypedArgs as ArgsType>::NAME,
        <crate::extra::codeedit::CharTypedArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "code-editor-core")]
    v.push((
        <crate::extra::codeedit::TextRange as ArgsType>::NAME,
        <crate::extra::codeedit::TextRange as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "code-editor-core")]
    v.push((
        <crate::extra::codeedit::GutterClickArgs as ArgsType>::NAME,
        <crate::extra::codeedit::GutterClickArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "code-editor-core")]
    v.push((
        <crate::extra::codeedit::GutterDragArgs as ArgsType>::NAME,
        <crate::extra::codeedit::GutterDragArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "code-editor-core")]
    v.push((
        <crate::extra::codeedit::GhostClickArgs as ArgsType>::NAME,
        <crate::extra::codeedit::GhostClickArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "code-editor-core")]
    v.push((
        <crate::extra::codeedit::VirtualLineClickArgs as ArgsType>::NAME,
        <crate::extra::codeedit::VirtualLineClickArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "code-editor-core")]
    v.push((
        <crate::extra::codeedit::KeyCommandArgs as ArgsType>::NAME,
        <crate::extra::codeedit::KeyCommandArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "code-editor-core")]
    v.push((
        <crate::extra::markdownview::ButtonArgs as ArgsType>::NAME,
        <crate::extra::markdownview::ButtonArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "code-editor-core")]
    v.push((
        <crate::extra::markdownview::RowArgs as ArgsType>::NAME,
        <crate::extra::markdownview::RowArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "undo")]
    v.push((
        <crate::undo::CleanChangedArgs as ArgsType>::NAME,
        <crate::undo::CleanChangedArgs as ArgsType>::FIELDS,
    ));
    v.push((
        <crate::layout::services::ConfigurationArgs as ArgsType>::NAME,
        <crate::layout::services::ConfigurationArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "validation")]
    v.push((
        <crate::validation::ErrorClickArgs as ArgsType>::NAME,
        <crate::validation::ErrorClickArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "help-provider")]
    v.push((
        <crate::helpprovider::HelpRequestedArgs as ArgsType>::NAME,
        <crate::helpprovider::HelpRequestedArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "log-view")]
    v.push((
        <crate::logview::LogFilterArgs as ArgsType>::NAME,
        <crate::logview::LogFilterArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "log-view")]
    v.push((
        <crate::logview::LogRecordArgs as ArgsType>::NAME,
        <crate::logview::LogRecordArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "media-player")]
    v.push((
        <crate::media::MediaErrorArgs as ArgsType>::NAME,
        <crate::media::MediaErrorArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "command-palette")]
    v.push((
        <crate::cmdpalette::PaletteExecuteArgs as ArgsType>::NAME,
        <crate::cmdpalette::PaletteExecuteArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "print-document")]
    v.push((
        <crate::printdoc::PrintEventArgs as ArgsType>::NAME,
        <crate::printdoc::PrintEventArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "print-document")]
    v.push((
        <crate::printdoc::QueryPageSettingsArgs as ArgsType>::NAME,
        <crate::printdoc::QueryPageSettingsArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "print-document")]
    v.push((
        <crate::printdoc::PrintPageArgs as ArgsType>::NAME,
        <crate::printdoc::PrintPageArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "property-grid")]
    v.push((
        <crate::propgrid::PropertyValueChangedArgs as ArgsType>::NAME,
        <crate::propgrid::PropertyValueChangedArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "app-lifecycle")]
    v.push((
        <crate::lifecycle::RestartingArgs as ArgsType>::NAME,
        <crate::lifecycle::RestartingArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "settings")]
    v.push((
        <crate::settings::SettingChangedArgs as ArgsType>::NAME,
        <crate::settings::SettingChangedArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "settings")]
    v.push((
        <crate::settings::SettingsUpgradeArgs as ArgsType>::NAME,
        <crate::settings::SettingsUpgradeArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "settings")]
    v.push((
        <crate::settings::SettingsErrorArgs as ArgsType>::NAME,
        <crate::settings::SettingsErrorArgs as ArgsType>::FIELDS,
    ));
    v.push((
        <crate::comctrls::pages::TabClickArgs as ArgsType>::NAME,
        <crate::comctrls::pages::TabClickArgs as ArgsType>::FIELDS,
    ));
    v.push((
        <crate::comctrls::pages::TabListArgs as ArgsType>::NAME,
        <crate::comctrls::pages::TabListArgs as ArgsType>::FIELDS,
    ));
    v.push((
        <crate::comctrls::treeview::TreeItemDragArgs as ArgsType>::NAME,
        <crate::comctrls::treeview::TreeItemDragArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "terminal")]
    v.push((
        <crate::extra::terminal::TerminalLinkArgs as ArgsType>::NAME,
        <crate::extra::terminal::TerminalLinkArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "native-notifications")]
    v.push((
        <crate::toast::ToastActivatedArgs as ArgsType>::NAME,
        <crate::toast::ToastActivatedArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "native-notifications")]
    v.push((
        <crate::toast::ToastDismissedArgs as ArgsType>::NAME,
        <crate::toast::ToastDismissedArgs as ArgsType>::FIELDS,
    ));
    #[cfg(feature = "native-notifications")]
    v.push((
        <crate::toast::ToastFailedArgs as ArgsType>::NAME,
        <crate::toast::ToastFailedArgs as ArgsType>::FIELDS,
    ));
    v.push((
        <crate::ctlext::ValidatingArgs as ArgsType>::NAME,
        <crate::ctlext::ValidatingArgs as ArgsType>::FIELDS,
    ));
    v
}
