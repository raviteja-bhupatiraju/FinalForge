//! Event handlers of MainForm (main_form.rfm).
//!
//! The polyglot showcase: a CCL form in Rust whose work is done by two
//! other native languages, linked into the same program.
//!
//! * Pixels (Zig, zig/filters.zig): the picture's pixels go to Zig as a
//!   buffer it changes in place (gray, invert, blur); the blur calls back
//!   into Rust as it goes, which moves the progress bar.  The CRC-32 of
//!   the pixels comes from Zig's standard library.
//! * Text (Nim, nim/textstats.nim): the memo's text goes to Nim, which
//!   counts words, lines and sentences into a C struct, calls Rust back
//!   for each frequent word, and renders Markdown to HTML in a string Rust
//!   gives back to Nim to free.  An unclosed code block is a Nim exception,
//!   which arrives here as an `Err`.
//!
//! src/native.rs is the boundary; build.rs builds the two libraries.

#![allow(unused_variables, unused_imports)]

use std::time::Instant;

use ccl::prelude::*;

use crate::native;

ccl::form! {
    /// The form's components by their designer names (Final Forge keeps
    /// this list up to date): `self.Edit1()` is the control.
    pub MainForm in "main_form.rfm" {
        StatusBar1: StatusBar,
        Pages: PageControl,
        PixelsPage: TabSheet,
        PixelsTools: Panel,
        GrayButton: Button,
        InvertButton: Button,
        BlurButton: Button,
        RadiusLabel: Label,
        RadiusBar: ccl::comctrls::TrackBar,
        ResetButton: Button,
        PixelsInfo: Panel,
        ChecksumLabel: Label,
        ProgressBar1: ProgressBar,
        Picture: ccl::extctrls::ImageControl,
        TextPage: TabSheet,
        TextTools: Panel,
        AnalyzeButton: Button,
        RenderButton: Button,
        TextHintLabel: Label,
        InputMemo: Memo,
        TextSplitter: Splitter,
        ResultsPanel: Panel,
        StatsLabel: Label,
        TopWordsList: ListBox,
        OutputMemo: Memo,
    }
}

/// The text the Text page starts with.
const SAMPLE_TEXT: &str = "# Polyglot programming

Use the language that fits the job: *Rust* for the program and its safety, **Zig** for tight loops over buffers, **Nim** for text with the comfort of automatic memory management. They meet at the C ABI.

- Rust lends Zig its pixels: no copy.
- Nim calls Rust back for each word.
- Errors cross as codes and messages, never as panics.

```
cargo run --release
```

Try removing the closing ``` above, then Render HTML: Nim raises, Rust shows the error.
";

/// The picture the Pixels page starts with: color bands and rings, drawn
/// in Rust.
pub fn demo_image(width: i32, height: i32) -> Image {
    let mut img = Image::new(width, height);
    let (cx, cy) = (width as f32 * 0.6, height as f32 * 0.45);
    for y in 0..height {
        for x in 0..width {
            let (fx, fy) = (x as f32 / width as f32, y as f32 / height as f32);
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            let ring = if (d / 18.0) as i32 % 2 == 0 {
                1.0
            } else {
                0.55
            };
            let r = (255.0 * fx * ring) as u32;
            let g = (255.0 * (1.0 - fy) * ring) as u32;
            let b = (255.0 * (0.5 + 0.5 * (fx * 9.0 + fy * 5.0).sin()) * ring) as u32;
            img.set_pixel(x, y, 0xFF00_0000 | r << 16 | g << 8 | b);
        }
    }
    img
}

impl MainForm {
    /// Runs a Zig filter on a copy of the picture's pixels and shows the
    /// result, the time it took and the new checksum.
    fn filter(
        &mut self,
        name: &str,
        run: impl FnOnce(&mut Self, &mut Vec<u32>, u32, u32) -> Result<(), native::FilterError>,
    ) {
        let Some(mut img) = self.Picture().picture().cloned() else {
            return;
        };
        let (w, h) = (img.width as u32, img.height as u32);
        let start = Instant::now();
        let r = run(self, &mut img.pixels, w, h);
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        match r {
            Ok(()) => {
                self.StatusBar1()
                    .set_simple_text(format!("{name}: {ms:.2} ms, by {}", native::zig_part()));
                self.Picture().set_picture(Some(img));
                self.show_checksum();
            }
            Err(e) => self
                .StatusBar1()
                .set_simple_text(format!("{name} failed: {e}")),
        }
    }

    fn show_checksum(&mut self) {
        let crc = self
            .Picture()
            .picture()
            .map(|p| native::crc32(&p.pixels))
            .unwrap_or_default();
        let (w, h) = self
            .Picture()
            .picture()
            .map(|p| (p.width, p.height))
            .unwrap_or_default();
        self.ChecksumLabel()
            .set_caption(format!("CRC-32 of the {w} x {h} pixels: {crc:08X}"));
    }
}

#[ccl::handlers]
impl MainForm {
    /// Handles `OnCreate`.
    fn form_create(&mut self, sender: &mut Form) {
        self.Picture().set_picture(Some(demo_image(480, 320)));
        self.show_checksum();
        self.InputMemo()
            .set_text(&SAMPLE_TEXT.replace('\n', "\r\n"));
        self.StatusBar1().set_simple_text(format!(
            "Pixels: {}.   Text: {}.",
            native::zig_part(),
            native::nim_part()
        ));
    }

    /// Handles `OnClick`.
    fn gray_button_click(&mut self, sender: &mut Button) {
        self.filter("Grayscale", |_, px, w, h| native::grayscale(px, w, h));
    }

    /// Handles `OnClick`.
    fn invert_button_click(&mut self, sender: &mut Button) {
        self.filter("Invert", |_, px, w, h| native::invert(px, w, h));
    }

    /// Handles `OnClick`: Zig calls the closure
    /// after each row and column; it moves the progress bar.
    fn blur_button_click(&mut self, sender: &mut Button) {
        let radius = self.RadiusBar().position() as u32;
        self.filter(&format!("Blur (radius {radius})"), |form, px, w, h| {
            let mut last = 0;
            native::box_blur(px, w, h, radius, &mut |done, total| {
                let percent = (done * 100 / total) as i32;
                if percent != last {
                    last = percent;
                    form.ProgressBar1().set_position(percent);
                }
                true
            })
        });
    }

    /// Handles `OnChange`.
    fn radius_bar_change(&mut self, sender: &mut ccl::comctrls::TrackBar) {
        let p = sender.position();
        self.RadiusLabel().set_caption(format!("Radius {p}:"));
    }

    /// Handles `OnClick`.
    fn reset_button_click(&mut self, sender: &mut Button) {
        self.Picture().set_picture(Some(demo_image(480, 320)));
        self.ProgressBar1().set_position(0);
        self.show_checksum();
    }

    /// Handles `OnClick`: Nim fills the
    /// statistics and calls back with the most frequent words.
    fn analyze_button_click(&mut self, sender: &mut Button) {
        let text = self.InputMemo().text().replace("\r\n", "\n");
        let start = Instant::now();
        let (stats, top) = match (native::analyze(&text), native::top_words(&text, 10)) {
            (Ok(s), Ok(t)) => (s, t),
            (Err(e), _) | (_, Err(e)) => {
                self.StatusBar1()
                    .set_simple_text(format!("Nim failed: {e}"));
                return;
            }
        };
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        self.StatsLabel().set_caption(format!(
            "{} words ({} different, {:.1} letters on average), {} sentences, {} lines, {} characters.",
            stats.words, stats.unique_words, stats.avg_word_len, stats.sentences, stats.lines, stats.chars
        ));
        let list = self.TopWordsList();
        list.clear();
        for (word, count) in top {
            list.items_mut().add(format!("{count:>4}  {word}"));
        }
        self.StatusBar1()
            .set_simple_text(format!("Analyzed in {ms:.2} ms by {}.", native::nim_part()));
    }

    /// Handles `OnClick`: an unclosed code
    /// block is a Nim exception, which arrives as an `Err`.
    fn render_button_click(&mut self, sender: &mut Button) {
        let text = self.InputMemo().text().replace("\r\n", "\n");
        match native::render_html(&text) {
            Ok(html) => {
                self.OutputMemo().set_text(&html.replace('\n', "\r\n"));
                self.StatusBar1().set_simple_text(format!(
                    "Rendered {} bytes of HTML with {}.",
                    html.len(),
                    native::nim_part()
                ));
            }
            Err(e) => {
                self.OutputMemo()
                    .set_text(&format!("Nim could not render it:\r\n\r\n{e}"));
                self.StatusBar1()
                    .set_simple_text(format!("Error from Nim: {e}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::widgetsets::text::TextWidgetset;

    /// The form loads and every button does its work, through Zig and Nim
    /// when they were built in (the Rust fallbacks otherwise).
    #[test]
    fn every_button_works() {
        let mut app = App::lean(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        register_classes(&mut app.classes);
        register(&mut app.methods);
        let form = MainForm::create(&mut app).expect("the form loads");
        let click = |app: &mut App, name: &str| {
            let b = app.find::<Button>(form, name).unwrap();
            app.click(b.id());
        };
        let caption = |app: &App, name: &str| {
            app.find::<Label>(form, name)
                .map(|l| app[l].caption().to_string())
                .unwrap_or_default()
        };
        let status = |app: &App| {
            app.find::<StatusBar>(form, "StatusBar1")
                .map(|s| app[s].simple_text().to_string())
                .unwrap_or_default()
        };
        let pixels = |app: &App| {
            app.find::<ccl::extctrls::ImageControl>(form, "Picture")
                .and_then(|p| app[p].picture().map(|i| i.pixels.clone()))
                .unwrap()
        };

        let start = caption(&app, "ChecksumLabel");
        assert!(
            start.starts_with("CRC-32 of the 480 x 320 pixels: "),
            "{start}"
        );
        let original = pixels(&app);

        click(&mut app, "InvertButton");
        assert!(status(&app).starts_with("Invert: "), "{}", status(&app));
        assert_ne!(caption(&app, "ChecksumLabel"), start);
        click(&mut app, "InvertButton");
        assert_eq!(
            pixels(&app),
            original,
            "inverting twice gives the picture back"
        );
        assert_eq!(caption(&app, "ChecksumLabel"), start);

        click(&mut app, "GrayButton");
        assert!(
            pixels(&app).iter().all(|p| (p >> 16) & 0xFF == p & 0xFF),
            "gray: red = blue"
        );
        click(&mut app, "BlurButton");
        assert!(
            status(&app).starts_with("Blur (radius 4): "),
            "{}",
            status(&app)
        );
        let bar = app.find::<ProgressBar>(form, "ProgressBar1").unwrap();
        assert_eq!(
            app[bar].position(),
            100,
            "the callback moved the progress bar"
        );
        click(&mut app, "ResetButton");
        assert_eq!(pixels(&app), original);

        click(&mut app, "AnalyzeButton");
        assert!(
            caption(&app, "StatsLabel").contains(" words ("),
            "{}",
            caption(&app, "StatsLabel")
        );
        let list = app.find::<ListBox>(form, "TopWordsList").unwrap();
        assert_eq!(app[list].items().len(), 10);

        click(&mut app, "RenderButton");
        let out = app.find::<Memo>(form, "OutputMemo").unwrap();
        assert!(
            app[out].text().starts_with("<h1>Polyglot programming</h1>"),
            "{}",
            app[out].text()
        );

        // An unclosed code block: Nim's exception, shown as an error.
        let input = app.find::<Memo>(form, "InputMemo").unwrap();
        app[input].set_text("Intro\r\n\r\n```\r\nno end");
        click(&mut app, "RenderButton");
        assert!(
            status(&app).starts_with("Error from Nim: the code block opened at line 3"),
            "{}",
            status(&app)
        );
    }
}
