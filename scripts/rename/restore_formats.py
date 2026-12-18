#!/usr/bin/env python3
"""Puts back the old spelling of the names that live in users' projects (file-format identifiers,
not branding): the .rust-studio folder, the `rust-studio:` region markers in generated source,
rust-studio-installer.toml, the installer settings table and the AppId seed.  Renaming these
needs a read-old-write-new path; until then they stay as they were.

    python -I scripts/rename/restore_formats.py --dry-run | --apply
"""
import os, re, sys
from collections import Counter

SKIP_DIRS = {".git", "dist", "out", "stage", "node_modules", "__pycache__"}
SKIP_EXT = {".png", ".jpg", ".gif", ".ico", ".exe", ".dll", ".pdb", ".rlib", ".chm", ".zip", ".woff", ".woff2", ".ttf", ".bin", ".lock", ".pyc"}
RULES = [
    (re.compile(r"\.final-forge(?![A-Za-z0-9_])"), ".rust-studio"),         # the project folder (and metadata.final-forge)
    (re.compile(r"final-forge:"), "rust-studio:"),                            # region markers, the AppId seed
    (re.compile(r"final-forge-installer"), "rust-studio-installer"),         # rust-studio-installer.toml
    (re.compile(r'"final-forge", "installer"'), '"rust-studio", "installer"'),  # the settings table path
]


def allow(root):
    out = []
    for line in open(os.path.join(root, "scripts", "rename", "allow.txt"), encoding="utf-8"):
        line = line.split("#")[0].strip()
        if line:
            out.append(line)
    return out


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else "--dry-run"
    root = os.path.abspath(".")
    al = allow(root)
    per, files = Counter(), Counter()
    for dp, dns, fns in os.walk(root):
        dns[:] = [d for d in dns if d not in SKIP_DIRS and not d.startswith("target")]
        for fn in fns:
            full = os.path.join(dp, fn)
            rel = os.path.relpath(full, root).replace("\\", "/")
            if any(rel.startswith(a) for a in al) or os.path.splitext(fn)[1].lower() in SKIP_EXT:
                continue
            try:
                raw = open(full, "rb").read()
                text = raw.decode("utf-8")
            except (UnicodeDecodeError, OSError):
                continue
            new = text
            for rx, rep in RULES:
                new, n = rx.subn(rep, new)
                per[rx.pattern] += n
            if new != text:
                files[rel.split("/")[0]] += 1
                if mode == "--apply":
                    open(full, "wb").write(new.encode("utf-8"))
    for k, v in per.items():
        print("%6d  %s" % (v, k))
    print("files by top folder:", dict(files))


if __name__ == "__main__":
    main()
