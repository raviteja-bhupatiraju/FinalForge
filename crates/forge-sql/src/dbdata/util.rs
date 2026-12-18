//! Small value tools of the data viewer: a new UUID, JSON and XML made readable and checked,
//! hex and text, a hex dump, and the guess at what a cell holds.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

/// 16 bytes of this process's randomness (the standard library's seeded hasher over the
/// clock): enough for an identifier, not for secrets.
fn random_bytes() -> [u8; 16] {
    let mut out = [0u8; 16];
    let state = RandomState::new();
    for (i, chunk) in out.chunks_mut(8).enumerate() {
        let mut h = state.build_hasher();
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        h.write_usize(i);
        chunk.copy_from_slice(&h.finish().to_le_bytes());
    }
    out
}

/// A random (version 4) UUID, `xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx`.
pub fn uuid_v4() -> String {
    uuid_from(random_bytes())
}

/// A version 4 UUID from 16 bytes (the version and variant bits are set).
pub fn uuid_from(mut b: [u8; 16]) -> String {
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: Vec<String> = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        h[0..4].concat(),
        h[4..6].concat(),
        h[6..8].concat(),
        h[8..10].concat(),
        h[10..16].concat()
    )
}

/// Whether `text` is a UUID.
pub fn is_uuid(text: &str) -> bool {
    let t = text.trim();
    t.len() == 36
        && t.char_indices().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

/// `text` as indented JSON, or why it is not JSON.
pub fn format_json(text: &str) -> Result<String, String> {
    let v: serde_json::Value =
        serde_json::from_str(text.trim()).map_err(|e| format!("not valid JSON: {e}"))?;
    serde_json::to_string_pretty(&v).map_err(|e| e.to_string())
}

/// `text` on one line.
pub fn compact_json(text: &str) -> Result<String, String> {
    let v: serde_json::Value =
        serde_json::from_str(text.trim()).map_err(|e| format!("not valid JSON: {e}"))?;
    serde_json::to_string(&v).map_err(|e| e.to_string())
}

/// Whether `text` could be JSON worth formatting (an object or an array that parses).
pub fn looks_like_json(text: &str) -> bool {
    let t = text.trim();
    (t.starts_with('{') && t.ends_with('}') || t.starts_with('[') && t.ends_with(']'))
        && serde_json::from_str::<serde_json::Value>(t).is_ok()
}

/// XML with one element per line, indented by two spaces.  A light formatter (no validation of
/// names or entities), it checks that the tags balance.
pub fn format_xml(text: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut depth = 0usize;
    let mut stack: Vec<String> = Vec::new();
    let mut rest = text.trim();
    let mut after_text = false;
    while !rest.is_empty() {
        if let Some(i) = rest.find('<') {
            let (before, tag_start) = rest.split_at(i);
            let t = before.trim();
            if !t.is_empty() {
                // Text sits on the line of the tag that opened it.
                out.push_str(t);
                after_text = true;
            }
            let end = if tag_start.starts_with("<!--") {
                tag_start.find("-->").map(|e| e + 3)
            } else if tag_start.starts_with("<![CDATA[") {
                tag_start.find("]]>").map(|e| e + 3)
            } else {
                tag_start.find('>').map(|e| e + 1)
            }
            .ok_or("a tag is not closed")?;
            let tag = &tag_start[..end];
            let name = tag
                .trim_start_matches(['<', '/'])
                .split(|c: char| c.is_whitespace() || c == '>' || c == '/')
                .next()
                .unwrap_or("")
                .to_string();
            let closing = tag.starts_with("</");
            let self_closing =
                tag.ends_with("/>") || tag.starts_with("<?") || tag.starts_with("<!");
            if closing {
                let open = stack
                    .pop()
                    .ok_or_else(|| format!("</{name}> closes nothing"))?;
                if open != name {
                    return Err(format!("</{name}> closes <{open}>"));
                }
                depth = depth.saturating_sub(1);
                if !after_text {
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                    out.push_str(&"  ".repeat(depth));
                }
            } else {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(&"  ".repeat(depth));
            }
            out.push_str(tag);
            if closing || self_closing {
                out.push('\n');
                after_text = false;
            } else {
                stack.push(name);
                depth += 1;
                after_text = false;
            }
            rest = &tag_start[end..];
            // `<a>text</a>`: keep the text and the closing tag on the opening tag's line.
            if !closing
                && !self_closing
                && let Some(next) = rest.find('<')
                && !rest[..next].trim().is_empty()
                && rest[next..].starts_with("</")
            {
                out.push_str(rest[..next].trim());
                let close_end = rest[next..]
                    .find('>')
                    .map(|e| next + e + 1)
                    .ok_or("a tag is not closed")?;
                let close = &rest[next..close_end];
                let cname = close.trim_start_matches("</").trim_end_matches('>').trim();
                if stack.last().map(String::as_str) != Some(cname) {
                    return Err(format!(
                        "</{cname}> closes <{}>",
                        stack.last().cloned().unwrap_or_default()
                    ));
                }
                stack.pop();
                depth = depth.saturating_sub(1);
                out.push_str(close);
                out.push('\n');
                rest = &rest[close_end..];
            }
        } else {
            out.push_str(rest.trim());
            out.push('\n');
            break;
        }
    }
    if let Some(open) = stack.last() {
        return Err(format!("<{open}> is not closed"));
    }
    Ok(out.trim_end().to_string() + "\n")
}

/// Whether `text` looks like an XML document or fragment.
pub fn looks_like_xml(text: &str) -> bool {
    let t = text.trim();
    t.starts_with('<') && t.ends_with('>') && t.len() > 3
}

/// The bytes of a hex string (`0x...`, `\x...`, `X'...'` or plain digits; blanks ignored).
pub fn hex_to_bytes(text: &str) -> Result<Vec<u8>, String> {
    let t = text.trim();
    let t = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .or_else(|| t.strip_prefix("\\x"))
        .unwrap_or(t);
    let t = t
        .strip_prefix("X'")
        .or_else(|| t.strip_prefix("x'"))
        .map(|r| r.trim_end_matches('\''))
        .unwrap_or(t);
    let digits: Vec<char> = t.chars().filter(|c| !c.is_whitespace()).collect();
    if !digits.len().is_multiple_of(2) {
        return Err("a hex string has an even number of digits".into());
    }
    digits
        .chunks(2)
        .map(|p| {
            let s: String = p.iter().collect();
            u8::from_str_radix(&s, 16).map_err(|_| format!("{s} is not a hex byte"))
        })
        .collect()
}

pub fn bytes_to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The text a hex string holds (UTF-8, else lossy).
pub fn hex_to_text(hex: &str) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&hex_to_bytes(hex)?).into_owned())
}

pub fn text_to_hex(text: &str) -> String {
    bytes_to_hex(text.as_bytes())
}

/// A hex dump: offset, 16 bytes in hex, then as text.
pub fn hex_dump(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (n, line) in bytes.chunks(16).enumerate() {
        let hex: Vec<String> = line.iter().map(|b| format!("{b:02x}")).collect();
        let text: String = line
            .iter()
            .map(|&b| {
                if (0x20..0x7f).contains(&b) {
                    b as char
                } else {
                    '.'
                }
            })
            .collect();
        out.push_str(&format!(
            "{:08x}  {:<47}  {}\n",
            n * 16,
            hex.join(" "),
            text
        ));
    }
    out
}

/// What kind of picture a byte string is (by its first bytes), as a file extension.
pub fn image_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpg")
    } else if bytes.starts_with(b"GIF8") {
        Some("gif")
    } else if bytes.starts_with(b"BM") {
        Some("bmp")
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// How a viewer should show a cell's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Plain,
    Long,
    Json,
    Xml,
    Uuid,
    Hex,
}

/// The way to show `text` in the value viewer.
pub fn shape_of(text: &str) -> Shape {
    if looks_like_json(text) {
        Shape::Json
    } else if looks_like_xml(text) && format_xml(text).is_ok() {
        Shape::Xml
    } else if is_uuid(text) {
        Shape::Uuid
    } else if (text.starts_with("0x") || text.starts_with("\\x"))
        && text.len() > 4
        && hex_to_bytes(text).is_ok()
    {
        Shape::Hex
    } else if text.len() > 120 || text.contains('\n') {
        Shape::Long
    } else {
        Shape::Plain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uuid_has_its_shape_and_version() {
        let u = uuid_v4();
        assert!(is_uuid(&u), "{u}");
        assert_eq!(&u[14..15], "4");
        assert!(matches!(&u[19..20], "8" | "9" | "a" | "b"));
        assert_ne!(uuid_v4(), uuid_v4());
        assert_eq!(uuid_from([0; 16]), "00000000-0000-4000-8000-000000000000");
    }

    #[test]
    fn json_is_formatted_and_checked() {
        assert_eq!(
            format_json("{\"a\":[1,2],\"b\":null}").unwrap(),
            "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": null\n}"
        );
        assert!(format_json("{oops").unwrap_err().contains("not valid JSON"));
        assert_eq!(compact_json("{ \"a\" : 1 }").unwrap(), "{\"a\":1}");
        assert!(
            looks_like_json("[1, 2]") && !looks_like_json("[1, 2") && !looks_like_json("hello")
        );
    }

    #[test]
    fn xml_gets_one_element_a_line_and_unbalanced_xml_is_refused() {
        let x = format_xml("<a><b>1</b><c x=\"1\"/><d><e/></d></a>").unwrap();
        assert_eq!(
            x,
            "<a>\n  <b>1</b>\n  <c x=\"1\"/>\n  <d>\n    <e/>\n  </d>\n</a>\n"
        );
        assert!(format_xml("<a><b></a>").is_err());
        assert!(format_xml("<a>").unwrap_err().contains("not closed"));
    }

    #[test]
    fn hex_and_text_convert_both_ways() {
        assert_eq!(text_to_hex("Hi!"), "486921");
        assert_eq!(hex_to_text("0x486921").unwrap(), "Hi!");
        assert_eq!(hex_to_text("X'48 69 21'").unwrap(), "Hi!");
        assert!(hex_to_bytes("abc").is_err());
        assert!(hex_to_bytes("zz").is_err());
        let d = hex_dump(b"0123456789abcdefXYZ");
        assert!(d.starts_with("00000000  30 31 32"));
        assert!(d.contains("0123456789abcdef") && d.lines().count() == 2);
        assert_eq!(image_kind(&[0x89, b'P', b'N', b'G', 0]), Some("png"));
        assert_eq!(image_kind(b"plain"), None);
    }

    #[test]
    fn a_cell_is_shown_the_way_it_looks() {
        assert_eq!(shape_of("{\"a\":1}"), Shape::Json);
        assert_eq!(shape_of("<a><b/></a>"), Shape::Xml);
        assert_eq!(
            shape_of("123e4567-e89b-42d3-a456-426614174000"),
            Shape::Uuid
        );
        assert_eq!(shape_of("0xdeadbeef"), Shape::Hex);
        assert_eq!(shape_of("two\nlines"), Shape::Long);
        assert_eq!(shape_of("short"), Shape::Plain);
    }
}
