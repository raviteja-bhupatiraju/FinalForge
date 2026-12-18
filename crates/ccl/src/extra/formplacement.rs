//! `FormStorage`: saves and restores a form's placement and any list of
//! `Component.Property` paths through an [`AppStorage`].
//!
//! JVCL hooks the form's window procedure to catch show/close; CCL simply
//! subscribes to the owner form's `OnShow` and `OnClose` events when the
//! component is constructed, which is what multicast events are for.

use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId, Operation};
use crate::event::Event;
use crate::strings::Strings;
use crate::types::*;

use super::appstorage::{app_storage, app_storage_mut};
use crate::collection::{Collection, CollectionItem};

/// A value kept with the form (`StoredValues` item): `Name` and `Value`,
/// saved and restored with the placement.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoredValue {
    pub name: String,
    pub value: String,
}

impl CollectionItem for StoredValue {
    fn display_name(&self) -> String {
        if self.name.is_empty() {
            "StoredValue".into()
        } else {
            self.name.clone()
        }
    }
}

crate::published! {
    impl StoredValue {
        Name: Str (name);
        Value: Str (value);
    }
}

crate::ccl_enum! {
    pub enum PlacementOption {
        State => "fpState",
        Size => "fpSize",
        Location => "fpLocation",
        ActiveControl => "fpActiveControl",
    }
}
pub type PlacementOptions = EnumSet<PlacementOption>;

/// `FormStorage`.
#[derive(Debug)]
pub struct FormStorage {
    pub(crate) base: ComponentBase,
    pub(crate) active: bool,
    pub(crate) app_storage: Option<ComponentId>,
    pub(crate) app_storage_path: String,
    pub(crate) options: PlacementOptions,
    /// `StoredProps`: `Component.Property` paths, e.g. `Edit1.Text`.
    pub(crate) stored_props: Strings,
    pub(crate) version: i32,
    /// `StoredValues`: named values kept with the form.
    pub(crate) stored_values: Collection<StoredValue>,
    pub on_save_placement: Event<()>,
    pub on_restore_placement: Event<()>,
    /// `OnSavingProperties` (before the properties are written) and
    /// `OnSaveProperties` (after); `OnRestoringProperties` /
    /// `OnRestoreProperties` around reading them.
    pub on_saving_properties: Event<()>,
    pub on_save_properties: Event<()>,
    pub on_restoring_properties: Event<()>,
    pub on_restore_properties: Event<()>,
    hooked: bool,
}

impl Default for FormStorage {
    fn default() -> Self {
        FormStorage {
            base: ComponentBase::default(),
            active: true,
            app_storage: None,
            app_storage_path: String::new(),
            options: PlacementOptions::of(&[
                PlacementOption::State,
                PlacementOption::Size,
                PlacementOption::Location,
            ]),
            stored_props: Strings::new(),
            version: 0,
            stored_values: Collection::new(),
            on_save_placement: Event::new(),
            on_restore_placement: Event::new(),
            on_saving_properties: Event::new(),
            on_save_properties: Event::new(),
            on_restoring_properties: Event::new(),
            on_restore_properties: Event::new(),
            hooked: false,
        }
    }
}

impl FormStorage {
    crate::property! {
        /// `Active`: save and restore the placement with the owner form.
        active, set_active: bool;
        /// `AppStorage`: the storage component the placement is written to.
        app_storage, set_app_storage: Option<ComponentId>;
        /// `AppStoragePath`: storage folder (empty: the owner form's name).
        app_storage_path, set_app_storage_path: String;
        /// `Options`: which parts of the placement are stored.
        options, set_options: PlacementOptions;
        /// `Version`: stored placements of another version are ignored.
        version, set_version: i32;
    }

    /// `StoredProps`: `Component.Property` paths, e.g. `Edit1.Text`.
    pub fn stored_props(&self) -> &Strings {
        &self.stored_props
    }
    /// `StoredProps`: mutable access to the stored property paths.
    pub fn stored_props_mut(&mut self) -> &mut Strings {
        &mut self.stored_props
    }
    /// `StoredValues`.
    pub fn stored_values(&self) -> &Collection<StoredValue> {
        &self.stored_values
    }
    pub fn stored_values_mut(&mut self) -> &mut Collection<StoredValue> {
        &mut self.stored_values
    }
    /// `StoredValue[Name]`.
    pub fn stored_value(&self, name: &str) -> Option<&str> {
        self.stored_values
            .iter()
            .find(|v| v.name.eq_ignore_ascii_case(name))
            .map(|v| v.value.as_str())
    }
    /// Sets `StoredValue[Name]` (adding it when missing).
    pub fn set_stored_value(&mut self, name: &str, value: impl Into<String>) {
        let value = value.into();
        match self
            .stored_values
            .iter_mut()
            .find(|v| v.name.eq_ignore_ascii_case(name))
        {
            Some(v) => v.value = value,
            None => {
                let v = self.stored_values.add();
                v.name = name.to_string();
                v.value = value;
            }
        }
    }

    fn storage_path_for(&self, form: &dyn Component) -> String {
        if !self.app_storage_path.is_empty() {
            return self.app_storage_path.trim_matches('/').to_string();
        }
        let owner_name = form.name();
        if owner_name.is_empty() {
            "Form".into()
        } else {
            owner_name.to_string()
        }
    }

    /// `SaveFormPlacement`: writes placement and stored properties.  Call
    /// this when the owner form is in the registry; from inside one of the
    /// form's own events use [`FormStorage::save_form`] with the sender.
    pub fn save(&mut self, app: &mut App) {
        let Some(owner) = self.base.owner() else {
            return;
        };
        app.with_taken(owner, |app, form| {
            self.save_form(app, form);
        });
    }

    /// `SaveFormPlacement` for a form that is passed explicitly (the sender
    /// of `OnClose`).
    pub fn save_form(&mut self, app: &mut App, form: &mut dyn Component) {
        if !self.active {
            return;
        }
        let Some(owner) = self.base.owner() else {
            return;
        };
        let Some(storage) = self.app_storage else {
            return;
        };
        let path = self.storage_path_for(form);
        crate::fire!(self.on_save_placement, app, self, &mut ());
        crate::fire!(self.on_saving_properties, app, self, &mut ());
        // The normal bounds, also while maximized, so that restoring
        // a maximized form still knows where it un-maximizes to.
        let placement = form.as_form().map(|f| {
            (
                f.form().restored_bounds(),
                f.form().window_state(),
                f.form().active_control(),
            )
        });
        let owner_name = form.name().to_string();
        let props: Vec<(String, crate::reflect::Value)> = self
            .stored_props
            .iter()
            .filter_map(|p| {
                let (comp, prop) = p.split_once('.')?;
                if comp.eq_ignore_ascii_case(&owner_name) {
                    return form.get_path(prop).map(|v| (p.clone(), v));
                }
                let id = app.find_component(owner, comp)?;
                let v = app.get_dyn(id)?.get_path(prop)?;
                Some((p.clone(), v))
            })
            .collect();
        let active_name = placement
            .and_then(|(_, _, ac)| ac)
            .and_then(|ac| app.get_dyn(ac).map(|c| c.name().to_string()))
            .unwrap_or_default();
        let values: Vec<(String, String)> = self
            .stored_values
            .iter()
            .filter(|v| !v.name.is_empty())
            .map(|v| (v.name.clone(), v.value.clone()))
            .collect();
        if let Some(st) = app_storage_mut(app, storage) {
            st.begin_update();
            for (n, v) in &values {
                st.write_string(&format!("{path}/StoredValues/{n}"), v);
            }
            if let Some((b, ws, _)) = placement {
                if self.options.contains(PlacementOption::Location) {
                    st.write_integer(&format!("{path}/Left"), b.left as i64);
                    st.write_integer(&format!("{path}/Top"), b.top as i64);
                }
                if self.options.contains(PlacementOption::Size) {
                    st.write_integer(&format!("{path}/Width"), b.width() as i64);
                    st.write_integer(&format!("{path}/Height"), b.height() as i64);
                }
                if self.options.contains(PlacementOption::State) {
                    st.write_string(&format!("{path}/WindowState"), ws.ident());
                }
                if self.options.contains(PlacementOption::ActiveControl) && !active_name.is_empty()
                {
                    st.write_string(&format!("{path}/ActiveControl"), &active_name);
                }
            }
            if self.version != 0 {
                st.write_integer(&format!("{path}/Version"), self.version as i64);
            }
            for (p, v) in props {
                st.write_value(&format!("{path}/{p}"), &v);
            }
            st.end_update();
        }
        crate::fire!(self.on_save_properties, app, self, &mut ());
    }

    /// `RestoreFormPlacement`.  See [`FormStorage::save`] for when to use
    /// [`FormStorage::restore_form`] instead.
    pub fn restore(&mut self, app: &mut App) {
        let Some(owner) = self.base.owner() else {
            return;
        };
        app.with_taken(owner, |app, form| {
            self.restore_form(app, form);
        });
    }

    /// `RestoreFormPlacement` for an explicitly passed form (the sender of
    /// `OnShow`).
    pub fn restore_form(&mut self, app: &mut App, form: &mut dyn Component) {
        if !self.active {
            return;
        }
        let Some(owner) = self.base.owner() else {
            return;
        };
        let Some(storage) = self.app_storage else {
            return;
        };
        let path = self.storage_path_for(form);
        let owner_name = form.name().to_string();
        crate::fire!(self.on_restoring_properties, app, self, &mut ());
        let (bounds, state, active, version) = {
            let Some(st) = app_storage(app, storage) else {
                return;
            };
            let version = st.read_integer(&format!("{path}/Version"), 0) as i32;
            let b = form.as_form().map(|f| f.ctl().bounds()).unwrap_or_default();
            let left = st.read_integer(&format!("{path}/Left"), b.left as i64) as i32;
            let top = st.read_integer(&format!("{path}/Top"), b.top as i64) as i32;
            let w = st.read_integer(&format!("{path}/Width"), b.width() as i64) as i32;
            let h = st.read_integer(&format!("{path}/Height"), b.height() as i64) as i32;
            let state = WindowState::from_ident(
                &st.read_string(&format!("{path}/WindowState"), "wsNormal"),
            );
            let active = st.read_string(&format!("{path}/ActiveControl"), "");
            (Rect::bounds(left, top, w, h), state, active, version)
        };
        if self.version != 0 && version != self.version {
            return;
        }
        if let Some(st) = app_storage(app, storage) {
            let base = format!("{path}/StoredValues");
            for v in self.stored_values.iter_mut().filter(|v| !v.name.is_empty()) {
                let key = format!("{base}/{}", v.name);
                if st.value_stored(&key) {
                    v.value = st.read_string(&key, "");
                }
            }
        }
        let areas = app.work_areas();
        if let Some(f) = form.as_form_mut() {
            let b = f.ctl().bounds();
            let r = Rect::bounds(
                if self.options.contains(PlacementOption::Location) {
                    bounds.left
                } else {
                    b.left
                },
                if self.options.contains(PlacementOption::Location) {
                    bounds.top
                } else {
                    b.top
                },
                if self.options.contains(PlacementOption::Size) {
                    bounds.width()
                } else {
                    b.width()
                },
                if self.options.contains(PlacementOption::Size) {
                    bounds.height()
                } else {
                    b.height()
                },
            );
            // Saved on a monitor that is gone, or at another resolution.
            let r = fit_to_work_areas(r, &areas);
            f.ctl_mut().set_bounds_rect(r);
            if self.options.contains(PlacementOption::State)
                && let Some(s) = state
            {
                f.form_mut().set_window_state(s);
            }
            // A maximized form un-maximizes to the restored bounds.
            if f.form().window_state() != WindowState::Normal {
                f.form_mut().restored_bounds = Some(r);
            }
        }
        // Stored properties.
        let props: Vec<String> = self.stored_props.to_vec();
        for p in props {
            let Some((comp, prop)) = p.split_once('.') else {
                continue;
            };
            let is_owner = comp.eq_ignore_ascii_case(&owner_name);
            let id = if is_owner {
                owner
            } else {
                match app.find_component(owner, comp) {
                    Some(i) => i,
                    None => continue,
                }
            };
            // Read into a temporary snapshot to avoid holding two borrows.
            let value = {
                let Some(st) = app_storage(app, storage) else {
                    continue;
                };
                let c: &dyn Component = if is_owner {
                    &*form
                } else {
                    match app.get_dyn(id) {
                        Some(c) => c,
                        None => continue,
                    }
                };
                let leaf = prop.rsplit('.').next().unwrap_or(prop);
                let holder: Option<&dyn crate::reflect::Reflect> = match prop.rsplit_once('.') {
                    Some((head, _)) => {
                        let mut cur: Option<&dyn crate::reflect::Reflect> =
                            Some(c.as_component() as &dyn crate::reflect::Reflect);
                        for seg in head.split('.') {
                            cur = cur.and_then(|x| x.sub_object(seg));
                        }
                        cur
                    }
                    None => Some(c.as_component() as &dyn crate::reflect::Reflect),
                };
                let Some(kind) = holder.and_then(|h| h.prop_info(leaf)).map(|i| i.kind) else {
                    continue;
                };
                let full = format!("{path}/{p}");
                if !st.value_stored(&full)
                    && !(kind == crate::reflect::PropKind::Strings && st.path_exists(&full))
                {
                    continue;
                }
                st.read_value(&full, kind, crate::reflect::Value::Nil)
            };
            if value.is_nil() {
                continue;
            }
            let target: Option<&mut dyn Component> = if is_owner {
                Some(&mut *form)
            } else {
                app.get_dyn_mut(id)
            };
            if let Some(c) = target {
                let _ = c.set_path(prop, value);
                if let Some(ctl) = c.as_control_mut() {
                    ctl.ctl_mut().mark_dirty(crate::controls::Dirty::ALL);
                }
            }
        }
        if self.options.contains(PlacementOption::ActiveControl)
            && !active.is_empty()
            && let Some(ac) = app.find_component(owner, &active)
            && let Some(f) = form.as_form_mut()
        {
            f.form_mut().active_control = Some(ac);
        }
        crate::fire!(self.on_restore_placement, app, self, &mut ());
        crate::fire!(self.on_restore_properties, app, self, &mut ());
    }

    fn hook_owner(&mut self, app: &mut App) {
        if self.hooked {
            return;
        }
        let Some(owner) = self.base.owner() else {
            return;
        };
        let me = self.base.id();
        let Some(f) = app.form_mut(owner) else { return };
        f.form_mut().on_show.add(move |app, sender, _| {
            app.with_taken_as::<FormStorage, _>(me, |app, fs| fs.restore_form(app, sender));
        });
        f.form_mut().on_close.add(move |app, sender, _| {
            app.with_taken_as::<FormStorage, _>(me, |app, fs| fs.save_form(app, sender));
        });
        self.hooked = true;
    }
}

/// How much of a window's top edge must be on a work area for the window
/// to count as reachable: a caption strip this tall ...
const CAPTION_HEIGHT: i32 = 24;
/// ... of which at least this much width (or the whole window if it is
/// narrower) can be grabbed with the mouse.
const MIN_GRAB_WIDTH: i32 = 64;

/// Keeps a restored window reachable: if its caption strip is not
/// sufficiently on any of `areas` (the monitors' work areas, primary
/// first), it is moved onto the nearest area and shrunk to fit it.  A
/// window that is reachable is returned unchanged.
pub fn fit_to_work_areas(r: Rect, areas: &[Rect]) -> Rect {
    if areas.is_empty() || r.is_empty() {
        return r;
    }
    let caption = Rect::new(
        r.left,
        r.top,
        r.right,
        r.top.saturating_add(CAPTION_HEIGHT.min(r.height())),
    );
    let reachable = areas.iter().any(|a| {
        let on = caption.intersect(a);
        // The top edge itself must be on the area (not above it), and
        // enough of the strip must be there to grab.
        r.top >= a.top && !on.is_empty() && on.width() >= MIN_GRAB_WIDTH.min(r.width())
    });
    if reachable {
        return r;
    }
    // The area with the largest overlap; with none, the nearest one by the
    // distance between centers (ties go to the primary, which is first).
    let overlap = |a: &Rect| {
        let i = r.intersect(a);
        i.width() as i64 * i.height() as i64
    };
    let centre = |x: &Rect| {
        (
            i64::midpoint(x.left as i64, x.right as i64),
            i64::midpoint(x.top as i64, x.bottom as i64),
        )
    };
    let (cx, cy) = centre(&r);
    let distance = |a: &Rect| {
        let (ax, ay) = centre(a);
        (ax - cx).pow(2) + (ay - cy).pow(2)
    };
    let mut best = areas[0];
    for a in &areas[1..] {
        let (ob, oa) = (overlap(&best), overlap(a));
        if oa > ob || (oa == ob && ob == 0 && distance(a) < distance(&best)) {
            best = *a;
        }
    }
    let w = r.width().min(best.width());
    let h = r.height().min(best.height());
    let left = r.left.clamp(best.left, best.right - w);
    let top = r.top.clamp(best.top, best.bottom - h);
    Rect::bounds(left, top, w, h)
}

crate::impl_component!(FormStorage, class = "FormStorage", base = base);

impl Component for FormStorage {
    fn after_construction(&mut self, app: &mut App) {
        self.hook_owner(app);
    }
    fn loaded(&mut self, app: &mut App) {
        self.hook_owner(app);
    }
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove && self.app_storage == Some(component) {
            self.app_storage = None;
        }
    }
}

crate::published! {
    impl FormStorage {
        @base base;
        Active: Bool (active, set_active);
        AppStorage: Ref (app_storage, set_app_storage);
        AppStoragePath: Str (app_storage_path, set_app_storage_path);
        Options: Set (options, set_options);
        StoredProps: Strings { get(s) s.stored_props.to_vec(); set(s, v) s.stored_props.set_from_vec(v); }
        Version: Int (version, set_version);
        StoredValues: Collection (stored_values);
        OnSavePlacement: Event (on_save_placement);
        OnRestorePlacement: Event (on_restore_placement);
        OnSavingProperties: Event (on_saving_properties);
        OnSaveProperties: Event (on_save_properties);
        OnRestoringProperties: Event (on_restoring_properties);
        OnRestoreProperties: Event (on_restore_properties);
    }
}
