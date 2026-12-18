#!/usr/bin/env python3
"""Renames RCL (Rust Component Library) to CCL (Common Component Library): file contents and file names.

    python3 -I scripts/rename/ccl.py --root DIR --dry-run       # token table, counts and path renames, no writes
    python3 -I scripts/rename/ccl.py --root DIR --apply         # writes in place (make a backup or commit first)
    python3 -I scripts/rename/ccl.py --root DIR --git --apply   # only files git tracks or would track (Craw)

The word rules are in `classify`; `crates/final-forge/tests/suite/ccl_guard.rs` and the project upgrade
(`forge_kit::ccl_upgrade`) use the same ones.  Paths and tokens that keep the old name are in
`scripts/rename/ccl-allow.txt`, each with its reason.
"""
import argparse, os, re, subprocess, sys
from collections import Counter

SKIP_DIRS = {".git", "dist", "out", "stage", "node_modules", "__pycache__", ".ruff_cache"}
SKIP_EXT = {".png", ".jpg", ".jpeg", ".gif", ".ico", ".icns", ".exe", ".dll", ".pdb", ".rlib", ".chm", ".pdf",
            ".epub", ".zip", ".gz", ".xz", ".woff", ".woff2", ".ttf", ".otf", ".bin", ".lock", ".rmeta", ".o",
            ".a", ".lib", ".so", ".pyc", ".dex", ".mp4", ".webm", ".wav", ".mp3", ".vsix", ".apk", ".jar"}

# Lowercase continuations that are part of the name ("rclcache", ".rcls", "_rclass", "rclgo_...").
# Anything else after a lowercase "rcl" is another word ("rclick" is a right click).
LOWER_SUFFIX = {"s", "cache", "core", "form", "go", "hello", "ref", "path", "todo", "todotest", "ass", "mem"}
# Letters before "rcl" that still make it the name: librcl, dllrcl_stubs (OCaml), libHSrcl (GHC).
PREFIX = {"lib", "dll", "libHS"}
# "-lrcl", "-Drcl", "-DRCL_LIB": a compiler flag letter after "-".  "\nrcl", "\trcl", "\brcl": an escape.
FLAG_LETTERS, ESCAPE_LETTERS = set("lD"), set("ntbrf")
WHOLE_TOKENS = {"norcl": "noccl"}
CASES = {"rcl": "ccl", "RCL": "CCL", "Rcl": "Ccl"}

NAME_RX = re.compile(r"(?i)rcl")
PROSE = [
    (re.compile(r"Rust Component Library"), "Common Component Library"),
    (re.compile(r"rust component library"), "common component library"),
    (re.compile(r"\b([Aa])n (`?)(?=(?:RCL|rcl|Rcl)(?![a-z]))"), r"\1 \2"),  # "an RCL" -> "a CCL"
]


def load_allow(root):
    """(prefixes, tokens, literals by file) from ccl-allow.txt."""
    prefixes, tokens, literals = [], [], {}
    path = os.path.join(root, "scripts", "rename", "ccl-allow.txt")
    if not os.path.exists(path):
        return prefixes, tokens, literals
    for line in open(path, encoding="utf-8"):
        line = line.split(" #")[0].strip() if not line.startswith("#") else ""
        if not line:
            continue
        if line.startswith("token="):
            tokens.append(line[len("token="):])
        elif " :: " in line:
            f, lit = line.split(" :: ", 1)
            literals.setdefault(f.strip(), []).append(lit.strip())
        else:
            prefixes.append(line)
    return prefixes, tokens, literals


def classify(text, i):
    """True when the 'rcl' (any case) at text[i:i+3] is the library's name."""
    word = text[i:i + 3]
    if word not in CASES:
        return False
    j = i
    while j > 0 and text[j - 1].isascii() and text[j - 1].isalpha():
        j -= 1
    left, pre = text[j:i], text[j - 1] if j > 0 else ""
    k = i + 3
    while k < len(text) and text[k].isascii() and text[k].isalpha():
        k += 1
    right = text[i + 3:k]
    if left:
        ok = (word == "rcl" and left in PREFIX) or (len(left) == 1 and (
            (pre == "-" and left in FLAG_LETTERS) or (pre in "\\`" and pre and left in ESCAPE_LETTERS)))
        if not ok:
            return False
    if not right:
        return True
    if word == "RCL":
        return right[0].isupper()
    return right[0].isupper() or any(
        right == s or (right.startswith(s) and right[len(s)].isupper()) for s in LOWER_SUFFIX)


def transform(text, protected=()):
    masks = []

    def mask(m):
        masks.append(m.group(0))
        return "\x00%d\x00" % (len(masks) - 1)

    for p in protected:
        text = re.sub(re.escape(p), mask, text)
    for whole, new in WHOLE_TOKENS.items():
        text = re.sub(r"(?<![A-Za-z0-9_])%s(?![A-Za-z0-9_])" % whole, new, text)
    for rx, rep in PROSE:
        text = rx.sub(rep, text)
    out, last, n, seen = [], 0, 0, Counter()
    for m in NAME_RX.finditer(text):
        if classify(text, m.start()):
            out.append(text[last:m.start()])
            out.append(CASES[m.group(0)])
            last = m.end()
            n += 1
            seen[token_at(text, m.start())] += 1
    out.append(text[last:])
    text = "".join(out)
    text = re.sub("\x00(\\d+)\x00", lambda m: masks[int(m.group(1))], text)
    return text, n, seen


def token_at(text, i):
    j, k = i, i
    while j > 0 and (text[j - 1].isalnum() or text[j - 1] in "_-."):
        j -= 1
    while k < len(text) and (text[k].isalnum() or text[k] in "_-."):
        k += 1
    return text[j:k].strip("-.")


def kept_tokens(text):
    c = Counter()
    for m in NAME_RX.finditer(text):
        if not classify(text, m.start()):
            c[token_at(text, m.start())] += 1
    return c


def files_of(root, git):
    if git:
        out = subprocess.run(["git", "-C", root, "ls-files", "-co", "--exclude-standard", "-z"],
                             capture_output=True, check=True).stdout.decode()
        return [f for f in out.split("\0") if f and os.path.isfile(os.path.join(root, f))]
    res = []
    for dp, dns, fns in os.walk(root):
        dns[:] = [d for d in dns if d not in SKIP_DIRS and not d.startswith("target")]
        for fn in fns:
            res.append(os.path.relpath(os.path.join(dp, fn), root).replace("\\", "/"))
    return res


def new_path(rel, protected):
    return "/".join(transform(part, protected)[0] for part in rel.split("/"))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=".")
    ap.add_argument("--git", action="store_true", help="only files git tracks or would track")
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--apply", action="store_true")
    ap.add_argument("--report", help="write the token table here")
    a = ap.parse_args()
    if a.apply == a.dry_run:
        sys.exit("pick exactly one of --dry-run and --apply")
    root = os.path.abspath(a.root)
    prefixes, tokens, literals = load_allow(root)
    changed, total, renames = [], 0, []
    seen, kept = Counter(), Counter()
    for rel in sorted(files_of(root, a.git)):
        np = new_path(rel, tokens)
        if any(rel.startswith(p) or np.startswith(p) for p in prefixes):
            continue
        protected = tokens
        if np != rel:
            renames.append((rel, np))
        if os.path.splitext(rel)[1].lower() in SKIP_EXT:
            continue
        full = os.path.join(root, rel)
        try:
            raw = open(full, "rb").read()
            text = raw.decode("utf-8")
        except (UnicodeDecodeError, OSError):
            continue
        new, n, s = transform(text, protected)
        seen.update(s)
        kept.update(kept_tokens(new))
        if new != text:
            total += n
            changed.append(rel)
            if a.apply:
                with open(full, "wb") as f:
                    f.write(new.encode("utf-8"))
    print("%d replacements in %d files; %d paths to rename" % (total, len(changed), len(renames)))
    byd = Counter(r.split("/")[0] if "/" in r else "(root)" for r in changed)
    for k, v in byd.most_common():
        print("  %-16s %5d files" % (k, v))
    if a.report:
        with open(a.report, "w", encoding="utf-8") as f:
            f.write("## changed tokens\n")
            for k, v in sorted(seen.items(), key=lambda x: (-x[1], x[0])):
                f.write("%6d  %s\n" % (v, k))
            f.write("\n## kept tokens (other words, or listed in ccl-allow.txt)\n")
            for k, v in sorted(kept.items(), key=lambda x: (-x[1], x[0])):
                f.write("%6d  %s\n" % (v, k))
            f.write("\n## path renames\n")
            for o, n in renames:
                f.write("%s -> %s\n" % (o, n))
    if a.apply:
        # Files move one by one; folders left empty are removed in the final cleanup.
        for old, new in renames:
            os.makedirs(os.path.dirname(os.path.join(root, new)) or root, exist_ok=True)
            os.rename(os.path.join(root, old), os.path.join(root, new))

if __name__ == "__main__":
    main()
