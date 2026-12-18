#!/usr/bin/env python3
"""Audit the test suite for slowness and repetition.

    python3 -I scripts/test-audit.py TIMINGS.jsonl [--repo DIR] [--out FILE] [--wall SECONDS] [--top N] [--notes FILE]

TIMINGS.jsonl is the output of `cargo nextest run --workspace --message-format libtest-json-plus`
(NEXTEST_EXPERIMENTAL_LIBTEST_JSON=1).  The sources are read from --repo (default: the folder above tools/).
The only file written is --out (default docs/reports/test-suite-efficiency.md); nothing else is created.

Reports: where the time goes (slowest tests and binaries, groups of tests, critical path), the number of test
binaries, tests run twice, tests with identical or near-identical bodies, helper fixtures called by many tests,
and fixed sleeps and polling waits in test code.
"""
import argparse
import collections
import hashlib
import json
import os
import re
import statistics
import sys

SKIP_DIRS = {"templates", "target", "node_modules"}  # templates: sources of generated projects, not run by nextest
SKIP_PATHS = ("crates/final-forge/assets/",)  # tutorial lessons: sample projects, not tests of this workspace
TEST_ATTR = re.compile(r"#\[\s*(?:tokio::|async_std::)?test\b[^\]]*\]")
FN_HEAD = re.compile(r"(?:pub\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+([A-Za-z_]\w*)")
SLEEP = re.compile(
    r"\bsleep\s*\(\s*(?:std::time::|time::)?Duration::(from_millis|from_secs|from_micros|from_secs_f64|from_secs_f32)"
    r"\s*\(\s*([0-9_.]+)"
)
EXPENSIVE = re.compile(
    r"open_ide|Ide::|App::new|App::with|TextWidgetset|create_from_template|Parser::new|Command::new|\.spawn\(|start_lsp|"
    r"open_project|temp_dir|tempdir|DesignSurface|Runtime::|install_package|tree_sitter|\bcargo\b|from_template"
)
TOOLS = ("ghc", "cabal", "nim", "zig", "gopls", "go build", "ocamlfind", "dune", "rust-analyzer", "clangd", "cargo", "craw-lsp")


# ---------------------------------------------------------------- reading Rust sources

def mask(src, keep_strings):
    """src with comments blanked and, unless keep_strings, string and char contents blanked (same length)."""
    out, i, n = [], 0, len(src)
    while i < n:
        c = src[i]
        two = src[i:i + 2]
        if two == "//":
            j = src.find("\n", i)
            j = n if j < 0 else j
            out.append(" " * (j - i)); i = j
        elif two == "/*":
            depth, j = 1, i + 2
            while j < n and depth:
                if src[j:j + 2] == "/*": depth += 1; j += 2
                elif src[j:j + 2] == "*/": depth -= 1; j += 2
                else: j += 1
            out.append(re.sub(r"[^\n]", " ", src[i:j])); i = j
        elif c == "r" and re.match(r'r#*"', src[i:i + 8]) and not (i and (src[i - 1].isalnum() or src[i - 1] == "_")):
            h = len(re.match(r"r(#*)", src[i:]).group(1))
            end = src.find('"' + "#" * h, i + 2 + h)
            j = n if end < 0 else end + 1 + h
            out.append(src[i:j] if keep_strings else re.sub(r"[^\n]", " ", src[i:j])); i = j
        elif c == '"':
            j = i + 1
            while j < n and src[j] != '"':
                j += 2 if src[j] == "\\" else 1
            j = min(j + 1, n)
            out.append(src[i:j] if keep_strings else '"' + re.sub(r"[^\n]", " ", src[i + 1:j - 1]) + '"'); i = j
        elif c == "'":
            m = re.match(r"'(?:\\.[^']*|[^\\'])'", src[i:i + 12])
            if m:
                out.append(src[i:i + m.end()] if keep_strings else "'" + " " * (m.end() - 2) + "'"); i += m.end()
            else:
                out.append(c); i += 1
        else:
            out.append(c); i += 1
    return "".join(out)


def block_end(code, open_idx):
    depth = 0
    for i in range(open_idx, len(code)):
        if code[i] == "{": depth += 1
        elif code[i] == "}":
            depth -= 1
            if depth == 0: return i
    return len(code) - 1


def functions(src):
    """(name, is_test, start_line, body_masked_with_strings, body_masked_no_strings) of every fn with a block."""
    plain, bare = mask(src, True), mask(src, False)
    test_heads = set()
    for m in TEST_ATTR.finditer(bare):
        head = FN_HEAD.search(bare, m.end())
        if head and "{" not in bare[m.end():head.start()]:
            test_heads.add(head.start())
    out = []
    for m in FN_HEAD.finditer(bare):
        brace = bare.find("{", m.end())
        semi = bare.find(";", m.end())
        if brace < 0 or (0 <= semi < brace):
            continue
        end = block_end(bare, brace)
        out.append((m.group(1), m.start() in test_heads, src.count("\n", 0, m.start()) + 1,
                    plain[brace:end + 1], bare[brace:end + 1]))
    return out


REPO_ROOT = [""]


def rust_files(repo):
    """Rust files of crates/ and packages/ (the code nextest runs), skipping hidden folders, assets and build output."""
    REPO_ROOT[0] = repo
    for top in ("crates", "packages"):
        yield from walk_rs(os.path.join(repo, top))


def walk_rs(base):
    for root, dirs, files in os.walk(base):
        dirs[:] = [d for d in dirs if d not in SKIP_DIRS and not d.startswith((".", "target"))]
        for f in files:
            full = os.path.join(root, f)
            if f.endswith(".rs") and not os.path.relpath(full, REPO_ROOT[0]).replace(os.sep, "/").startswith(SKIP_PATHS):
                yield full


def is_test_file(rel):
    parts = rel.split("/")
    base = parts[-1]
    return "tests" in parts[:-1] or base in ("tests.rs",) or base.endswith("_tests.rs")


# ---------------------------------------------------------------- timings

def load_timings(path):
    tests, started_bins = {}, set()
    for line in open(path, encoding="utf-8"):
        try:
            j = json.loads(line)
        except ValueError:
            continue
        if j.get("type") == "suite" and "nextest" in j:
            n = j["nextest"]
            started_bins.add((n["crate"], n["test_binary"]))
        if j.get("type") == "test" and j.get("event") in ("ok", "failed"):
            tests[j["name"]] = j["exec_time"]
    return tests, started_bins


def split_name(name):
    crate_bin, path = name.split("$", 1)
    crate, binary = crate_bin.split("::", 1) if "::" in crate_bin else (crate_bin, crate_bin)
    return crate, binary, path


def match_timing(timings_by_fn, rel, fn_name):
    cands = timings_by_fn.get(fn_name, [])
    stem = os.path.basename(rel)[:-3]
    if stem in ("mod", "main", "lib", "tests"):
        stem = os.path.basename(os.path.dirname(rel)) if stem == "mod" else stem
    narrowed = [c for c in cands if stem in c[0].split("::")]
    if rel.startswith("crates/"):
        crate = rel.split("/")[1]
        narrowed = [c for c in narrowed if c[1].startswith(crate)] or narrowed
    if len(narrowed) == 1: return narrowed[0]
    if not narrowed and len(cands) == 1: return cands[0]
    return None


# ---------------------------------------------------------------- analysis

def shingles(text, k=5):
    toks = re.findall(r"\w+|\S", text)
    return {hash(tuple(toks[i:i + k])) for i in range(max(len(toks) - k + 1, 0))}, len(toks)


def norm_ws(s):
    return re.sub(r"\s+", " ", s).strip()


def norm_lit(s):
    s = re.sub(r"\b[0-9][0-9_.]*(?:[a-z0-9]+)?\b", "0", s)
    return norm_ws(s)


def digest(s):
    return hashlib.md5(s.encode()).hexdigest()


class DSU:
    def __init__(self): self.p = {}
    def find(self, x):
        self.p.setdefault(x, x)
        while self.p[x] != x:
            self.p[x] = self.p[self.p[x]]; x = self.p[x]
        return x
    def union(self, a, b): self.p[self.find(a)] = self.find(b)


def collect(repo, timings):
    by_fn = collections.defaultdict(list)
    for name, t in timings.items():
        crate, binary, path = split_name(name)
        by_fn[path.split("::")[-1]].append((path, crate, binary, t, name))
    tests, helpers, sleeps = [], [], []
    for path in sorted(rust_files(repo)):
        rel = os.path.relpath(path, repo).replace(os.sep, "/")
        try:
            src = open(path, encoding="utf-8").read()
        except (UnicodeDecodeError, OSError):
            continue
        fns = functions(src)
        if not any(f[1] for f in fns) and not is_test_file(rel):
            continue
        for name, is_test, line, body, bare in fns:
            if not is_test:
                helpers.append((rel, name, bare))
                if is_test_file(rel): sleeps.extend(sleep_hits(rel, name, line, bare, False))
                continue
            m = match_timing(by_fn, rel, name)
            tests.append(dict(rel=rel, name=name, line=line, body=body, bare=bare,
                              time=m[3] if m else None, full=m[4] if m else None,
                              binary=(m[1], m[2]) if m else None))
            sleeps.extend(sleep_hits(rel, name, line, bare, True))
    return tests, helpers, sleeps


def in_loop(code):
    """Whether the end of `code` lies inside a `loop`, `while` or `for` block (by brace nesting; a heuristic)."""
    stack, start = [], 0
    for i, c in enumerate(code):
        if c in "{};":
            if c == "{":
                stack.append(bool(re.match(r"\s*(?:'\w+\s*:\s*)?(?:loop|while|for)\b", code[start:i])))
            elif c == "}" and stack:
                stack.pop()
            start = i + 1
    return any(stack)


def sleep_hits(rel, fn, line, bare, is_test):
    """Literal-duration sleeps in `bare` (the body with comments and string contents blanked, so sleeps inside string
    literals, such as child programs, never match)."""
    hits = []
    for m in SLEEP.finditer(bare):
        unit, val = m.group(1), float(m.group(2).replace("_", ""))
        ms = {"from_millis": val, "from_secs": val * 1000, "from_micros": val / 1000}.get(unit, val * 1000)
        before = bare[:m.start()]
        hits.append(dict(rel=rel, fn=fn, line=line + before.count("\n"), ms=ms, polling=in_loop(before), is_test=is_test))
    return hits


def exact_and_near(tests, min_tokens=40):
    groups_exact = collections.defaultdict(list)
    groups_lit = collections.defaultdict(list)
    for t in tests:
        if len(re.findall(r"\w+|\S", t["bare"])) < min_tokens: continue
        groups_exact[digest(norm_ws(t["body"]))].append(t)
        groups_lit[digest(norm_lit(t["bare"]))].append(t)
    exact = [g for g in groups_exact.values() if len(g) > 1]
    exact_ids = {id(x) for g in exact for x in g}
    lit = []
    for g in groups_lit.values():
        g = [x for x in g if id(x) not in exact_ids or len({digest(norm_ws(y["body"])) for y in g}) > 1]
        if len({digest(norm_ws(y["body"])) for y in g}) > 1: lit.append(g)
    # near: same crate, Jaccard >= 0.9 on 5-token shingles, not already exact/literal-only
    dsu, seen_lit, siblings = DSU(), {id(x) for g in lit for x in g}, []
    sh = {id(t): shingles(t["bare"]) for t in tests if len(re.findall(r"\w+|\S", t["bare"])) >= 60}
    bycrate = collections.defaultdict(list)
    for t in tests:
        if id(t) in sh and id(t) not in exact_ids and id(t) not in seen_lit:
            bycrate[t["rel"].split("/")[1] if t["rel"].startswith("crates/") else t["rel"].split("/")[0]].append(t)
    for ts in bycrate.values():
        ts.sort(key=lambda t: sh[id(t)][1])
        for i, a in enumerate(ts):
            sa, la = sh[id(a)]
            for b in ts[i + 1:]:
                sb, lb = sh[id(b)]
                if lb > la * 1.25: break
                j = len(sa & sb) / max(len(sa | sb), 1)
                if j >= 0.9: dsu.union(id(a), id(b))
                elif j >= 0.5 and min(la, lb) >= 150: siblings.append((j, a, b))
    clusters = collections.defaultdict(list)
    for ts in bycrate.values():
        for t in ts: clusters[dsu.find(id(t))].append(t)
    near = [g for g in clusters.values() if len(g) > 1]
    return exact, lit, near, siblings


# ---------------------------------------------------------------- report

def fmt(x): return f"{x:,.1f}"
def label(t): return f"`{t['rel']}` `{t['name']}`"


def saving(group):
    ts = sorted((t["time"] for t in group if t["time"] is not None), reverse=True)
    return sum(ts[1:]) if len(ts) > 1 else 0.0


def group_row(g):
    files = sorted({t["rel"] for t in g})
    names = ", ".join(f"`{t['name']}`" for t in sorted(g, key=lambda t: t["line"])[:6]) + (", ..." if len(g) > 6 else "")
    tot = sum(t["time"] or 0 for t in g)
    return f"| {len(g)} | {', '.join('`' + f + '`' for f in files[:3])}{' ...' if len(files) > 3 else ''} | {names} | {fmt(tot)} | {fmt(saving(g))} |"


def build_report(repo, timings, started_bins, wall, topn, notes=""):
    tests, helpers, sleeps = collect(repo, timings)
    allt = sorted(timings.items(), key=lambda kv: -kv[1])
    total = sum(timings.values())
    L = []
    w = L.append
    w("# Test suite efficiency report\n")
    w("Generated by `scripts/test-audit.py` from one measured nextest run; findings only, no test was changed.\n")
    w("## Summary\n")
    w(f"- {len(timings)} tests ran, {fmt(total)} s of test CPU time in total (sum of per-test times), against a measured "
      f"wall time of {fmt(wall)} s for the test phase." if wall else f"- {len(timings)} tests ran, {fmt(total)} s of summed per-test time.")
    w(f"- The slowest test takes {fmt(allt[0][1])} s: `{allt[0][0]}`. Nextest runs tests in parallel, so the wall time can never be "
      "shorter than that one test: it is the critical path.")
    top50 = sum(t for _, t in allt[:topn])
    w(f"- The {topn} slowest tests take {fmt(top50)} s, {100 * top50 / total:.0f}% of the summed time; the other "
      f"{len(timings) - topn} tests take {fmt(total - top50)} s together.")
    median = statistics.median(timings.values())
    fast = sum(1 for t in timings.values() if t < 0.1)
    w(f"- Median test: {median * 1000:.0f} ms; {fast} tests ({100 * fast / len(timings):.0f}%) finish in under 100 ms.\n")
    if notes: w(notes.rstrip() + "\n")

    w(f"## The {topn} slowest tests\n")
    w("| # | seconds | test |\n|--:|--:|---|")
    for i, (n, t) in enumerate(allt[:topn], 1):
        w(f"| {i} | {fmt(t)} | `{n}` |")
    w("")

    binaries = collections.defaultdict(lambda: [0, 0.0, 0.0])
    groups = collections.defaultdict(lambda: [0, 0.0])
    for n, t in timings.items():
        crate, binary, path = split_name(n)
        b = binaries[(crate, binary)]
        b[0] += 1; b[1] += t; b[2] = max(b[2], t)
        g = groups[(crate, binary, path.split("::")[0] if "::" in path else "(top level)")]
        g[0] += 1; g[1] += t
    w("## Where the time goes: binaries\n")
    w("Summed per-test seconds (CPU time across parallel processes, not wall time), and the longest single test per binary.\n")
    w("| binary | tests | summed s | share | longest test s |\n|---|--:|--:|--:|--:|")
    for (c, b), (n, s, mx) in sorted(binaries.items(), key=lambda kv: -kv[1][1])[:15]:
        w(f"| `{c}::{b}` | {n} | {fmt(s)} | {100 * s / total:.0f}% | {fmt(mx)} |")
    w("")
    w("## Where the time goes: groups of tests (file or module)\n")
    w("| binary | file or module | tests | summed s | share |\n|---|---|--:|--:|--:|")
    for (c, b, m), (n, s) in sorted(groups.items(), key=lambda kv: -kv[1][1])[:25]:
        w(f"| `{c}::{b}` | `{m}` | {n} | {fmt(s)} | {100 * s / total:.0f}% |")
    w("")

    # toolchain-bound tests
    heavy = [t for t in tests if t["time"] and t["time"] >= 20]
    w("## Toolchain-bound tests (20 s or more)\n")
    w("These build real programs with GHC, Go, Nim, Zig, OCaml or C++ toolchains, or start real language servers. They skip "
      "silently where the tool is missing, so their cost depends on the machine. Runtime builds share a lock and a cache "
      "(`crates/forge-kit/src/lang/capi.rs`: `.stamp`, `.lock`), so with many such tests started together, one builds the CCL runtime and "
      "the others wait for the lock: part of the times below is waiting, not work.\n")
    w("| seconds | test | tools named in the body |\n|--:|---|---|")
    for t in sorted(heavy, key=lambda t: -t["time"]):
        used = [x for x in TOOLS if x in t["bare"] or x in t["body"]]
        w(f"| {fmt(t['time'])} | {label(t)} | {', '.join(used) or '-'} |")
    ht = sum(t["time"] for t in heavy)
    w(f"\n{len(heavy)} tests, {fmt(ht)} s, {100 * ht / total:.0f}% of the summed time.\n")

    # binaries
    w("## Test binaries and link cost\n")
    direct = collections.defaultdict(list)
    for path in sorted(rust_files(repo)):
        rel = os.path.relpath(path, repo).replace(os.sep, "/")
        m = re.fullmatch(r"((?:crates|packages)/[^/]+)/tests/([^/]+)\.rs", rel)
        if m: direct[m.group(1)].append(m.group(2))
        m = re.fullmatch(r"((?:crates|packages)/[^/]+)/tests/([^/]+)/main\.rs", rel)
        if m: direct[m.group(1)].append(m.group(2) + " (folder, main.rs)")
    n_direct = sum(len(v) for v in direct.values())
    w(f"The run executed {len(started_bins)} test binaries with at least one test (unit-test binaries of each crate plus integration "
      f"binaries). Integration binaries come from `crates/*/tests`: each `.rs` file directly in a `tests/` folder, and each folder with a "
      f"`main.rs`, is its own crate and its own link ({n_direct} in `crates/` and `packages/` by source scan; "
      "`packages/*` are separate workspaces and not part of this run).\n")
    w("| crate | integration binaries | files |\n|---|--:|---|")
    for c, v in sorted(direct.items(), key=lambda kv: -len(kv[1])):
        w(f"| `{c}` | {len(v)} | {', '.join('`' + x + '`' for x in v)} |")
    w("\nThe project convention is one consolidated `tests/suite` binary per crate. Crates that break it: "
      + ", ".join(f"`{c}` ({len(v)})" for c, v in sorted(direct.items()) if len(v) > 1) + ".\n")

    # run twice
    w("## Tests that run twice\n")
    suite_names = {}
    for n, t in timings.items():
        crate, binary, path = split_name(n)
        suite_names.setdefault((crate, path.split("::", 1)[-1] if "::" in path else path), []).append((binary, t, n))
    dup = {k: v for k, v in suite_names.items() if len({b for b, _, _ in v}) > 1}
    shim = collections.defaultdict(list)
    for (crate, rest), v in dup.items():
        bins = tuple(sorted(b for b, _, _ in v))
        shim[(crate, bins)].append((rest, v))
    if not shim: w("None found.\n")
    for (crate, bins), items in shim.items():
        tsum = sum(t for _, v in items for b, t, _ in v if b != "suite")
        w(f"- `{crate}` binaries {', '.join('`' + b + '`' for b in bins)} both run {len(items)} test(s) with the same names: "
          f"{fmt(tsum)} s of summed time spent on the copy outside `suite` (CPU time; critical-path time only if those tests are on it).")
    w("")

    exact, lit, near, siblings = exact_and_near(tests)
    w("## Tests with identical bodies\n")
    w("Bodies equal after removing comments and collapsing whitespace (40 tokens or more). Saving = summed time of the group minus its slowest member (CPU time, upper bound).\n")
    if exact:
        w("| tests | files | names | summed s | saving s |\n|--:|---|---|--:|--:|")
        for g in sorted(exact, key=lambda g: -saving(g))[:30]: w(group_row(g))
    else: w("None found.")
    w("")
    w("## Tests that differ only in literals (table-driven candidates)\n")
    w("Same body once strings and numbers are replaced by placeholders. Saving as above (CPU time, upper bound: only the setup, not the cases, would be saved).\n")
    if lit:
        w("| tests | files | names | summed s | saving s |\n|--:|---|---|--:|--:|")
        for g in sorted(lit, key=lambda g: (-saving(g), -len(g)))[:40]: w(group_row(g))
    else: w("None found.")
    w("")
    w("## Near-identical tests (90% or more shared 5-token runs, same crate)\n")
    if near:
        w("| tests | files | names | summed s | saving s |\n|--:|---|---|--:|--:|")
        for g in sorted(near, key=lambda g: (-saving(g), -len(g)))[:40]: w(group_row(g))
    else: w("None found.")
    w("")

    w("## Sibling tests (50% to 90% shared 5-token runs, 150 tokens or more)\n")
    w("Not identical, but the same story told for different languages or widgets: candidates for one table-driven test with a per-case "
      "adapter, kept only where the cases still differ. Sorted by the faster test of the pair (CPU time that sharing the common part could at most save).\n")
    pairs = [(min(a["time"] or 0, b["time"] or 0), j, a, b) for j, a, b in siblings]
    w("| similarity | test A | test B | A s | B s |\n|--:|---|---|--:|--:|")
    for mn, j, a, b in sorted(pairs, key=lambda x: -x[0])[:20]:
        w(f"| {j:.2f} | {label(a)} | {label(b)} | {fmt(a['time'] or 0)} | {fmt(b['time'] or 0)} |")
    w("")

    # fixtures
    w("## Helpers that build an expensive fixture, called by many tests\n")
    w("A helper is expensive when its body (or a helper it calls in the same file) creates an IDE (`open_ide`), an app, a widgetset, "
      "a project from a template, a parser or a process. Per file: the tests that call one, their summed time, the fastest of them "
      "(a lower bound of one fixture's cost under the run's load) and (calls - 1) x that, the most a shared fixture could save (CPU "
      "time, rough upper bound; tests that mutate the fixture cannot share it, and making the fixture itself cheaper helps every test).\n")
    byfile = collections.defaultdict(dict)
    for r, n, bare in helpers: byfile[r][n] = bare
    expensive = set()
    for r, fns in byfile.items():
        hot = {n for n, b in fns.items() if EXPENSIVE.search(b)}
        grew = True
        while grew:
            grew = False
            for n, b in fns.items():
                if n not in hot and any(re.search(rf"\b{re.escape(h)}\s*\(", b) for h in hot):
                    hot.add(n); grew = True
        expensive |= {(r, n) for n in hot}
    perfile = collections.defaultdict(list)
    for t in tests:
        hit = any(r == t["rel"] and re.search(rf"\b{re.escape(n)}\s*[(:]", t["bare"]) for r, n in expensive if r == t["rel"])
        if hit and t["time"] is not None and t["time"] < 20: perfile[t["rel"]].append(t)
    rows = [(min(t["time"] for t in ts) * (len(ts) - 1), r, ts) for r, ts in perfile.items() if len(ts) >= 8]
    w("| file | tests | summed s | fastest s | median s | saving s (bound) |\n|---|--:|--:|--:|--:|--:|")
    for sv, r, ts in sorted(rows, key=lambda x: -x[0])[:30]:
        tt = [t["time"] for t in ts]
        w(f"| `{r}` | {len(ts)} | {fmt(sum(tt))} | {min(tt):.2f} | {statistics.median(tt):.2f} | {fmt(sv)} |")
    allrows = [(r, ts) for _, r, ts in rows]
    w(f"\n{len(allrows)} files with 8 or more such tests: {sum(len(ts) for _, ts in allrows)} tests, "
      f"{fmt(sum(t['time'] for _, ts in allrows for t in ts))} s summed; bound for sharing one fixture per file: {fmt(sum(sv for sv, _, _ in rows))} s over all of them (the table above lists only the 30 largest, so its rows add up to less).\n")
    slow_suite = sum(1 for n, t in timings.items() if n.startswith("final-forge::suite$") and t >= 1.0)
    n_suite = sum(1 for n in timings if n.startswith("final-forge::suite$"))
    w(f"In `final-forge::suite`, {slow_suite} of {n_suite} tests take 1 s or more: the distribution is bimodal (tests that never open an IDE "
      "take tens of milliseconds, the ones that call `final_forge::open_ide` start at about 1.5 s each under this run's load). "
      "That floor is the largest single repetition in the suite.\n")

    # sleeps
    w("## Fixed sleeps and polling waits in test code\n")
    ts_sleeps = [s for s in sleeps if not s["polling"]]
    poll = [s for s in sleeps if s["polling"]]
    fixed_total = sum(s["ms"] for s in ts_sleeps) / 1000
    w(f"{len(sleeps)} `sleep(Duration::...)` calls with a literal duration in test files or test functions: {len(ts_sleeps)} fixed "
      f"(heuristic: not inside a loop; {fmt(fixed_total)} s if each runs once) and {len(poll)} inside loops (polling; cost depends on the condition).\n")
    w("Fixed sleeps of 100 ms or more:\n")
    w("| ms | file | line | function |\n|--:|---|--:|---|")
    for s in sorted(ts_sleeps, key=lambda s: -s["ms"]):
        if s["ms"] >= 100: w(f"| {s['ms']:.0f} | `{s['rel']}` | {s['line']} | `{s['fn']}` |")
    w("\nPolling loops by file (count, longest single sleep in ms):\n")
    byfile = collections.defaultdict(list)
    for s in poll: byfile[s["rel"]].append(s["ms"])
    w("| file | polling sleeps | longest ms |\n|---|--:|--:|")
    for f, v in sorted(byfile.items(), key=lambda kv: -len(kv[1]))[:15]:
        w(f"| `{f}` | {len(v)} | {max(v):.0f} |")
    w("")
    unmatched = [t for t in tests if t["time"] is None]
    w("## Limits of the script\n")
    w(f"- {len(tests)} test functions were found in the sources; {len(tests) - len(unmatched)} were matched to a measured time and "
      f"{len(unmatched)} were not (ignored or feature-gated tests, tests of the `packages/` workspaces, and names shared by several "
      "files that cannot be told apart). Unmatched tests count as zero seconds in every sum above.")
    w("- Sleeps are read from literal `Duration::from_*` arguments outside strings and comments. Whether one is a polling wait is decided by "
      "whether it lies inside a `loop`, `while` or `for` block by brace nesting; a sleep in a closure called from a loop, or a fixed sleep "
      "after a loop body in the same block, can be labeled wrongly, so the fixed/polling split and its seconds are estimates.")
    w("- Similarity uses 5-token runs of the body with comments and string contents removed; it finds repetition in structure, "
      "not in what the assertions cover.\n")
    return "\n".join(L) + "\n"


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    ap = argparse.ArgumentParser()
    ap.add_argument("timings")
    ap.add_argument("--repo", default=os.path.dirname(here))
    ap.add_argument("--out", default=None)
    ap.add_argument("--wall", type=float, default=None)
    ap.add_argument("--top", type=int, default=50)
    ap.add_argument("--notes", default=None, help="markdown file with the reader's findings, inserted after the summary")
    a = ap.parse_args()
    timings, bins = load_timings(a.timings)
    if not timings:
        sys.exit("no test results in " + a.timings)
    out = a.out or os.path.join(a.repo, "docs", "reports", "test-suite-efficiency.md")
    notes = open(a.notes, encoding="utf-8").read() if a.notes else ""
    text = build_report(a.repo, timings, bins, a.wall, a.top, notes)
    with open(out, "w", encoding="utf-8") as f:
        f.write(text)
    print(f"wrote {out} ({len(text.splitlines())} lines)")


if __name__ == "__main__":
    main()
