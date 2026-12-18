#!/usr/bin/env python3
"""R0 inventory: list every occurrence of the old product name.

Read-only. Prints counts per class and per top-level folder, and writes the
per-file detail to scripts/rename/inventory.csv. Hits in scripts/rename/allow.txt
(one path-prefix per line, '#' starts a reason) are reported as allowed.

Usage: python -I scripts/rename/inventory.py [--root DIR]
"""
import argparse, csv, os, re, sys
from collections import Counter

PATTERNS = {
    "Rust Studio": r"Rust Studio",
    "RustStudio": r"RustStudio",
    "rust-studio": r"rust-studio",
    "rust_studio": r"rust_studio",
    "RUST_STUDIO": r"RUST_STUDIO",
    "Rust-Studio": r"Rust-Studio",
    "studio-crate": r"studio-(?:core|shell|lang)",
    "studio_crate": r"studio_(?:core|shell|lang)",
}
RX = re.compile("|".join("(?P<g%d>%s)" % (i, v) for i, (k, v) in enumerate(PATTERNS.items())))
NAMES = {"g%d" % i: k for i, k in enumerate(PATTERNS)}
SKIP_DIRS = {"target", "dist", ".git", "out", "stage", "node_modules"}
SKIP_EXT = {".png", ".jpg", ".gif", ".ico", ".exe", ".dll", ".pdb", ".rlib", ".chm", ".zip", ".woff", ".woff2", ".ttf", ".bin", ".lock"}


def classify(path, variant):
    p = path.replace("\\", "/")
    if p.startswith(("changes.md", "docs/superpowers/")):
        return "history"
    if p.startswith("installer/") or p.endswith((".cmd", ".ps1", ".iss")) or "build-" in p:
        return "installer/scripts"
    if p.startswith("scripts/"):
        return "installer/scripts"
    if p.startswith("docs/"):
        return "docs/help"
    if "/tests/" in "/" + p or p.startswith("tests/"):
        return "tests"
    if variant == "RUST_STUDIO":
        return "env var"
    if variant in ("studio-crate", "studio_crate", "rust-studio", "rust_studio"):
        return "identifier"
    if p.endswith("Cargo.toml"):
        return "identifier"
    return "user-visible or data path"


def load_allow(root):
    f = os.path.join(root, "scripts", "rename", "allow.txt")
    if not os.path.exists(f):
        return []
    out = []
    for line in open(f, encoding="utf-8"):
        line = line.split("#")[0].strip()
        if line:
            out.append(line)
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=".")
    root = ap.parse_args().root
    allow = load_allow(root)
    rows, by_class, by_folder, by_variant = [], Counter(), Counter(), Counter()
    allowed = 0
    for dp, dns, fns in os.walk(root):
        dns[:] = [d for d in dns if d not in SKIP_DIRS and not d.startswith("target")]
        for fn in fns:
            if os.path.splitext(fn)[1].lower() in SKIP_EXT:
                continue
            full = os.path.join(dp, fn)
            rel = os.path.relpath(full, root).replace("\\", "/")
            try:
                text = open(full, encoding="utf-8").read()
            except (UnicodeDecodeError, OSError):
                continue
            counts = Counter()
            for m in RX.finditer(text):
                counts[NAMES[m.lastgroup]] += 1
            if any(rel.startswith(a) for a in allow):
                allowed += sum(counts.values())
                continue
            # name hits in the file name itself count too
            for v, n in counts.items():
                cls = classify(rel, v)
                by_class[cls] += n
                by_folder[rel.split("/")[0] if "/" in rel else "(root)"] += n
                by_variant[v] += n
                rows.append((rel, v, n, cls))
    os.makedirs(os.path.join(root, "scripts", "rename"), exist_ok=True)
    with open(os.path.join(root, "scripts", "rename", "inventory.csv"), "w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(["file", "variant", "count", "class"])
        w.writerows(sorted(rows))
    print("Per class:");   [print("  %-28s %7d" % kv) for kv in by_class.most_common()]
    print("Per variant:"); [print("  %-28s %7d" % kv) for kv in by_variant.most_common()]
    print("Per top folder:"); [print("  %-28s %7d" % kv) for kv in by_folder.most_common()]
    print("Files with hits: %d; allowed hits skipped: %d" % (len({r[0] for r in rows}), allowed))
    return 1 if rows else 0


if __name__ == "__main__":
    sys.exit(main())
