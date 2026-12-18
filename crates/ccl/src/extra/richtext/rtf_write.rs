//! The RTF writer: a document as RTF 1.9 that the reader here, WordPad and
//! Word open again (lists as `\pntext`/`\pn`, tables as `\trowd` rows,
//! hyperlinks as fields, pictures as hex).

use std::fmt::Write as _;

use super::model::*;

const LINK_COLOR: Rgb = (5, 99, 193);

/// The document as RTF.
pub fn write(doc: &RtfDoc) -> String {
    let mut fonts: Vec<String> = vec![String::from("Segoe UI")];
    let mut colors: Vec<Rgb> = Vec::new();
    let mut has_link = false;
    let collect =
        |p: &Para, fonts: &mut Vec<String>, colors: &mut Vec<Rgb>, has_link: &mut bool| {
            for r in &p.runs {
                if let Some(f) = &r.style.font
                    && !fonts.contains(f)
                {
                    fonts.push(f.clone());
                }
                for c in [r.style.color, r.style.back].into_iter().flatten() {
                    if !colors.contains(&c) {
                        colors.push(c);
                    }
                }
                *has_link |= plain_link_of(&r.style);
            }
        };
    for p in doc.paragraphs() {
        collect(p, &mut fonts, &mut colors, &mut has_link);
    }
    if has_link && !colors.contains(&LINK_COLOR) {
        colors.push(LINK_COLOR);
    }
    let mut out = String::from("{\\rtf1\\ansi\\ansicpg1252\\deff0\\uc1\n{\\fonttbl");
    for (i, f) in fonts.iter().enumerate() {
        let _ = write!(out, "{{\\f{i}\\fnil\\fcharset0 {};}}", escape(f));
    }
    out.push_str("}\n");
    if !colors.is_empty() {
        out.push_str("{\\colortbl ;");
        for (r, g, b) in &colors {
            let _ = write!(out, "\\red{r}\\green{g}\\blue{b};");
        }
        out.push_str("}\n");
    }
    out.push_str("{\\*\\generator CCL RichView;}\\viewkind4\n");
    let ctx = Ctx {
        fonts: &fonts,
        colors: &colors,
    };
    let mut numbers: Vec<(ListKind, u8, usize)> = Vec::new();
    for b in &doc.blocks {
        match b {
            Block::Para(p) => write_para(&mut out, p, &ctx, false, &mut numbers),
            Block::Table(t) => {
                for row in &t.rows {
                    out.push_str("\\trowd\\trgaph108\\trleft0");
                    for c in &row.cells {
                        if t.borders {
                            for side in ["t", "l", "b", "r"] {
                                let _ = write!(out, "\\clbrdr{side}\\brdrs\\brdrw10");
                            }
                        }
                        let _ = write!(out, "\\cellx{}", c.right);
                    }
                    out.push('\n');
                    for c in &row.cells {
                        let n = c.paras.len().max(1);
                        for (i, p) in c.paras.iter().enumerate() {
                            write_para(&mut out, p, &ctx, true, &mut numbers);
                            if i + 1 == n {
                                // The last paragraph of a cell ends with `\cell`, not `\par`.
                                if out.ends_with("\\par\n") {
                                    out.truncate(out.len() - 5);
                                }
                                out.push_str("\\cell\n");
                            }
                        }
                        if c.paras.is_empty() {
                            out.push_str("\\pard\\intbl\\cell\n");
                        }
                    }
                    out.push_str("\\row\n");
                }
                out.push_str("\\pard\n");
            }
        }
    }
    out.push('}');
    out
}

struct Ctx<'a> {
    fonts: &'a [String],
    colors: &'a [Rgb],
}

fn write_para(
    out: &mut String,
    p: &Para,
    cx: &Ctx,
    in_table: bool,
    numbers: &mut Vec<(ListKind, u8, usize)>,
) {
    out.push_str("\\pard");
    if in_table {
        out.push_str("\\intbl");
    }
    let f = &p.fmt;
    match f.align {
        TextAlign::Left => {}
        TextAlign::Center => out.push_str("\\qc"),
        TextAlign::Right => out.push_str("\\qr"),
        TextAlign::Justify => out.push_str("\\qj"),
    }
    for (k, v) in [
        ("li", f.left),
        ("fi", f.first),
        ("ri", f.right),
        ("sb", f.before),
        ("sa", f.after),
    ] {
        if v != 0 {
            let _ = write!(out, "\\{k}{v}");
        }
    }
    if f.line > 0.0 {
        let _ = write!(out, "\\sl{}\\slmult1", (f.line * 240.0).round() as i32);
    }
    for t in &f.tabs {
        let _ = write!(out, "\\tx{t}");
    }
    match &f.list {
        None => numbers.clear(),
        Some(l) => {
            let n = match numbers.last_mut() {
                Some((k, lv, n)) if *k == l.kind && *lv == l.level => {
                    *n += 1;
                    *n
                }
                _ => {
                    numbers.push((l.kind, l.level, 1));
                    1
                }
            };
            let marker = l.marker.clone().unwrap_or_else(|| list_marker(l.kind, n));
            let kind = match l.kind {
                ListKind::Bullet => "pnlvlblt",
                ListKind::Decimal => "pnlvlbody\\pndec",
                ListKind::LowerAlpha => "pnlvlbody\\pnlcltr",
                ListKind::UpperAlpha => "pnlvlbody\\pnucltr",
                ListKind::LowerRoman => "pnlvlbody\\pnlcrm",
                ListKind::UpperRoman => "pnlvlbody\\pnucrm",
            };
            let _ = write!(
                out,
                "{{\\pntext {}\\tab}}{{\\*\\pn\\{kind}\\pnstart{n}}}",
                escape(&marker)
            );
        }
    }
    // A group (the list marker) ends the control words by itself; otherwise a space does.
    if f.list.is_none() {
        out.push(' ');
    }
    for r in &p.runs {
        write_run(out, r, cx);
    }
    out.push_str("\\par\n");
}

fn write_run(out: &mut String, r: &Run, cx: &Ctx) {
    if let Some(pic) = &r.picture {
        write_picture(out, pic);
        return;
    }
    let s = &r.style;
    let link = s.link.as_deref();
    if let Some(url) = link {
        let target = url.strip_prefix('#').map_or_else(
            || format!("HYPERLINK \"{url}\""),
            |a| format!("HYPERLINK \\l \"{a}\""),
        );
        let _ = write!(
            out,
            "{{\\field{{\\*\\fldinst {{{}}}}}{{\\fldrslt ",
            escape(&target)
        );
    }
    out.push('{');
    let mark = out.len();
    // No `\f` for the control's font: readers use `\deff0`.
    if let Some(fi) = s
        .font
        .as_ref()
        .and_then(|f| cx.fonts.iter().position(|x| x == f))
    {
        let _ = write!(out, "\\f{fi}");
    }
    if s.size > 0.0 {
        let _ = write!(out, "\\fs{}", (s.size * 2.0).round() as i32);
    }
    for (on, w) in [
        (s.bold, "\\b"),
        (s.italic, "\\i"),
        (s.underline || plain_link_of(s), "\\ul"),
        (s.strike, "\\strike"),
    ] {
        if on {
            out.push_str(w);
        }
    }
    match s.script {
        1 => out.push_str("\\super"),
        -1 => out.push_str("\\sub"),
        _ => {}
    }
    // A link the file did not dress gets the usual blue and underline, for readers that do not draw links.
    let plain_link = plain_link_of(s);
    let color = if plain_link {
        Some(LINK_COLOR)
    } else {
        s.color
    };
    if let Some(c) = color
        && let Some(i) = cx.colors.iter().position(|x| *x == c)
    {
        let _ = write!(out, "\\cf{}", i + 1);
    }
    if let Some(i) = s.back.and_then(|c| cx.colors.iter().position(|x| *x == c)) {
        let _ = write!(out, "\\highlight{}", i + 1);
    }
    if s.hidden {
        out.push_str("\\v");
    }
    // The space ends the last control word (and is not text); with none, the text follows the brace.
    if out.len() > mark {
        out.push(' ');
    }
    for ch in r.text.chars() {
        match ch {
            '\\' | '{' | '}' => {
                out.push('\\');
                out.push(ch);
            }
            '\t' => out.push_str("\\tab "),
            '\n' => out.push_str("\\line "),
            '\u{a0}' => out.push_str("\\~"),
            c if (c as u32) < 32 => {}
            c if (c as u32) < 128 => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    let _ = write!(out, "\\u{}?", *u as i16);
                }
            }
        }
    }
    out.push('}');
    if link.is_some() {
        out.push_str("}}");
    }
}

fn plain_link_of(s: &CharStyle) -> bool {
    s.link.is_some() && s.color.is_none() && !s.underline
}

fn write_picture(out: &mut String, pic: &Picture) {
    let kind = match pic.format {
        PicFormat::Png => "\\pngblip",
        PicFormat::Jpeg => "\\jpegblip",
        PicFormat::Bitmap => "\\dibitmap0",
        PicFormat::Metafile => "\\wmetafile8",
    };
    let _ = write!(out, "{{\\pict{kind}");
    if pic.width > 0 {
        let _ = write!(out, "\\picwgoal{}", pic.width);
    }
    if pic.height > 0 {
        let _ = write!(out, "\\pichgoal{}", pic.height);
    }
    // The space ends the last control word: the hex digits that follow are data.
    out.push_str(" \n");
    for (i, b) in pic.data.iter().enumerate() {
        let _ = write!(out, "{b:02x}");
        if i % 40 == 39 {
            out.push('\n');
        }
    }
    out.push_str("\n}");
}

/// Escapes text for a place with no run (a font name, a marker).
fn escape(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        match ch {
            '\\' | '{' | '}' => {
                out.push('\\');
                out.push(ch);
            }
            c if (c as u32) < 128 => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    let _ = write!(out, "\\u{}?", *u as i16);
                }
            }
        }
    }
    out
}
