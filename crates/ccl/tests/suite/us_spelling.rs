//! Guard: user-visible text uses US English spellings.
//!
//! Walks the tracked sources once and looks for British forms (colour, behaviour,
//! centre, grey, cancelled, licence, ...) in comments and string literals of `.rs`
//! files and in the text of markdown, toml, iss, yml, rfm and other text files.
//! Identifiers are never scanned (a word has to stand alone: `colour_picker` is
//! one token), and neither is text in `backticks` (it names an API).
//!
//! Legitimate exceptions go in `tests/data/us_spelling_allow.txt`
//! (`path<TAB>word<TAB>reason`; a path ending in `/` covers a folder, the word
//! `*` covers the whole file).  The en-GB locale resources and other products'
//! names belong there, not in the code.
use std::collections::{HashMap, HashSet};
use std::path::Path;

const SIMPLE: &[&str] = &[
    "acknowledgement",
    "ageing",
    "aluminium",
    "amongst",
    "analyse",
    "analysed",
    "analyser",
    "analysing",
    "artefact",
    "artefacts",
    "calibre",
    "cancelled",
    "cancelling",
    "catalogues",
    "centred",
    "centres",
    "centring",
    "cheque",
    "cheques",
    "cosy",
    "dialogue",
    "dialogues",
    "draught",
    "enrolment",
    "fibre",
    "fibres",
    "fuelled",
    "fulfil",
    "instalment",
    "jewellery",
    "judgement",
    "kerb",
    "labelled",
    "labelling",
    "learnt",
    "levelled",
    "levelling",
    "litre",
    "litres",
    "manoeuvre",
    "metre",
    "metres",
    "modelled",
    "modelling",
    "mould",
    "paralyse",
    "paralysed",
    "plough",
    "programme",
    "programmes",
    "sceptic",
    "signalled",
    "signalling",
    "spelt",
    "storey",
    "sulphur",
    "theatre",
    "travelled",
    "travelling",
    "tyre",
    "tyres",
    "whilst",
    "organiser",
    "recolour",
    "recoloured",
    "recolours",
    "behavioural",
    "behaviourally",
];
/// Stems that take the usual endings (colour, colours, coloured, colourful, ...).
const STEMS: &[&str] = &[
    "colour",
    "behaviour",
    "centre",
    "grey",
    "licence",
    "catalogue",
    "favour",
    "honour",
    "neighbour",
    "defence",
    "offence",
    "flavour",
    "armour",
    "labour",
    "odour",
    "humour",
    "rumour",
    "rigour",
    "vapour",
    "endeavour",
];
const STEM_ENDINGS: &[&str] = &[
    "", "s", "d", "ed", "ing", "ful", "less", "ly", "ish", "er", "ers", "able", "hood", "hoods",
    "ist", "ists", "scale", "ite", "ites",
];
/// `-ise` verbs (organis + e/es/ed/ing/er/ers/ation/ations).
const ISE: &[&str] = &[
    "organis",
    "authoris",
    "unauthoris",
    "initialis",
    "finalis",
    "serialis",
    "deserialis",
    "normalis",
    "optimis",
    "recognis",
    "prioritis",
    "deprioritis",
    "synchronis",
    "tokenis",
    "visualis",
    "utilis",
    "summaris",
    "capitalis",
    "minimis",
    "maximis",
    "randomis",
    "sanitis",
    "localis",
    "customis",
    "realis",
    "categoris",
    "apologis",
    "specialis",
    "generalis",
    "memoris",
    "centralis",
    "standardis",
    "stabilis",
    "mobilis",
    "virtualis",
    "materialis",
    "characteris",
    "rasteris",
    "vectoris",
    "italicis",
    "digitis",
    "harmonis",
    "equalis",
    "neutralis",
    "rationalis",
    "symbolis",
    "criticis",
    "colonis",
    "polaris",
    "socialis",
    "legalis",
    "emphasis",
    "familiaris",
    "modernis",
    "parameteris",
    "parametris",
    "anonymis",
    "pseudonymis",
    "stylis",
    "internalis",
    "externalis",
    "globalis",
    "canonicalis",
    "linearis",
    "atomis",
    "marshalis",
    "containeris",
    "factoris",
    "monetis",
    "pluralis",
    "scrutinis",
    "sympathis",
    "theoris",
    "idealis",
    "moralis",
    "nationalis",
    "hospitalis",
    "revitalis",
    "vandalis",
    "weaponis",
];
const ISE_ENDINGS: &[&str] = &["e", "es", "ed", "ing", "er", "ers", "ation", "ations"];
const PREFIXES: &[&str] = &[
    "dis", "un", "multi", "non", "semi", "mis", "pre", "auto", "sub", "over", "under",
];

fn denylist() -> HashSet<String> {
    let mut s: HashSet<String> = SIMPLE.iter().map(|w| w.to_string()).collect();
    for st in STEMS {
        for e in STEM_ENDINGS {
            s.insert(format!("{st}{e}"));
        }
    }
    for st in ISE {
        for e in ISE_ENDINGS {
            s.insert(format!("{st}{e}"));
        }
    }
    // The stems ending in e lose it before -ed/-ing/-able (centred, centring).
    s
}

fn is_british(set: &HashSet<String>, w: &str) -> bool {
    let lw = w.to_ascii_lowercase();
    if set.contains(&lw) {
        return true;
    }
    PREFIXES
        .iter()
        .any(|p| lw.strip_prefix(p).is_some_and(|rest| set.contains(rest)))
}

/// Where a position of a Rust line is: in a `//` comment, a string literal, or code.
fn rs_is_text(line: &str, pos: usize) -> bool {
    let b = line.as_bytes();
    let (mut i, mut in_str) = (0, false);
    while i < pos {
        let c = b[i];
        if in_str {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == b'"' {
                in_str = false;
            }
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            return true;
        } else if c == b'"' {
            in_str = true;
        } else if c == b'\'' && b.get(i + 2) == Some(&b'\'') {
            i += 2;
        }
        i += 1;
    }
    in_str
}

fn generic_is_text(line: &str, pos: usize, ext: &str) -> bool {
    let b = line.as_bytes();
    let (mut i, mut in_str) = (0, false);
    while i < pos {
        let c = b[i];
        if c == b'\\' && in_str {
            i += 2;
            continue;
        }
        if c == b'"' {
            in_str = !in_str;
        } else if !in_str
            && (c == b'#'
                || (c == b';' && ext == "scm")
                || (c == b'/' && matches!(b.get(i + 1), Some(b'/') | Some(b'*'))))
        {
            return true;
        }
        i += 1;
    }
    let t = line.trim_start();
    in_str || t.starts_with('*') || t.starts_with("--")
}

fn allowed(allow: &HashMap<String, Vec<String>>, rel: &str, word: &str) -> bool {
    let lw = word.to_ascii_lowercase();
    allow.iter().any(|(p, words)| {
        (p == rel || (p.ends_with('/') && rel.starts_with(p.as_str())))
            && words.iter().any(|w| w == "*" || *w == lw)
    })
}

fn walk(dir: &Path, root: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            let rel = p
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if name.starts_with("target")
                || name.starts_with('.')
                || name == "node_modules"
                || name == "dist-linux"
                || rel == "docs/out"
                || rel == "installer/stage"
            {
                continue;
            }
            walk(&p, root, out);
        } else {
            out.push(p);
        }
    }
}

#[test]
fn user_visible_text_uses_us_spellings() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut allow: HashMap<String, Vec<String>> = HashMap::new();
    let allow_text =
        std::fs::read_to_string(root.join("crates/ccl/tests/data/us_spelling_allow.txt"))
            .expect("crates/ccl/tests/data/us_spelling_allow.txt");
    for l in allow_text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
    {
        let f: Vec<&str> = l.split('\t').collect();
        assert!(
            f.len() >= 3 && !f[2].trim().is_empty(),
            "allowlist line needs path<TAB>word<TAB>reason: {l}"
        );
        allow
            .entry(f[0].to_string())
            .or_default()
            .push(f[1].to_ascii_lowercase());
    }
    let set = denylist();
    let mut files = Vec::new();
    walk(root, root, &mut files);
    let mut found: Vec<String> = Vec::new();
    for p in files {
        let rel = p
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "crates/ccl/tests/suite/us_spelling.rs"
            || rel.starts_with("crates/ccl/tests/data/us_spelling")
        {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let text_file = matches!(
            ext.as_str(),
            "md" | "markdown" | "txt" | "iss" | "yml" | "yaml" | "html" | "cmd" | "ps1"
        );
        let code_file = matches!(
            ext.as_str(),
            "rs" | "toml"
                | "rfm"
                | "ccls"
                | "craw"
                | "zig"
                | "go"
                | "nim"
                | "py"
                | "h"
                | "cpp"
                | "sh"
                | "scm"
                | "po"
                | "json"
        );
        if !text_file && !code_file {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            let b = line.as_bytes();
            let mut i = 0;
            while i < b.len() {
                if !b[i].is_ascii_alphabetic() {
                    i += 1;
                    continue;
                }
                let s = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                let word = &line[s..i];
                let standalone = (s == 0
                    || !(b[s - 1].is_ascii_alphanumeric() || b[s - 1] == b'_'))
                    && word.bytes().all(|c| c.is_ascii_alphabetic());
                if !standalone || !is_british(&set, word) || line[..s].matches('`').count() % 2 == 1
                {
                    continue;
                }
                let visible = if text_file {
                    true
                } else if ext == "rs" {
                    rs_is_text(line, s)
                } else if ext == "rfm" {
                    line[..s].matches('\'').count() % 2 == 1
                } else if ext == "po" {
                    line.starts_with("msgid") || line.starts_with('#')
                } else {
                    generic_is_text(line, s, &ext)
                };
                if visible && !allowed(&allow, &rel, word) {
                    found.push(format!(
                        "{rel}:{}: {word}   {}",
                        n + 1,
                        line.trim().chars().take(100).collect::<String>()
                    ));
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "British spellings in user-visible text ({} places). Use US English (color, behavior, center, gray, canceled, license ...), \
         or add the exception to tests/data/us_spelling_allow.txt with a reason:\n{}",
        found.len(),
        found.join("\n")
    );
}
