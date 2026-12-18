//! Device services for layout: [`Density`],
//! [`WindowInsets`] and the [`Configuration`] a form reports through
//! `OnConfigurationChanged`.
//!
//! Nothing here moves a control.  On the desktop `Density` is the monitor's
//! scale over the form's unit base (`DesignDensity`, 96 by default, so
//! `scale` equals `form_ppi / 96`, the factor the widgetset already
//! applies). Window resize, monitor DPI and desktop settings notifications
//! update each visible form's configuration after its specialized handlers.

use crate::layout::protocol::{DesignDensity, Insets};
use crate::types::*;

/// Android-style density bucket of a window's device density.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DensityBucket {
    /// About 120 PPI (0.75x).
    Ldpi,
    /// 160 PPI (1x).
    Mdpi,
    /// 240 PPI (1.5x).
    Hdpi,
    /// 320 PPI (2x).
    Xhdpi,
    /// 480 PPI (3x).
    Xxhdpi,
    /// 640 PPI (4x).
    Xxxhdpi,
}

impl DensityBucket {
    /// The bucket for a device density in pixels per inch (the nearest).
    pub fn of_ppi(ppi: i32) -> DensityBucket {
        match ppi {
            i32::MIN..=139 => DensityBucket::Ldpi,
            140..=199 => DensityBucket::Mdpi,
            200..=279 => DensityBucket::Hdpi,
            280..=399 => DensityBucket::Xhdpi,
            400..=559 => DensityBucket::Xxhdpi,
            _ => DensityBucket::Xxxhdpi,
        }
    }
}

/// The density a window shows its logical pixels at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Density {
    /// Device pixels per logical pixel (1.5 on a 144-PPI monitor for a
    /// 96-unit form; 2.625 on a 420-PPI phone for a 160-unit form).
    pub scale: f32,
    /// Logical pixels per inch of the form (`DesignDensity`: 96 or 160).
    pub base_ppi: i32,
    /// Device density in pixels per inch.
    pub device_ppi: i32,
    pub bucket: DensityBucket,
    /// The user's text scale (1.0 normal): `sp = lpx * font_scale`.
    pub font_scale: f32,
}

impl Density {
    /// The unscaled desktop density (96 / 96, font scale 1).
    pub const DEFAULT: Density = Density {
        scale: 1.0,
        base_ppi: 96,
        device_ppi: 96,
        bucket: DensityBucket::Ldpi,
        font_scale: 1.0,
    };

    /// From a device density and a unit base.
    pub fn new(device_ppi: i32, design: DesignDensity, font_scale: f32) -> Density {
        let base_ppi = design.base_ppi();
        Density {
            scale: device_ppi as f32 / base_ppi as f32,
            base_ppi,
            device_ppi,
            bucket: DensityBucket::of_ppi(device_ppi),
            font_scale,
        }
    }
    /// Logical pixels to device pixels.
    pub fn to_device(&self, lpx: i32) -> i32 {
        (lpx as f32 * self.scale).round() as i32
    }
    /// Scaled pixels (text): logical pixels times the font scale.
    pub fn sp(&self, lpx: f32) -> f32 {
        lpx * self.font_scale
    }
}

impl Default for Density {
    fn default() -> Self {
        Density::DEFAULT
    }
}

/// The areas of a window the system covers or reserves, in logical pixels
/// on the physical sides.  Empty on the desktop; the touch backends fill
/// them (status and navigation bars, cutout, gesture zones, keyboard).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowInsets {
    pub system_bars: Insets,
    pub display_cutout: Insets,
    pub rounded_corners: Insets,
    pub system_gestures: Insets,
    /// The soft keyboard.
    pub ime: Insets,
    /// Desktop: work-area deltas of an undecorated or fullscreen window.
    pub taskbar_menu: Insets,
}

impl WindowInsets {
    pub fn is_empty(&self) -> bool {
        *self == WindowInsets::default()
    }
}

/// Provides a window's insets (a touch backend registers one with
/// [`set_insets_provider`]).
pub type InsetsProvider =
    fn(&crate::app::App, crate::component::ComponentId) -> Option<WindowInsets>;

thread_local! {
    static INSETS_PROVIDER: std::cell::Cell<Option<InsetsProvider>> = const { std::cell::Cell::new(None) };
}

/// Registers the platform's inset provider (`None`: back to the desktop's
/// empty insets).
pub fn set_insets_provider(p: Option<InsetsProvider>) {
    INSETS_PROVIDER.with(|c| c.set(p));
}

#[cfg_attr(not(feature = "layout-core"), allow(dead_code))]
pub(crate) fn insets_provider() -> Option<InsetsProvider> {
    INSETS_PROVIDER.with(std::cell::Cell::get)
}

crate::ccl_enum! {
    /// Window size class of one axis (Material 3 / Android window size
    /// classes, in logical pixels at the form's unit base).
    pub enum SizeClass {
        /// Width under 600, height under 480.
        Compact => "scCompact",
        /// Width 600..840, height 480..900.
        Medium => "scMedium",
        /// Width 840 and more, height 900 and more.
        Expanded => "scExpanded",
    }
}

impl SizeClass {
    pub fn of_width(w: i32) -> SizeClass {
        if w < 600 {
            SizeClass::Compact
        } else if w < 840 {
            SizeClass::Medium
        } else {
            SizeClass::Expanded
        }
    }
    pub fn of_height(h: i32) -> SizeClass {
        if h < 480 {
            SizeClass::Compact
        } else if h < 900 {
            SizeClass::Medium
        } else {
            SizeClass::Expanded
        }
    }
}

crate::ccl_enum! {
    /// Portrait (taller than wide) or landscape.
    pub enum Orientation {
        Portrait => "orPortrait",
        Landscape => "orLandscape",
    }
}

/// What `OnConfigurationChanged` reports: a snapshot of the things layout
/// may depend on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Configuration {
    /// The form's client size in logical pixels.
    pub size: Size,
    pub size_class_w: SizeClass,
    pub size_class_h: SizeClass,
    pub orientation: Orientation,
    pub density: Density,
    pub dark_mode: bool,
}

/// Which parts of a [`Configuration`] changed (a bit mask).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConfigFlags(pub u32);

impl ConfigFlags {
    pub const NONE: ConfigFlags = ConfigFlags(0);
    pub const SIZE: ConfigFlags = ConfigFlags(1);
    pub const SIZE_CLASS: ConfigFlags = ConfigFlags(2);
    pub const ORIENTATION: ConfigFlags = ConfigFlags(4);
    pub const DENSITY: ConfigFlags = ConfigFlags(8);
    pub const FONT_SCALE: ConfigFlags = ConfigFlags(16);
    pub const DARK_MODE: ConfigFlags = ConfigFlags(32);

    pub fn contains(self, o: ConfigFlags) -> bool {
        self.0 & o.0 != 0
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl std::ops::BitOr for ConfigFlags {
    type Output = ConfigFlags;
    fn bitor(self, o: ConfigFlags) -> ConfigFlags {
        ConfigFlags(self.0 | o.0)
    }
}

impl Configuration {
    /// Which parts differ from `old`.
    pub fn diff(&self, old: &Configuration) -> ConfigFlags {
        let mut f = ConfigFlags::NONE;
        if self.size != old.size {
            f = f | ConfigFlags::SIZE;
        }
        if self.size_class_w != old.size_class_w || self.size_class_h != old.size_class_h {
            f = f | ConfigFlags::SIZE_CLASS;
        }
        if self.orientation != old.orientation {
            f = f | ConfigFlags::ORIENTATION;
        }
        if self.density.scale != old.density.scale
            || self.density.base_ppi != old.density.base_ppi
            || self.density.device_ppi != old.density.device_ppi
        {
            f = f | ConfigFlags::DENSITY;
        }
        if self.density.font_scale != old.density.font_scale {
            f = f | ConfigFlags::FONT_SCALE;
        }
        if self.dark_mode != old.dark_mode {
            f = f | ConfigFlags::DARK_MODE;
        }
        f
    }
}

/// The arguments of `Form.OnConfigurationChanged`.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigurationArgs {
    pub config: Configuration,
    pub changed: ConfigFlags,
}

#[cfg(feature = "layout-core")]
impl crate::app::App {
    /// The density of `form`'s window: its monitor's PPI over the form's
    /// unit base (`DesignDensity`), and the user's text scale.
    pub fn density(&self, form: impl Into<crate::component::ComponentId>) -> Density {
        let form = form.into();
        let design = self
            .control(form)
            .map_or(DesignDensity::Dd96, |c| c.ctl().design_density());
        Density::new(self.form_ppi(form), design, self.text_scale_factor() as f32)
    }

    /// The insets of `form`'s window: empty on the desktop, the registered
    /// provider's on a touch platform ([`set_insets_provider`]).
    pub fn window_insets(&self, form: impl Into<crate::component::ComponentId>) -> WindowInsets {
        let form = form.into();
        insets_provider()
            .and_then(|p| p(self, form))
            .unwrap_or_default()
    }

    /// The current [`Configuration`] of `form`.
    pub fn configuration(
        &self,
        form: impl Into<crate::component::ComponentId>,
    ) -> Option<Configuration> {
        let form = form.into();
        let c = self.control(form)?;
        let r = c.client_rect();
        let size = Size::new(r.width(), r.height());
        Some(Configuration {
            size,
            size_class_w: SizeClass::of_width(size.cx),
            size_class_h: SizeClass::of_height(size.cy),
            orientation: if size.cx >= size.cy {
                Orientation::Landscape
            } else {
                Orientation::Portrait
            },
            density: self.density(form),
            dark_mode: self.dark_mode(),
        })
    }

    pub(crate) fn refresh_form_configuration(&mut self, form: crate::component::ComponentId) {
        self.defer_until_back(form, move |app| {
            if app.form(form).is_some_and(|f| f.ctl().visible()) {
                app.update_configuration(form);
            }
        });
    }

    /// Compares `form`'s configuration with the last one reported and, when
    /// anything differs, fires `OnConfigurationChanged` once with the new
    /// snapshot and the changed parts; returns them.  The first call only
    /// records the baseline once the client has a positive size.
    pub fn update_configuration(
        &mut self,
        form: impl Into<crate::component::ComponentId>,
    ) -> Option<ConfigFlags> {
        let form = form.into();
        let now = self.configuration(form)?;
        if now.size.cx <= 0 || now.size.cy <= 0 {
            return None;
        }
        let old = {
            let c = self.control_mut(form)?;
            let ext = c.ctl_mut().ext_props_mut();
            ext.config.replace(now)
        };
        let changed = now.diff(&old?);
        if changed.is_empty() {
            return None;
        }
        let mut args = ConfigurationArgs {
            config: now,
            changed,
        };
        self.with_taken(form, |app, c| {
            crate::ctlext::fire_ext(app, c, |e| &mut e.on_configuration_changed, &mut args)
        });
        Some(changed)
    }
}
