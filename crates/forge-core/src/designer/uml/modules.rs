//! Which modules a module diagram shows by default.  A crate's own modules
//! (`crate::a::b`), or a project's files (`proj::src::main`): the modules
//! that hold something or take part in an import, at the depth where there
//! are at most [`MAX_MODULES`] of them, folders standing for what is below
//! them when there would be more.

use std::collections::BTreeSet;

use crate::model::Model;

/// More boxes than this are not a diagram a reader can take in.
pub const MAX_MODULES: usize = 60;

/// The modules to show, and what was left out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModuleChoice {
    /// Module paths (or folder paths) to draw.
    pub elements: Vec<String>,
    /// Modules of the scope that hold something or take part in an import.
    pub real: usize,
    /// Drawn boxes that stand for several modules below them.
    pub folders: usize,
}

fn depth(p: &str) -> usize {
    p.split("::").count()
}

fn ancestor(p: &str, n: usize) -> String {
    p.split("::").take(n).collect::<Vec<_>>().join("::")
}

/// The modules of crate `krate` (`""`: every crate, one box each) to draw.
pub fn default_modules(model: &Model, krate: &str) -> ModuleChoice {
    if krate.is_empty() {
        let mut roots: Vec<String> = model
            .modules
            .iter()
            .filter(|m| depth(&m.path) == 1)
            .map(|m| m.path.clone())
            .collect();
        roots.dedup();
        if roots.is_empty() {
            let mut c: Vec<String> = model.modules.iter().map(|m| m.crate_name.clone()).collect();
            c.dedup();
            roots = c;
        }
        return ModuleChoice {
            real: roots.len(),
            elements: roots,
            folders: 0,
        };
    }
    let in_scope = |p: &str| p == krate || p.starts_with(&format!("{krate}::"));
    let mut used: BTreeSet<&str> = BTreeSet::new();
    for d in &model.module_deps {
        used.insert(d.from.as_str());
        used.insert(d.to.as_str());
    }
    let real: Vec<String> = model
        .modules
        .iter()
        .filter(|m| {
            in_scope(&m.path) && (m.types > 0 || m.functions > 0 || used.contains(m.path.as_str()))
        })
        .map(|m| m.path.clone())
        .collect();
    let n = real.len();
    if n == 0 {
        return ModuleChoice {
            elements: vec![krate.to_string()],
            real: 0,
            folders: 0,
        };
    }
    if n <= MAX_MODULES {
        return ModuleChoice {
            elements: real,
            real: n,
            folders: 0,
        };
    }
    // Too many: cut at the deepest level that fits.  The levels count from
    // below what every module shares (`proj::src`), the crate's root module
    // is always its own box.
    let root = krate.to_string();
    let rest: Vec<&String> = real.iter().filter(|p| **p != root).collect();
    let min_depth = rest.iter().map(|p| depth(p)).min().unwrap_or(1);
    let mut cp = 0;
    'outer: while cp + 1 < min_depth {
        let seg = rest[0].split("::").nth(cp);
        for p in &rest {
            if p.split("::").nth(cp) != seg {
                break 'outer;
            }
        }
        cp += 1;
    }
    let max_depth = rest.iter().map(|p| depth(p)).max().unwrap_or(1);
    let pick = |level: usize| -> BTreeSet<String> {
        let mut set: BTreeSet<String> = BTreeSet::new();
        if real.contains(&root) {
            set.insert(root.clone());
        }
        for p in &rest {
            set.insert(if depth(p) > level {
                ancestor(p, level)
            } else {
                (*p).clone()
            });
        }
        set
    };
    let mut chosen = pick(cp + 1);
    for level in (cp + 1..=max_depth).rev() {
        let set = pick(level);
        if set.len() <= MAX_MODULES {
            chosen = set;
            break;
        }
    }
    let folders = chosen
        .iter()
        .filter(|p| {
            real.iter()
                .any(|r| r != *p && r.starts_with(&format!("{p}::")))
        })
        .count();
    ModuleChoice {
        elements: chosen.into_iter().collect(),
        real: n,
        folders,
    }
}
