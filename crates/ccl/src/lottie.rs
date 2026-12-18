//! `LottieView` (feature `lottie`): plays Lottie animations (Bodymovin
//! JSON, as After Effects and LottieFiles export them).
//!
//! **How it is built.**  [velato](https://github.com/linebender/velato)
//! parses and evaluates the animation: its `Renderer` walks the layers of
//! a frame and hands every fill, stroke, clip and group to a `RenderSink`.
//! Built without its `vello` feature it has no GPU dependency at all
//! (kurbo, peniko and serde_json); CCL implements the sink as a small
//! software rasterizer ([`Raster`]) over its own path coverage
//! ([`crate::graphics::path_coverage`]), so the frame is drawn at the
//! screen's resolution and blitted as an image on any canvas: GDI, Cairo,
//! the headless ones.
//!
//! **Why velato.**  The alternatives were weighed and measured:
//! * *rlottie* (Samsung's C++ player, through `rlottie`/`rlottie-sys`):
//!   complete and fast, but a C++ library built with CMake (or found with
//!   pkg-config) for every target: a C++ toolchain in every program's
//!   build, LGPL-2.1 linking terms, and bindings crates that lag the C
//!   library.  Against CCL's "cargo build and done".
//! * *vello / vello_cpu*: velato's own renderer is a GPU scene graph
//!   (wgpu); vello_cpu is a CPU port, but a large one, and its output is
//!   a pixmap like ours.  Not needed: the sink is a few hundred lines.
//! * *a minimal player of CCL's own*: shape layers, transforms and
//!   keyframes are a weekend; trim paths, repeaters, precomps, mattes and
//!   time remapping are not.  velato has them.
//!
//! velato without vello costs a release build about 1 MB and a clean
//! compile of its crates a few seconds of CPU (see `docs/src/guides`),
//! paid only by programs with a `LottieView`.
//!
//! **What is drawn.**  Solid, linear and radial gradient fills and
//! strokes, layer opacity, masks and track mattes (Porter-Duff `In`/`Out`
//! compositing of offscreen layers); blend modes other than normal
//! composite as normal, and image layers are left out.
//!
//! **Timing.**  As animated pictures (`ccl::motion`): frames are asked for
//! at the animation's frame rate only while it plays and is on screen;
//! hidden or minimized it holds.  With reduced motion `AutoPlay` does not
//! start it (it shows its first frame); [`LottieView::play`] still does.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use peniko::kurbo::{self, Affine, PathEl, Shape};

use crate::app::App;
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, FillRule, Image, ImageFilter, TextMetrics};
use crate::types::*;

/// A loader of three shapes: a faint ring, an arc that grows, shrinks and
/// turns round it (a trim path), and a dot with a gradient that breathes.
/// 120 x 120, 60 frames at 60 per second.  Shown by a design-time
/// `LottieView` without an animation, and in the component gallery.
pub const SAMPLE_JSON: &str = r#"{"v":"5.7.4","fr":60,"ip":0,"op":60,"w":120,"h":120,"nm":"Loader","ddd":0,"assets":[],
"layers":[
{"ddd":0,"ind":1,"ty":4,"nm":"Arc","sr":1,"ao":0,"ip":0,"op":60,"st":0,"bm":0,
 "ks":{"o":{"a":0,"k":100},"r":{"a":1,"k":[{"t":0,"s":[0],"i":{"x":[0.5],"y":[0.5]},"o":{"x":[0.5],"y":[0.5]}},{"t":60,"s":[360]}]},"p":{"a":0,"k":[60,60,0]},"a":{"a":0,"k":[0,0,0]},"s":{"a":0,"k":[100,100,100]}},
 "shapes":[{"ty":"gr","nm":"Arc","it":[
  {"ty":"el","nm":"Circle","d":1,"p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[84,84]}},
  {"ty":"tm","nm":"Trim","s":{"a":0,"k":0},"e":{"a":1,"k":[{"t":0,"s":[12],"i":{"x":[0.4],"y":[1]},"o":{"x":[0.6],"y":[0]}},{"t":30,"s":[72],"i":{"x":[0.4],"y":[1]},"o":{"x":[0.6],"y":[0]}},{"t":60,"s":[12]}]},"o":{"a":1,"k":[{"t":0,"s":[0],"i":{"x":[0.5],"y":[0.5]},"o":{"x":[0.5],"y":[0.5]}},{"t":60,"s":[180]}]},"m":1},
  {"ty":"st","nm":"Stroke","c":{"a":0,"k":[0.0,0.47,0.83,1]},"o":{"a":0,"k":100},"w":{"a":0,"k":10},"lc":2,"lj":2},
  {"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"k":100}}]}]},
{"ddd":0,"ind":2,"ty":4,"nm":"Dot","sr":1,"ao":0,"ip":0,"op":60,"st":0,"bm":0,
 "ks":{"o":{"a":0,"k":100},"r":{"a":0,"k":0},"p":{"a":0,"k":[60,60,0]},"a":{"a":0,"k":[0,0,0]},"s":{"a":1,"k":[{"t":0,"s":[70,70,100],"i":{"x":[0.45,0.45,0.45],"y":[1,1,1]},"o":{"x":[0.55,0.55,0.55],"y":[0,0,0]}},{"t":30,"s":[100,100,100],"i":{"x":[0.45,0.45,0.45],"y":[1,1,1]},"o":{"x":[0.55,0.55,0.55],"y":[0,0,0]}},{"t":60,"s":[70,70,100]}]}},
 "shapes":[{"ty":"gr","nm":"Dot","it":[
  {"ty":"el","nm":"Circle","d":1,"p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[36,36]}},
  {"ty":"gf","nm":"Gradient","o":{"a":0,"k":100},"r":1,"t":1,"g":{"p":2,"k":{"a":0,"k":[0,0.36,0.75,1.0,1,0.0,0.35,0.70]}},"s":{"a":0,"k":[-18,-18]},"e":{"a":0,"k":[18,18]}},
  {"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"k":100}}]}]},
{"ddd":0,"ind":3,"ty":4,"nm":"Track","sr":1,"ao":0,"ip":0,"op":60,"st":0,"bm":0,
 "ks":{"o":{"a":0,"k":100},"r":{"a":0,"k":0},"p":{"a":0,"k":[60,60,0]},"a":{"a":0,"k":[0,0,0]},"s":{"a":0,"k":[100,100,100]}},
 "shapes":[{"ty":"gr","nm":"Track","it":[
  {"ty":"el","nm":"Circle","d":1,"p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[84,84]}},
  {"ty":"st","nm":"Stroke","c":{"a":0,"k":[0.0,0.47,0.83,1]},"o":{"a":0,"k":22},"w":{"a":0,"k":10},"lc":2,"lj":2},
  {"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"k":100}}]}]}
]}"#;

/// A parsed Lottie animation.
#[derive(Clone)]
pub struct Lottie {
    comp: Rc<velato::Composition>,
}

impl std::fmt::Debug for Lottie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Lottie({}x{}, frames {:?} at {} fps)",
            self.comp.width, self.comp.height, self.comp.frames, self.comp.frame_rate
        )
    }
}

/// Whether precompositions instantiate each other in a cycle, or deeper
/// than 32 levels (the renderer recurses without a guard).
fn nests_too_deeply(comp: &velato::Composition) -> bool {
    use velato::model::Content;
    fn visit(
        comp: &velato::Composition,
        layers: &[velato::model::Layer],
        path: &mut Vec<String>,
    ) -> bool {
        for l in layers {
            let Content::Instance { name, .. } = &l.content else {
                continue;
            };
            if path.len() >= 32 || path.contains(name) {
                return true;
            }
            if let Some(inner) = comp.assets.get(name) {
                path.push(name.clone());
                let bad = visit(comp, inner, path);
                path.pop();
                if bad {
                    return true;
                }
            }
        }
        false
    }
    visit(comp, &comp.layers, &mut Vec::new())
}

impl Lottie {
    /// Parses Lottie JSON.
    pub fn parse(json: &str) -> Result<Lottie, String> {
        let comp = velato::Composition::from_slice(json.as_bytes())
            .map_err(|e| format!("not a Lottie animation: {e}"))?;
        if comp.width == 0 || comp.height == 0 || comp.frame_rate <= 0.0 {
            return Err("not a Lottie animation: no size or frame rate".into());
        }
        // Values that later panic (`clamp`, `Duration`) or allocate wildly.
        if !comp.frame_rate.is_finite() || comp.frame_rate < 0.5 || comp.frame_rate > 1000.0 {
            return Err("not a Lottie animation: no size or frame rate".into());
        }
        if !(comp.frames.start.is_finite() && comp.frames.end.is_finite())
            || comp.frames.end <= comp.frames.start
        {
            return Err("not a Lottie animation: no frames".into());
        }
        if comp.width > 16384 || comp.height > 16384 {
            return Err("not a Lottie animation: no size or frame rate".into());
        }
        if nests_too_deeply(&comp) {
            return Err("not a Lottie animation: precompositions nest too deeply".into());
        }
        Ok(Lottie {
            comp: Rc::new(comp),
        })
    }
    /// The size it was made at.
    pub fn size(&self) -> Size {
        Size::new(self.comp.width as i32, self.comp.height as i32)
    }
    /// Frames per second.
    pub fn frame_rate(&self) -> f64 {
        self.comp.frame_rate
    }
    /// The frames it runs over (`ip..op`).
    pub fn frames(&self) -> std::ops::Range<f64> {
        self.comp.frames.clone()
    }
    /// Its length in seconds.
    pub fn duration(&self) -> f64 {
        (self.comp.frames.end - self.comp.frames.start).max(0.0) / self.comp.frame_rate
    }
    /// Frame `frame` drawn into a `w` x `h` image (the animation scaled to
    /// fill it).
    pub fn render(&self, frame: f64, w: i32, h: i32) -> Image {
        let mut r = Raster::new(w, h);
        let t = Affine::scale_non_uniform(
            f64::from(w) / self.comp.width as f64,
            f64::from(h) / self.comp.height as f64,
        );
        velato::Renderer::new().append(&self.comp, frame, t, 1.0, &mut r);
        r.into_image()
    }
}

// ---------------------------------------------------------------------------
// The rasterizer
// ---------------------------------------------------------------------------

/// One layer: premultiplied RGBA, how it goes onto the one below.
struct Layer {
    px: Vec<[f32; 4]>,
    /// Coverage of its clip shape (`None`: everywhere).
    clip: Option<Vec<u8>>,
    alpha: f32,
    compose: peniko::Compose,
}

/// A `velato::RenderSink` that draws into premultiplied RGBA layers by
/// path coverage (4 sample rows per pixel, exact across).
pub struct Raster {
    w: i32,
    h: i32,
    layers: Vec<Layer>,
    /// Layers refused for being past [`MAX_LAYERS`] (their `pop` is skipped).
    over: usize,
}

/// The deepest stack of layers a raster keeps (each is a full canvas).
const MAX_LAYERS: usize = 64;

impl Raster {
    pub fn new(w: i32, h: i32) -> Raster {
        let (w, h) = (w.max(1), h.max(1));
        Raster {
            w,
            h,
            over: 0,
            layers: vec![Layer {
                px: vec![[0.0; 4]; w as usize * h as usize],
                clip: None,
                alpha: 1.0,
                compose: peniko::Compose::SrcOver,
            }],
        }
    }

    /// The picture drawn (layers left open are closed first).
    pub fn into_image(mut self) -> Image {
        while self.layers.len() > 1 {
            self.pop();
        }
        let mut img = Image::new(self.w, self.h);
        for (o, p) in img.pixels.iter_mut().zip(&self.layers[0].px) {
            let a = p[3].clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            let c = |v: f32| ((v / a).clamp(0.0, 1.0) * 255.0).round() as u32;
            *o = ((a * 255.0).round() as u32) << 24 | c(p[0]) << 16 | c(p[1]) << 8 | c(p[2]);
        }
        img
    }

    /// The device-space contours of `shape` under `t`.
    fn contours(&self, els: impl IntoIterator<Item = PathEl>) -> Vec<Vec<crate::graphics::PointF>> {
        let mut out: Vec<Vec<crate::graphics::PointF>> = Vec::new();
        kurbo::flatten(els, 0.2, |el| match el {
            PathEl::MoveTo(p) => out.push(vec![(p.x, p.y)]),
            PathEl::LineTo(p) => match out.last_mut() {
                Some(c) => c.push((p.x, p.y)),
                None => out.push(vec![(p.x, p.y)]),
            },
            _ => {}
        });
        out.retain(|c| c.len() > 2);
        out
    }

    /// Coverage of `contours` over the whole raster.
    fn coverage(&self, contours: &[Vec<crate::graphics::PointF>]) -> (Rect, Vec<u8>) {
        let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in contours.iter().flatten() {
            l = l.min(p.0);
            t = t.min(p.1);
            r = r.max(p.0);
            b = b.max(p.1);
        }
        if l > r {
            return (Rect::default(), Vec::new());
        }
        let area = Rect::new(
            (l.floor() as i32).max(0),
            (t.floor() as i32).max(0),
            (r.ceil() as i32).min(self.w),
            (b.ceil() as i32).min(self.h),
        );
        if area.width() <= 0 || area.height() <= 0 {
            return (Rect::default(), Vec::new());
        }
        (
            area,
            crate::graphics::path_coverage(contours, FillRule::NonZero, area, 4),
        )
    }

    fn push(&mut self, compose: peniko::Compose, alpha: f32, clip: Option<Vec<u8>>) {
        if self.layers.len() >= MAX_LAYERS {
            self.over += 1;
            return;
        }
        self.layers.push(Layer {
            px: vec![[0.0; 4]; self.w as usize * self.h as usize],
            clip,
            alpha,
            compose,
        });
    }

    /// Composites the top layer onto the one below.
    fn pop(&mut self) {
        if self.over > 0 {
            self.over -= 1;
            return;
        }
        if self.layers.len() < 2 {
            return;
        }
        let top = self.layers.pop().unwrap();
        let dst = &mut self.layers.last_mut().unwrap().px;
        use peniko::Compose as C;
        for (i, (d, s)) in dst.iter_mut().zip(&top.px).enumerate() {
            let cov = top.clip.as_ref().map_or(1.0, |c| f32::from(c[i]) / 255.0);
            if cov <= 0.0 {
                continue;
            }
            let s = s.map(|v| v * top.alpha);
            let (sa, da) = (s[3], d[3]);
            let out: [f32; 4] = match top.compose {
                C::SrcIn => s.map(|v| v * da),
                C::DestIn => d.map(|v| v * sa),
                C::SrcOut => s.map(|v| v * (1.0 - da)),
                C::DestOut => d.map(|v| v * (1.0 - sa)),
                C::Clear => [0.0; 4],
                C::Copy => s,
                C::Dest => *d,
                _ => std::array::from_fn(|k| s[k] + d[k] * (1.0 - sa)),
            };
            *d = std::array::from_fn(|k| d[k] + (out[k] - d[k]) * cov);
        }
    }

    /// The color of `brush` at device point `p` (premultiplied), `inv`
    /// mapping device to brush space.
    fn paint_at(
        brush: &peniko::Brush,
        stops: &[(f32, [f32; 4])],
        inv: Affine,
        p: kurbo::Point,
    ) -> [f32; 4] {
        match brush {
            peniko::Brush::Solid(c) => premul(c.components),
            peniko::Brush::Gradient(g) => {
                let q = inv * p;
                let t = match &g.kind {
                    peniko::GradientKind::Linear(l) => {
                        let (d, v) = (l.end - l.start, q - l.start);
                        let len2 = d.hypot2();
                        if len2 <= 0.0 { 0.0 } else { v.dot(d) / len2 }
                    }
                    peniko::GradientKind::Radial(r) => {
                        let dist = (q - r.end_center).hypot();
                        let span = f64::from(r.end_radius - r.start_radius);
                        if span.abs() < 1e-9 {
                            1.0
                        } else {
                            (dist - f64::from(r.start_radius)) / span
                        }
                    }
                    peniko::GradientKind::Sweep(s) => {
                        let a = (q.y - s.center.y)
                            .atan2(q.x - s.center.x)
                            .rem_euclid(std::f64::consts::TAU)
                            as f32;
                        let span = s.end_angle - s.start_angle;
                        if span.abs() < 1e-6 {
                            0.0
                        } else {
                            f64::from((a - s.start_angle) / span)
                        }
                    }
                };
                gradient_color(stops, t.clamp(0.0, 1.0) as f32)
            }
            _ => [0.0; 4],
        }
    }
}

fn premul(c: [f32; 4]) -> [f32; 4] {
    [c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]]
}

fn gradient_color(stops: &[(f32, [f32; 4])], t: f32) -> [f32; 4] {
    let Some(first) = stops.first() else {
        return [0.0; 4];
    };
    if t <= first.0 {
        return first.1;
    }
    for w in stops.windows(2) {
        let ((a, ca), (b, cb)) = (w[0], w[1]);
        if t <= b {
            let f = if b > a { (t - a) / (b - a) } else { 1.0 };
            return std::array::from_fn(|k| ca[k] + (cb[k] - ca[k]) * f);
        }
    }
    stops.last().unwrap().1
}

impl velato::RenderSink for Raster {
    fn push_layer(
        &mut self,
        blend: impl Into<peniko::BlendMode>,
        alpha: f32,
        transform: Affine,
        shape: &impl Shape,
    ) {
        let contours = self.contours(transform * shape.to_path(0.1));
        let (area, cov) = self.coverage(&contours);
        let clip = self.full_coverage(area, &cov);
        self.push(blend.into().compose, alpha.clamp(0.0, 1.0), Some(clip));
    }

    fn push_clip_layer(&mut self, transform: Affine, shape: &impl Shape) {
        self.push_layer(peniko::Mix::Normal, 1.0, transform, shape);
    }

    fn pop_layer(&mut self) {
        self.pop();
    }

    fn draw(
        &mut self,
        stroke: Option<&velato::model::fixed::Stroke>,
        transform: Affine,
        brush: &velato::model::fixed::Brush,
        shape: &impl Shape,
    ) {
        // Strokes are widened in their own space (their width is in it).
        let det = transform.determinant().abs();
        if !det.is_finite() || det < 1e-12 {
            return;
        }
        let local_tol = 0.2 / det.sqrt();
        let path = match stroke {
            Some(st) => kurbo::stroke(
                shape.path_elements(local_tol),
                st,
                &kurbo::StrokeOpts::default(),
                local_tol,
            ),
            None => shape.to_path(local_tol),
        };
        let contours = self.contours(transform * path);
        let (area, cov) = self.coverage(&contours);
        if cov.is_empty() {
            return;
        }
        let stops: Vec<(f32, [f32; 4])> = match brush {
            peniko::Brush::Gradient(g) => g
                .stops
                .iter()
                .map(|s| {
                    (
                        s.offset,
                        premul(s.color.to_alpha_color::<peniko::color::Srgb>().components),
                    )
                })
                .collect(),
            _ => Vec::new(),
        };
        let inv = transform.inverse();
        let solid = matches!(brush, peniko::Brush::Solid(_))
            .then(|| Raster::paint_at(brush, &stops, inv, kurbo::Point::ZERO));
        let w = self.w;
        let px = &mut self.layers.last_mut().unwrap().px;
        let aw = area.width() as usize;
        for y in area.top..area.bottom {
            for x in area.left..area.right {
                let c = cov[(y - area.top) as usize * aw + (x - area.left) as usize];
                if c == 0 {
                    continue;
                }
                let s = solid.unwrap_or_else(|| {
                    Raster::paint_at(
                        brush,
                        &stops,
                        inv,
                        kurbo::Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5),
                    )
                });
                let f = f32::from(c) / 255.0;
                let d = &mut px[(y * w + x) as usize];
                let sa = s[3] * f;
                *d = std::array::from_fn(|k| s[k] * f + d[k] * (1.0 - sa));
            }
        }
    }

    fn draw_image(&mut self, _image: &velato::model::ImageAsset, _transform: Affine, _alpha: f64) {}
}

impl Raster {
    /// Coverage of `area` spread over the whole raster.
    fn full_coverage(&self, area: Rect, cov: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; (self.w * self.h) as usize];
        let aw = area.width().max(0) as usize;
        for y in area.top..area.bottom {
            let row = (y - area.top) as usize * aw;
            let o = (y * self.w + area.left) as usize;
            out[o..o + aw].copy_from_slice(&cov[row..row + aw]);
        }
        out
    }
}

// ---------------------------------------------------------------------------
// The control
// ---------------------------------------------------------------------------

/// `LottieView`: shows a Lottie animation (`Animation`: its JSON, kept in
/// the `.rfm`), fitted to the control, and plays it.
pub struct LottieView {
    pub ctl: ControlBase,
    animation: String,
    lottie: Option<Lottie>,
    error: Option<String>,
    pub(crate) auto_play: bool,
    pub(crate) looped: bool,
    pub(crate) speed: f64,
    pub(crate) stretch: bool,
    pub(crate) proportional: bool,
    pub(crate) center: bool,
    /// The frame shown (in the animation's frames).
    frame: f64,
    /// Playing: when it was at `frame` (`None`: held off screen too).
    playing: bool,
    since: Option<Instant>,
    /// Started by `AutoPlay` (or `play`) once loaded.
    armed: bool,
    /// The frame last drawn: (frame, width, height, image).
    cache: RefCell<Option<(f64, i32, i32, Image)>>,
    /// `OnComplete`: the animation reached its end (not fired while
    /// `Loop`).
    pub on_complete: Event<()>,
}

impl std::fmt::Debug for LottieView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LottieView({:?}, {:?})", self.ctl.bounds(), self.lottie)
    }
}

impl Default for LottieView {
    fn default() -> Self {
        LottieView {
            ctl: ControlBase::with_size(120, 120),
            animation: String::new(),
            lottie: None,
            error: None,
            auto_play: true,
            looped: true,
            speed: 1.0,
            stretch: true,
            proportional: true,
            center: true,
            frame: 0.0,
            playing: false,
            since: None,
            armed: false,
            cache: RefCell::new(None),
            on_complete: Event::new(),
        }
    }
}

impl LottieView {
    crate::property! {
        /// `AutoPlay`: plays once loaded (unless motion is reduced).
        auto_play, set_auto_play: bool;
        /// `Loop`: starts over at the end.
        looped, set_looped: bool;
        /// `Stretch`: scaled to the control (up too).
        stretch, set_stretch: bool => Dirty::PAINT;
        /// `Proportional`: keeps its aspect ratio when scaled.
        proportional, set_proportional: bool => Dirty::PAINT;
        /// `Center`: centered in the control.
        center, set_center: bool => Dirty::PAINT;
    }
    /// `Animation`: the Lottie JSON.
    pub fn animation(&self) -> &str {
        &self.animation
    }
    /// Sets the animation; an error leaves the view empty ([`LottieView::error`]).
    pub fn set_animation(&mut self, json: impl Into<String>) {
        self.animation = json.into();
        self.lottie = None;
        self.error = None;
        if !self.animation.trim().is_empty() {
            match Lottie::parse(&self.animation) {
                Ok(l) => self.lottie = Some(l),
                Err(e) => self.error = Some(e),
            }
        }
        self.frame = self.lottie.as_ref().map_or(0.0, |l| l.frames().start);
        self.playing = false;
        self.since = None;
        self.armed = true;
        self.cache.borrow_mut().take();
        self.ctl.invalidate();
    }
    /// `LoadFromFile`: reads the animation from a `.json` file.
    pub fn load_from_file(&mut self, path: impl AsRef<std::path::Path>) -> Result<(), String> {
        let path = path.as_ref();
        let json = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Lottie::parse(&json).map_err(|e| format!("{}: {e}", path.display()))?;
        self.set_animation(json);
        Ok(())
    }
    /// The animation, parsed.
    pub fn lottie(&self) -> Option<&Lottie> {
        self.lottie.as_ref()
    }
    /// Why `Animation` could not be read.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    /// `Speed`: 1 is as made, 2 twice as fast.
    pub fn speed(&self) -> f64 {
        self.speed
    }
    pub fn set_speed(&mut self, v: f64) {
        let now = crate::motion::now();
        self.settle(now);
        self.speed = if v.is_finite() {
            v.clamp(0.01, 100.0)
        } else {
            1.0
        };
    }
    /// Folds the time played into `frame` (the clock restarts at `now`).
    fn settle(&mut self, now: Instant) {
        if let Some(s) = self.since {
            self.frame = self.frame_at(s, now);
            self.since = Some(now);
        }
    }
    fn frame_at(&self, since: Instant, now: Instant) -> f64 {
        let Some(l) = &self.lottie else { return 0.0 };
        self.frame
            + now.saturating_duration_since(since).as_secs_f64() * l.frame_rate() * self.speed
    }
    /// The frame shown.
    pub fn frame(&self) -> f64 {
        self.frame
    }
    /// Shows frame `f` (playing goes on from there).
    pub fn set_frame(&mut self, f: f64) {
        let Some(l) = &self.lottie else { return };
        let r = l.frames();
        self.frame = f.clamp(r.start, r.end);
        if self.since.is_some() {
            self.since = Some(crate::motion::now());
        }
        self.ctl.invalidate();
    }
    /// How far it is, 0 to 1.
    pub fn progress(&self) -> f64 {
        self.lottie.as_ref().map_or(0.0, |l| {
            let r = l.frames();
            if r.end > r.start {
                (self.frame - r.start) / (r.end - r.start)
            } else {
                0.0
            }
        })
    }
    pub fn set_progress(&mut self, p: f64) {
        if let Some(r) = self.lottie.as_ref().map(|l| l.frames()) {
            self.set_frame(r.start + (r.end - r.start) * p.clamp(0.0, 1.0));
        }
    }
    /// `Playing`: playing (it holds while off screen).
    pub fn playing(&self) -> bool {
        self.playing
    }
    /// `Play`: plays from the frame shown (from the start at the end).
    pub fn play(&mut self) {
        self.armed = false;
        if self
            .lottie
            .as_ref()
            .is_some_and(|l| self.frame >= l.frames().end - 1e-6)
        {
            self.frame = self.lottie.as_ref().unwrap().frames().start;
        }
        self.playing = true;
    }
    /// `Pause`: holds on the frame shown.
    pub fn pause(&mut self) {
        self.armed = false;
        self.settle(crate::motion::now());
        self.playing = false;
        self.since = None;
    }
    /// `Stop`: holds on the first frame.
    pub fn stop(&mut self) {
        self.pause();
        self.frame = self.lottie.as_ref().map_or(0.0, |l| l.frames().start);
        self.ctl.invalidate();
    }
    /// Where the animation goes in a client area `cw` x `ch`.
    pub fn dest_rect(&self, w: i32, h: i32, cw: i32, ch: i32) -> Rect {
        let (mut dw, mut dh) = (w, h);
        if (self.stretch || (self.proportional && (w > cw || h > ch))) && w > 0 && h > 0 {
            if self.proportional {
                let s = (f64::from(cw) / f64::from(w)).min(f64::from(ch) / f64::from(h));
                dw = (f64::from(w) * s).round() as i32;
                dh = (f64::from(h) * s).round() as i32;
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
    /// The animation shown: its own, or the sample while designing.
    fn shown(&self) -> Option<std::borrow::Cow<'_, Lottie>> {
        if let Some(l) = &self.lottie {
            return Some(std::borrow::Cow::Borrowed(l));
        }
        if self.ctl.base.is_designing() && self.animation.trim().is_empty() {
            thread_local! {
                static SAMPLE: Option<Lottie> = Lottie::parse(SAMPLE_JSON).ok();
            }
            return SAMPLE.with(|s| s.clone()).map(std::borrow::Cow::Owned);
        }
        None
    }
    /// The frame as an image of `w` x `h` device pixels (cached).
    pub fn frame_image(&self, w: i32, h: i32) -> Option<Image> {
        let l = self.shown()?;
        let frame = if self.lottie.is_some() {
            self.frame
        } else {
            22.0
        };
        if let Some((f, cw, ch, img)) = self.cache.borrow().as_ref()
            && *f == frame
            && (*cw, *ch) == (w, h)
        {
            return Some(img.clone());
        }
        let img = l.render(frame, w, h);
        *self.cache.borrow_mut() = Some((frame, w, h, img.clone()));
        Some(img)
    }
}

crate::impl_component!(LottieView, class = "LottieView", control = ctl);

impl Component for LottieView {
    fn loaded(&mut self, _app: &mut App) {
        self.armed = true;
    }
    fn wants_idle(&self) -> bool {
        self.lottie.is_some()
            && (self.playing || (self.armed && self.auto_play))
            && !self.ctl.base.is_designing()
    }
    fn idle(&mut self, app: &mut App) {
        if self.ctl.base.is_designing() {
            return;
        }
        if self.armed {
            self.armed = false;
            // Content, but a decorative loop: reduced motion keeps it still
            // unless the program plays it.
            let reduced = !crate::visuals::animations_enabled() && !crate::visuals::hc();
            if self.auto_play && !reduced {
                self.playing = true;
            }
        }
        let Some(l) = &self.lottie else { return };
        if !self.playing {
            return;
        }
        let (fps, range) = (l.frame_rate(), l.frames());
        let now = crate::motion::now();
        if !crate::motion::on_screen(app, &self.ctl) {
            // Off screen: held, asking for nothing.
            self.settle(now);
            self.since = None;
            return;
        }
        let Some(since) = self.since else {
            self.since = Some(now);
            crate::motion::request_frame(std::time::Duration::from_secs_f64(
                (1.0 / (fps * self.speed)).clamp(0.008, 1.0),
            ));
            return;
        };
        let mut f = self.frame_at(since, now);
        self.since = Some(now);
        if f >= range.end {
            if self.looped && range.end > range.start {
                f = range.start + (f - range.start).rem_euclid(range.end - range.start);
            } else {
                self.frame = range.end;
                self.playing = false;
                self.since = None;
                self.ctl.invalidate();
                crate::fire!(self.on_complete, app, self, &mut ());
                return;
            }
        }
        if f != self.frame {
            self.frame = f;
            self.ctl.invalidate();
        }
        crate::motion::request_frame(std::time::Duration::from_secs_f64(
            (1.0 / (fps * self.speed)).clamp(0.008, 1.0),
        ));
    }
}

impl Control for LottieView {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn preferred_size(&self, _m: &dyn TextMetrics) -> Option<Size> {
        self.lottie.as_ref().map(|l| l.size())
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        if c.character_cell().is_some() {
            let s = if self.lottie.is_some() {
                if self.playing {
                    "[animation >]"
                } else {
                    "[animation ||]"
                }
            } else {
                ""
            };
            c.text_rect(
                r,
                s,
                &info.font,
                Color::WINDOW_TEXT,
                Alignment::Center,
                TextLayout::Center,
            );
            return;
        }
        let Some(size) = self.shown().map(|l| l.size()) else {
            if self.ctl.base.is_designing() {
                let msg = self.error.as_deref().unwrap_or("LottieView");
                c.frame_rect(r, Color::GRAY_TEXT);
                c.text_rect(
                    r.inflate(-4, -4),
                    msg,
                    &info.font,
                    Color::GRAY_TEXT,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
            return;
        };
        let d = self.dest_rect(size.cx, size.cy, r.width(), r.height());
        if d.width() <= 0 || d.height() <= 0 {
            return;
        }
        // Drawn at the screen's resolution, blitted pixel for pixel.
        let scale = f64::from(c.pixels_per_inch()) / f64::from(crate::dpi::DEFAULT_PPI);
        let (w, h) = (
            (f64::from(d.width()) * scale).round() as i32,
            (f64::from(d.height()) * scale).round() as i32,
        );
        if let Some(img) = self.frame_image(w.clamp(1, 4096), h.clamp(1, 4096)) {
            c.draw_image_ex(
                d,
                &img,
                Rect::new(0, 0, img.width, img.height),
                255,
                ImageFilter::Bilinear,
            );
        }
    }
}

crate::published! {
    impl LottieView {
        @base ctl;
        Animation: Str { get(s) s.animation.clone(); set(s, v) s.set_animation(v); }
        AutoPlay: Bool (auto_play, set_auto_play);
        Loop: Bool (looped, set_looped);
        Speed: Float (speed, set_speed);
        Stretch: Bool (stretch, set_stretch);
        Proportional: Bool (proportional, set_proportional);
        Center: Bool (center, set_center);
        OnComplete: Event (on_complete);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<LottieView>();
}

/// What screen readers hear: an animation, playing or paused.
#[cfg(feature = "accessibility")]
pub(crate) fn register_accessibility() {
    crate::access::set_class_accessible_info::<LottieView>(|v, _app, info| {
        if info.name.is_empty() {
            info.name = "Animation".into();
        }
        info.value = Some(if v.playing { "Playing" } else { "Paused" }.into());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversed_frame_range_is_refused() {
        // CTRLS-19
        let j = SAMPLE_JSON.replacen("\"ip\":0,\"op\":60,\"w\"", "\"ip\":60,\"op\":0,\"w\"", 1);
        assert!(Lottie::parse(&j).is_err());
    }

    #[test]
    fn absurd_frame_rate_is_refused() {
        let j = SAMPLE_JSON.replacen("\"fr\":60", "\"fr\":1e-20", 1);
        assert!(Lottie::parse(&j).is_err());
        assert!(Lottie::parse(SAMPLE_JSON).is_ok());
    }

    #[test]
    fn self_referencing_precomp_is_refused() {
        let ks = r#""ks":{"o":{"a":0,"k":100},"r":{"a":0,"k":0},"p":{"a":0,"k":[0,0,0]},"a":{"a":0,"k":[0,0,0]},"s":{"a":0,"k":[100,100,100]}}"#;
        let layer = format!(
            r#"{{"ddd":0,"ind":1,"ty":0,"nm":"p","refId":"a","sr":1,"ao":0,"ip":0,"op":60,"st":0,"bm":0,"w":10,"h":10,{ks}}}"#
        );
        let j = format!(
            r#"{{"v":"5.7.4","fr":30,"ip":0,"op":60,"w":10,"h":10,"nm":"x","ddd":0,"assets":[{{"id":"a","layers":[{layer}]}}],"layers":[{layer}]}}"#
        );
        let e = Lottie::parse(&j).unwrap_err();
        assert!(e.contains("nest too deeply"), "{e}");
    }
}
