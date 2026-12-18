//! `Image` (`ImageControl`) and `PaintBox`.

use super::*;
use crate::graphics::{Image, ImageFilter};
use crate::motion::FramePlayer;
use crate::ownerdraw::{PaintArgs, PaintEvent};
use crate::picture::Frame;

/// `Image`: shows a picture (PNG, JPEG, GIF, BMP, ICO, ... from the
/// `.rfm` or [`ImageControl::load_from_file`], drawn on through
/// [`ImageControl::canvas`]) or an image list entry.
///
/// An animated GIF, APNG or WebP plays while `Animate` is set: each frame
/// for its delay, `LoopCount` times (0: as the file says).  It moves only
/// while it is on screen (the control and its parents visible, the form
/// not minimized): hidden, it pauses and asks for no frames, and it goes
/// on where it was when shown again.  [`ImageControl::pause`] and
/// [`ImageControl::play`] hold and resume it, [`ImageControl::stop`]
/// rewinds it.  Animations are content, so they play with reduced motion
/// too.  Nothing moves while designing.
pub struct ImageControl {
    pub ctl: ControlBase,
    picture: Option<Image>,
    frames: Vec<Frame>,
    player: FramePlayer,
    /// The loop count of the file.
    file_loops: u32,
    pub(crate) loop_count: i32,
    /// Held by `pause`/`stop` (not by being hidden).
    held: bool,
    /// `OnAnimationEnd` fired for the current run.
    ended: bool,
    pub(crate) images: Option<ComponentId>,
    pub(crate) image_index: i32,
    pub center: bool,
    pub(crate) stretch: bool,
    pub(crate) proportional: bool,
    pub(crate) transparent: bool,
    pub(crate) animate: bool,
    picture_changed: bool,
    /// `OnPaint`: after the picture is drawn.
    pub on_paint: PaintEvent<PaintArgs>,
    /// `OnPictureChanged`: the picture was replaced or drawn on (fired
    /// from the next idle cycle).
    pub on_picture_changed: Event<()>,
    /// `OnAnimationEnd`: the animation played its last loop.
    pub on_animation_end: Event<()>,
}

impl std::fmt::Debug for ImageControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ImageControl({:?}, {:?})",
            self.ctl.bounds(),
            self.picture.as_ref().map(|p| p.size())
        )
    }
}

impl Default for ImageControl {
    fn default() -> Self {
        // Pictures in `.rfm` files are image files: their decoders.
        crate::picture::install_frame_decoders();
        ImageControl {
            ctl: ControlBase::with_size(90, 90),
            picture: None,
            frames: Vec::new(),
            player: FramePlayer::new(Vec::new(), 0),
            file_loops: 0,
            loop_count: 0,
            held: false,
            ended: false,
            images: None,
            image_index: -1,
            center: false,
            stretch: false,
            proportional: false,
            transparent: false,
            animate: false,
            picture_changed: false,
            on_paint: PaintEvent::new(),
            on_picture_changed: Event::new(),
            on_animation_end: Event::new(),
        }
    }
}

impl ImageControl {
    pub fn picture(&self) -> Option<&Image> {
        self.picture.as_ref()
    }
    /// `Picture.Assign`.  An animated GIF, APNG or WebP gets its frames.
    pub fn set_picture(&mut self, img: Option<Image>) {
        let anim = img
            .as_ref()
            .and_then(|i| i.encoded())
            .filter(|e| crate::picture::may_animate(e.format))
            .and_then(|e| crate::picture::decode_animation(e.bytes()))
            .unwrap_or_default();
        self.frames = anim.frames;
        self.file_loops = anim.loops;
        self.picture = img;
        self.player = FramePlayer::new(
            self.frames.iter().map(|f| f.delay_ms).collect(),
            self.loops(),
        );
        self.ended = false;
        self.changed();
    }
    /// The number of plays: `LoopCount`, else the file's (0: for ever).
    pub fn loops(&self) -> u32 {
        match self.loop_count {
            0 => self.file_loops,
            n if n < 0 => 0,
            n => n as u32,
        }
    }
    /// `LoopCount`: how many times the animation plays; 0 (the default):
    /// as the file says, -1: for ever.
    pub fn loop_count(&self) -> i32 {
        self.loop_count
    }
    pub fn set_loop_count(&mut self, n: i32) {
        self.loop_count = n;
        let loops = self.loops();
        self.player.set_loops(loops);
    }
    /// `Playing`: the animation is moving (not held, finished or hidden).
    pub fn playing(&self) -> bool {
        self.player.is_playing()
    }
    /// The loop count of the picture's file (0: for ever).
    pub fn file_loop_count(&self) -> u32 {
        self.file_loops
    }
    /// `Play`: starts the animation (sets `Animate`), resuming where it
    /// was held; a finished one starts over.
    pub fn play(&mut self) {
        self.held = false;
        self.ended = false;
        if !self.animate {
            self.animate = true;
            self.ctl.invalidate();
        }
    }
    /// `Pause`: holds the animation on the frame shown.
    pub fn pause(&mut self) {
        self.held = true;
        self.player.pause(crate::motion::now());
    }
    /// `Stop`: holds the animation and goes back to its first frame.
    pub fn stop(&mut self) {
        self.held = true;
        self.player.rewind();
        self.ended = false;
        self.ctl.invalidate();
    }
    /// `Animate`: an animated picture plays.
    pub fn animate(&self) -> bool {
        self.animate
    }
    pub fn set_animate(&mut self, v: bool) {
        if v != self.animate {
            self.animate = v;
            if v {
                self.held = false;
            } else {
                self.player.pause(crate::motion::now());
            }
            self.ctl.invalidate();
        }
    }
    fn changed(&mut self) {
        if !self.ctl.base.is_loading() {
            self.picture_changed = true;
        }
        self.ctl.invalidate();
    }
    /// `Picture.LoadFromFile`.
    pub fn load_from_file(&mut self, path: impl AsRef<std::path::Path>) -> Result<(), String> {
        self.set_picture(Some(crate::picture::load_image(path)?));
        Ok(())
    }
    /// `Picture.LoadFromResourceName`.
    pub fn load_from_resource_name(&mut self, name: &str) -> Result<(), String> {
        self.set_picture(Some(crate::picture::resource_image(name)?));
        Ok(())
    }
    /// `Canvas`: draws on the picture (made the size of the control,
    /// white, when there is none).
    pub fn canvas(&mut self) -> crate::bitmap::BitmapCanvas<'_> {
        if self.picture.as_ref().is_none_or(|p| p.is_empty()) {
            self.picture = Some(Image::filled(
                self.ctl.width().max(1),
                self.ctl.height().max(1),
                0xFFFF_FFFF,
            ));
        }
        self.frames.clear();
        self.changed();
        crate::bitmap::BitmapCanvas::new(self.picture.as_mut().unwrap())
    }
    /// The frames of an animated picture (empty for a still one).
    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }
    /// The frame shown.
    pub fn frame_index(&self) -> usize {
        self.player.frame()
    }
    /// Shows frame `i` of the animation (playing goes on from there).
    pub fn set_frame_index(&mut self, i: usize) {
        self.player.seek(i, crate::motion::now());
        self.ctl.invalidate();
    }
    /// Where the picture `w` x `h` goes in a client area `cw` x `ch`.
    pub fn dest_rect(&self, w: i32, h: i32, cw: i32, ch: i32) -> Rect {
        let (mut dw, mut dh) = (w, h);
        if (self.stretch || (self.proportional && (w > cw || h > ch))) && w > 0 && h > 0 {
            if self.proportional {
                let s = (cw as f64 / w as f64).min(ch as f64 / h as f64);
                dw = (w as f64 * s).round() as i32;
                dh = (h as f64 * s).round() as i32;
            } else {
                dw = cw;
                dh = ch;
            }
        }
        let (x, y) = if self.center {
            ((cw - dw) / 2, (ch - dh) / 2)
        } else {
            (0, 0)
        };
        Rect::bounds(x, y, dw, dh)
    }
    crate::property! {
        /// `Images`: the image list the picture comes from when no
        /// picture is set.
        images, set_images: Option<ComponentId> => Dirty::PAINT;
        /// `ImageIndex`: the entry of `Images` shown.
        image_index, set_image_index: i32 => Dirty::PAINT;
        /// `Center`: center the picture instead of placing it top left.
        center, set_center: bool => Dirty::PAINT;
        /// `Stretch`: the picture fills the control.
        stretch, set_stretch: bool => Dirty::PAINT;
        /// `Proportional`: scaled keeping its aspect ratio (down only,
        /// unless `Stretch`).
        proportional, set_proportional: bool => Dirty::PAINT;
        /// `Transparent`: a picture without alpha leaves out the color of
        /// its bottom-left pixel.
        transparent, set_transparent: bool => Dirty::PAINT;
    }
}

crate::impl_component!(ImageControl, class = "Image", control = ctl);
impl Component for ImageControl {
    fn wants_idle(&self) -> bool {
        self.picture_changed
            || (self.animate
                && !self.held
                && self.frames.len() > 1
                && !self.ended
                && !self.ctl.base.is_designing())
    }
    fn idle(&mut self, app: &mut App) {
        if std::mem::take(&mut self.picture_changed) {
            crate::fire!(self.on_picture_changed, app, self, &mut ());
        }
        if !self.animate
            || self.held
            || self.frames.len() < 2
            || self.ended
            || self.ctl.base.is_designing()
        {
            return;
        }
        let now = crate::motion::now();
        if !crate::motion::on_screen(app, &self.ctl) {
            // Off screen (found at most an idle cycle late): held where it
            // is, asking for nothing.
            if self.player.advance(now) {
                self.ctl.invalidate();
            }
            self.player.pause(now);
            return;
        }
        if !self.player.is_playing() {
            self.player.play(now);
        }
        if self.player.advance(now) {
            self.ctl.invalidate();
        }
        if self.player.is_finished() {
            self.ended = true;
            crate::fire!(self.on_animation_end, app, self, &mut ());
        } else if let Some(d) = self.player.time_to_next(now) {
            crate::motion::request_frame(d);
        }
    }
}

impl Control for ImageControl {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let img = match self.frames.get(self.player.frame()) {
            Some(f) if self.animate || self.player.frame() > 0 => Some(&f.image),
            _ => self.picture.as_ref().filter(|p| !p.is_empty()).or_else(|| {
                self.images
                    .and_then(|i| app.get::<crate::imglist::ImageList>(i))
                    .and_then(|il| il.get(self.image_index))
            }),
        };
        match img {
            Some(img) => {
                let keyed;
                let img = if self.transparent && !img.transparent() {
                    let p = img.pixel(0, img.height - 1);
                    keyed = img.masked(Color::Rgb((p >> 16) as u8, (p >> 8) as u8, p as u8));
                    &keyed
                } else {
                    img
                };
                let d = self.dest_rect(img.width, img.height, r.width(), r.height());
                if d.size() == img.size() {
                    c.draw_image(d.top_left(), img);
                } else {
                    let filter = if d.width() < img.width {
                        ImageFilter::Box
                    } else {
                        ImageFilter::Bilinear
                    };
                    c.draw_image_ex(d, img, Rect::new(0, 0, img.width, img.height), 255, filter);
                }
            }
            None if self.ctl.base.is_designing() => {
                // An empty image shows a dashed frame while designing.
                c.line(
                    Point::new(0, 0),
                    Point::new(r.right - 1, 0),
                    Color::GRAY,
                    PenStyle::Dash,
                );
                c.line(
                    Point::new(r.right - 1, 0),
                    Point::new(r.right - 1, r.bottom - 1),
                    Color::GRAY,
                    PenStyle::Dash,
                );
                c.line(
                    Point::new(r.right - 1, r.bottom - 1),
                    Point::new(0, r.bottom - 1),
                    Color::GRAY,
                    PenStyle::Dash,
                );
                c.line(
                    Point::new(0, r.bottom - 1),
                    Point::new(0, 0),
                    Color::GRAY,
                    PenStyle::Dash,
                );
            }
            None => {}
        }
        if self.on_paint.is_assigned() {
            self.on_paint.fire(app, self, c, &mut PaintArgs::new(info));
        }
    }
}

crate::published! {
    impl ImageControl {
        @base ctl;
        Picture: Picture (picture, set_picture);
        Images: Ref (images, set_images);
        ImageIndex: Int (image_index, set_image_index);
        Center: Bool (center, set_center);
        Stretch: Bool (stretch, set_stretch);
        Proportional: Bool (proportional, set_proportional);
        Transparent: Bool (transparent, set_transparent);
        Animate: Bool (animate, set_animate);
        LoopCount: Int (loop_count, set_loop_count);
        OnPaint: Event (on_paint);
        OnPictureChanged: Event (on_picture_changed);
        OnAnimationEnd: Event (on_animation_end);
    }
}

/// The drawing function of a [`PaintBox`].
pub type PaintFn = std::rc::Rc<dyn Fn(&mut dyn Canvas, &PaintInfo)>;

/// `PaintBox`: an area drawn by application code: the published `OnPaint`
/// (a paint-time event, see [`crate::ownerdraw`]), or `on_paint`, a
/// drawing function set from code.  Both run when both are set (the
/// function first).
pub struct PaintBox {
    pub(crate) ctl: ControlBase,
    pub on_paint: Option<PaintFn>,
    /// `OnPaint`.
    pub on_paint_event: PaintEvent<PaintArgs>,
}

impl std::fmt::Debug for PaintBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PaintBox({:?})", self.ctl.bounds())
    }
}

impl Default for PaintBox {
    fn default() -> Self {
        PaintBox {
            ctl: ControlBase::with_size(105, 105),
            on_paint: None,
            on_paint_event: PaintEvent::new(),
        }
    }
}

crate::impl_component!(PaintBox, class = "PaintBox", control = ctl);
impl Component for PaintBox {}

impl Control for PaintBox {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        match &self.on_paint {
            Some(f) => f(c, info),
            None if self.ctl.base.is_designing() => c.frame_rect(r, Color::GRAY),
            None => {}
        }
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint(c, info);
        if self.on_paint_event.is_assigned() {
            self.on_paint_event
                .fire(app, self, c, &mut PaintArgs::new(info));
        }
    }
}

crate::published! {
    impl PaintBox {
        @base ctl;
        OnPaint: Event (on_paint_event);
    }
}
