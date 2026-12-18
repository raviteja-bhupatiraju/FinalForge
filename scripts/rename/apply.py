#!/usr/bin/env python3
"""Applies the Rust Studio -> Final Forge text rename (R1-R5, the mechanical part).

    python -I scripts/rename/apply.py --dry-run            # counts and path renames, no writes
    python -I scripts/rename/apply.py --apply --backup DIR # copies each changed file to DIR first

Not touched: scripts/rename/allow.txt prefixes (history, the brand files, the
migration code), build output (target*, dist, stage, out), binaries.
The repository folder (code/RustStudio) and the dn1 folders (RustStudio-winbuild)
are protected: tools and notes are keyed by those paths.
"""
import argparse, os, re, shutil, sys
from collections import Counter

SKIP_DIRS = {".git", "dist", "out", "stage", "node_modules", "__pycache__"}
TEXT_EXT = None  # decided by decoding: a file that is not UTF-8 is skipped
SKIP_EXT = {".png", ".jpg", ".gif", ".ico", ".exe", ".dll", ".pdb", ".rlib", ".chm", ".zip", ".woff", ".woff2", ".ttf", ".bin", ".lock", ".rmeta", ".o", ".a", ".lib", ".pyc"}

PROTECT = [
    re.compile(r"(?i)code[\\/]+RustStudio(?![A-Za-z])"),  # the repository folder, any slash style
    re.compile(r"RustStudio-winbuild"),                    # the dn1 working folder
    re.compile(r"RustStudio-Setup-0\.1\.0"),               # the old installers, kept as they are
]
RULES = [
    (re.compile(r"(?<![A-Za-z0-9_])studio-(core|shell|lang)"), r"forge-\1"),
    (re.compile(r"(?<![A-Za-z0-9_])studio_(core|shell|lang)"), r"forge_\1"),
    (re.compile(r"RUST_STUDIO"), "FINAL_FORGE"),
    (re.compile(r"Rust-Studio"), "Final-Forge"),
    (re.compile(r"Rust Studio"), "Final Forge"),
    (re.compile(r"RustStudio"), "FinalForge"),
    (re.compile(r"rust-studio"), "final-forge"),
    (re.compile(r"rust_studio"), "final_forge"),
]
NAME_RULES = [("RustStudio", "FinalForge"), ("rust-studio", "final-forge"), ("rust_studio", "final_forge")]


def load_allow(root):
    out = []
    for line in open(os.path.join(root, "scripts", "rename", "allow.txt"), encoding="utf-8"):
        line = line.split("#")[0].strip()
        if line:
            out.append(line.replace("\\", "/"))
    return out


def transform(text):
    masks = []
    def mask(m):
        masks.append(m.group(0))
        return "\x00%d\x00" % (len(masks) - 1)
    for p in PROTECT:
        text = p.sub(mask, text)
    n = 0
    for rx, rep in RULES:
        text, k = rx.subn(rep, text)
        n += k
    text = re.sub("\x00(\\d+)\x00", lambda m: masks[int(m.group(1))], text)
    return text, n, len(masks)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=".")
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--apply", action="store_true")
    ap.add_argument("--backup")
    a = ap.parse_args()
    if a.apply == a.dry_run:
        sys.exit("pick exactly one of --dry-run and --apply")
    if a.apply and not a.backup:
        sys.exit("--apply needs --backup DIR")
    root = os.path.abspath(a.root)
    allow = load_allow(root)
    changed, total, protected = [], 0, 0
    renames = []
    for dp, dns, fns in os.walk(root):
        dns[:] = [d for d in dns if d not in SKIP_DIRS and not d.startswith("target")]
        for fn in fns:
            full = os.path.join(dp, fn)
            rel = os.path.relpath(full, root).replace("\\", "/")
            if any(rel.startswith(x) for x in allow):
                continue
            if any(o in fn for o, _ in NAME_RULES):
                renames.append(rel)
            if os.path.splitext(fn)[1].lower() in SKIP_EXT:
                continue
            try:
                raw = open(full, "rb").read()
                text = raw.decode("utf-8")
            except (UnicodeDecodeError, OSError):
                continue
            new, n, pr = transform(text)
            protected += pr
            if n and new != text:
                total += n
                changed.append(rel)
                if a.apply:
                    bk = os.path.join(a.backup, rel)
                    os.makedirs(os.path.dirname(bk), exist_ok=True)
                    shutil.copy2(full, bk)
                    crlf = b"\r\n" in raw
                    with open(full, "wb") as f:
                        f.write(new.encode("utf-8"))
    print("%d replacements in %d files; %d protected hits left alone" % (total, len(changed), protected))
    byd = Counter(r.split("/")[0] if "/" in r else "(root)" for r in changed)
    for k, v in byd.most_common():
        print("  %-14s %5d files" % (k, v))
    print("paths to rename: %d" % len(renames))
    for r in sorted(renames)[:80]:
        print("  ", r)
    # file and folder renames are a separate step (rename_paths.py) after the content is done


if __name__ == "__main__":
    main()
