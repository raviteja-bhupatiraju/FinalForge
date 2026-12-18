#!/usr/bin/env python3
"""Narration linter for the screencast scripts (see NARRATION.md).

    lint-narration.py <series> [NN[,NN..]|all]      lint the `say:` lines of chapters
    lint-narration.py <series> all --measure        count the style = "expert" rule hits per chapter (a report; edits nothing)
    lint-narration.py --spelling PATH [PATH..]      US-spelling check of files or folders (the ccl::us_spelling word lists)

Exit status 1 when there is any error.  Warnings do not fail.  Used by `run.sh <series> lint` and run automatically before
synthesis and recording (cast.py).  Checks, per narration line unless stated:
  banned words and patterns, exclamation marks, rhetorical or filler questions, filler openers (So, Now, Okay ...),
  sentences over 28 words (error) and chapter average outside 12-22 (warning), paragraphs (lines) without a concrete noun
  from the chapter's `covers:` list (the first and last line are exempt), opening sentence ("you will be able" / "you can")
  and closing summary ("in summary" ...), tokens still unpronounceable after pronounce.toml, British spellings, and the
  speaking rate (measured from the cached audio when there is some, else estimated; target 140-155 words per minute)."""
import re, sys, importlib.util
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]

BANNED = [r"magic(al|ally)?", r"awesome", r"super\b", r"super-\w+", r"just", r"simply", r"boom", r"amazing(ly)?", r"incredibl[ey]", r"cool",
          r"nifty", r"neat", r"wow", r"voil[aà]", r"gotcha", r"blazing(ly)?", r"game-?changer", r"supercharge[ds]?", r"no-brainer",
          r"a breeze", r"easy-peasy", r"piece of cake", r"dive in", r"dive into", r"buckle up", r"let's", r"lets\b", r"basically", r"actually",
          r"obviously", r"of course", r"you know", r"by the way", r"kind of", r"sort of", r"pretty (much|easy|simple)", r"delightful",
          r"fantastic", r"epic", r"killer", r"sweet\b", r"ninja", r"hack(y)?\b", r"under the hood", r"out of the box", r"seamless(ly)?",
          r"powerful", r"stunning", r"gorgeous", r"effortless(ly)?", r"quick and dirty", r"bells and whistles", r"say goodbye", r"fear not"]
OPENERS = r"^(so|now|alright|all right|okay|ok|well|anyway|right|and so|then|first off|next up)\b[, ]"
OPENING = r"\byou (will|can|should)\b"
CLOSING = r"\b(in summary|to summarize|in short|the main idea|the one idea|remember that|to sum up)\b"
# --- style = "expert" (craw/series.toml): the audience knows Rust and Python; human voice (craw/NARRATION.md).  Each entry: (regex, label).
EXPERT_TELLS = [
    (r"\bin this (chapter|video|lesson|part)\b", "opener"), (r"^let'?s\b", "opener"), (r"^(now|here|so|next|then|okay|alright),", "opener"), (r"^welcome\b", "opener"),
    (r"\byou('ll| will) (learn|be able to)\b", "you-will-learn"), (r"\bby the end\b", "you-will-learn"),
    (r"\b(in summary|to summarize|to sum up|in conclusion|in short)\b", "closer"), (r"\bthat'?s it\b", "closer"), (r"\band that'?s\b", "closer"),
    (r"\bnotice that\b", "hedge"), (r"\bnote that\b", "hedge"), (r"\bit'?s worth noting\b", "hedge"), (r"\bit is important to note\b", "hedge"),
    (r"\bkeep in mind\b", "hedge"), (r"\bremember that\b", "hedge"), (r"\bas we'?ve seen\b", "hedge"),
    (r"\b(simply|just|easily|seamless(ly)?|powerful|robust|elegant(ly)?|flexible|flexibility|intuitive(ly)?|under the hood|dive|journey|unlock(s|ed|ing)?|"
     r"leverag(e|es|ed|ing)|streamline[ds]?|ecosystem|game.?changer|magic(al|ally)?|comprehensive|straightforward)\b", "buzzword"),
    (r"\bnot (just|only)\b[^.]{0,60}\bbut\b", "not-just-but"), (r"\bnot only\b[^.]{0,60}\bbut also\b", "not-just-but"),
    (r"\b(this means that|in other words|essentially|basically|ultimately|fundamentally|significantly)\b", "filler"),
    (r"\bwhen it comes to\b", "stock-phrase"), (r"\b(a variety of|a range of)\b", "stock-phrase"),
    (r"\bas you can see\b", "restates-slide"), (r"\b(on|on the) screen\b", "restates-slide"), (r"\byou can see\b", "restates-slide"),
    (r"[\u2014\u2013;()]| - |--", "punctuation"),
]
IPA_OK = re.compile(r"\[[^\]]+\]\(/[^/]+/\)")

def load_cast():
    spec = importlib.util.spec_from_file_location("cast", HERE / "cast.py")
    m = importlib.util.module_from_spec(spec); sys.modules.setdefault("cast", m); spec.loader.exec_module(m); return m

def sentences(text):
    return [s for s in re.split(r"(?<=[.!?])\s+|\s//\s", text.strip()) if s.strip()]

def wordlist(s):
    return re.findall(r"[A-Za-z0-9][A-Za-z0-9'-]*", s)

def covers_of(ch):
    return [c.strip().lower() for c in re.split(r"[,;]", ch.meta.get("covers", "")) if c.strip()]

# ---------------------------------------------------------------------------------------------------- US spelling
def us_denylist():
    """The word lists of crates/ccl/tests/suite/us_spelling.rs (parsed from it, so the two never disagree)."""
    src = (REPO / "crates/ccl/tests/suite/us_spelling.rs")
    if not src.exists():
        return set(), []
    t = src.read_text()
    def arr(name):
        m = re.search(rf"const {name}: &\[&str\] = &\[(.*?)\];", t, re.S)
        return re.findall(r'"([^"]*)"', m.group(1)) if m else []
    simple, stems, se, ise, ie, pre = (arr(n) for n in ("SIMPLE", "STEMS", "STEM_ENDINGS", "ISE", "ISE_ENDINGS", "PREFIXES"))
    s = set(simple)
    s |= {a + b for a in stems for b in se}
    s |= {a + b for a in ise for b in ie}
    return s, pre

def british(words, deny, pre, w):
    lw = w.lower()
    return lw in deny or any(lw.startswith(p) and lw[len(p):] in deny for p in pre)

def spelling_errors(path, text, deny, pre):
    out = []
    for n, line in enumerate(text.splitlines(), 1):
        plain = re.sub(r"`[^`]*`", " ", line)
        for m in re.finditer(r"(?<![\w.\-/])[A-Za-z]+(?![\w\-/])", plain):
            if british(None, deny, pre, m.group(0)):
                out.append((n, m.group(0)))
    return out

def check_spelling(paths):
    deny, pre = us_denylist()
    errs = 0
    exts = {".md", ".markdown", ".txt", ".toml", ".py", ".sh", ".cast", ".json", ".yml", ".yaml"}
    files = []
    for p in map(Path, paths):
        files += [f for f in sorted(p.rglob("*")) if f.is_file()] if p.is_dir() else [p]
    for f in files:
        if f.suffix.lower() not in exts or "/out/" in str(f).replace("\\", "/") and f.suffix == ".json" and False:
            continue
        for n, w in spelling_errors(f, f.read_text(errors="ignore"), deny, pre):
            print(f"{f}:{n}: error british-spelling '{w}'"); errs += 1
    print(f"spelling: {len(files)} files, {errs} problem(s)")
    return errs

# ---------------------------------------------------------------------------------------------------- narration
def unpronounceable(spoken):
    """Tokens that Kokoro would stumble on, found in the text after pronounce.toml has been applied."""
    bad = []
    for tok in re.findall(r"\S+", IPA_OK.sub(" ", spoken)):
        t = tok.strip(".,;:!?()\"'")
        if not t: continue
        if re.search(r"[A-Za-z]", t) is None:
            if re.fullmatch(r"[\d,.%$:-]+|[\d]+(st|nd|rd|th)", t): continue
            bad.append(t); continue
        if re.search(r"[_/\\<>=|+*#@{}\[\]^~`]", t): bad.append(t); continue
        if re.search(r"\.\w{1,6}$", t) and not re.fullmatch(r"[A-Za-z]+\.", tok): bad.append(t); continue
        if re.fullmatch(r"[A-Z]{2,}s?", t): bad.append(t); continue
        if re.search(r"[A-Za-z]\d|\d[A-Za-z]", t) and not re.fullmatch(r"\d+(st|nd|rd|th|s|k|K)", t): bad.append(t); continue
        if re.search(r"[a-z][A-Z]", t): bad.append(t); continue
    return bad

def series_style(ch):
    """The series' `style` key (series.toml next to the chapters folder); '' for the IDE series."""
    import tomllib
    try: return tomllib.loads((ch.path.parent.parent / "series.toml").read_text()).get("style", "")
    except Exception: return ""

def first_words(s, n=2):
    return " ".join(re.findall(r"[a-z']+", s.lower())[:n])

def expert_findings(says):
    """[(line, code, message, severity)] for the AI-tell rules and the rhythm rules (severity 'e' error, 'w' warning)."""
    out, all_sent = [], []
    for st in says:
        t = re.sub(r"`[^`]*`", " ", st.args)                # words in backticks are code terms: exempt
        for s in sentences(t):
            low = s.lower().strip()
            for pat, label in EXPERT_TELLS:
                m = re.search(pat, low)
                if m: out.append((st.line, label, f"'{m.group(0).strip()}' ({label}): say it plainly or cut it", "e"))
            all_sent.append((st.line, s.split()[0].lower().strip(",.") if s.split() else "", len(wordlist(s))))
    for a, b in zip(says, says[1:]):
        if first_words(a.args) and first_words(a.args) == first_words(b.args):
            out.append((b.line, "same-frame", f"consecutive lines both start '{first_words(b.args)}'", "e"))
    for i in range(len(all_sent) - 2):
        if all_sent[i][1] and all_sent[i][1] == all_sent[i + 1][1] == all_sent[i + 2][1]:
            out.append((all_sent[i + 2][0], "same-start", f"three sentences in a row start with '{all_sent[i][1]}'", "w")); 
    if len(all_sent) >= 6:
        mid = sum(1 for _, _, n in all_sent if 12 <= n <= 20) / len(all_sent)
        if mid > 0.6: out.append((0, "monotone", f"{mid:.0%} of the sentences are 12 to 20 words long: vary the rhythm (short ones, long ones)", "w"))
        if not any("'" in s.args for s in says) : out.append((0, "no-contractions", "no contraction in the whole chapter (it's, doesn't, you'll): read it aloud", "w"))
    qs = sum(s.args.count("?") for s in says)
    if qs > 2: out.append((0, "questions", f"{qs} questions: rhetorical questions the narrator answers are an AI tell", "w"))
    return out

def lint_chapter(ch, cfg=None, narrator=None, quiet=False, measure=False):
    """Returns (errors, warnings) as lists of (line, code, message).  With a series style `expert`, a chapter whose header says `style: expert`
    is held to the AI-tell rules as errors (and not to the old arc: goal, 'you will', 'In summary'); the other chapters of that series get the
    same findings as warnings so they still render.  `measure=True` counts every finding as an error for every chapter (a report)."""
    errs, warns = [], []
    says = [s for s in ch.steps if s.verb == "say"]
    series_exp = series_style(ch) == "expert"
    exp = measure or (series_exp and ch.meta.get("style") == "expert")
    cov = covers_of(ch)
    if not says:
        return errs, warns
    if not cov:
        warns.append((0, "covers", "no `covers:` header: the concrete-noun check is skipped"))
    deny, pre = us_denylist()
    all_sent, total_words = [], 0
    for i, st in enumerate(says):
        t = st.args; ln = st.line
        low = t.lower()
        if "!" in t: errs.append((ln, "exclamation", "no exclamation marks"))
        if "?" in t and not exp: errs.append((ln, "question", "no rhetorical or filler questions; state the point"))
        plain_low = re.sub(r"`[^`]*`", " ", low)                  # words in backticks are code terms: exempt, but reported
        for pat in BANNED:
            m = re.search(rf"(?<![\w-]){pat}(?![\w-])", plain_low)
            if m: errs.append((ln, "banned", f"'{m.group(0)}' is not in the voice of the series (write a code term in backticks)"))
            for code in re.findall(r"`([^`]*)`", low):
                if re.search(rf"(?<![\w-]){pat}(?![\w-])", code): warns.append((ln, "exempt", f"'{code}' is a banned word but is exempt as a code term"))
        for s in sentences(t):
            if re.match(OPENERS, s.lower()) and not exp: errs.append((ln, "filler-opener", f"sentence starts with a filler transition: '{' '.join(s.split()[:2])}'"))
            n = len(wordlist(s))
            all_sent.append(n)
            if n > 28: (warns if exp else errs).append((ln, "long-sentence", f"{n} words (limit 28): '{s[:50]}...'"))
        for w in wordlist(re.sub(r"`[^`]*`", " ", t)):
            if british(None, deny, pre, w): errs.append((ln, "british", f"'{w}': use the US spelling"))
        sp = narrator.spoken(t) if narrator else t
        bad = unpronounceable(re.sub(r"\s//\s", " ", sp))      # `//` is the paragraph break, not a token
        if bad: errs.append((ln, "unpronounceable", f"add to pronounce.toml: {', '.join(sorted(set(bad))[:6])}"))
        if 0 < i < len(says) - 1 and cov and not exp:
            hit = any(re.search(rf"\b{re.escape(c)}", low) or (len(c.split()) > 1 and len(c.split()[-1]) >= 5 and re.search(rf"\b{re.escape(c.split()[-1])}", low))
                      for c in cov)
            if not hit: errs.append((ln, "no-concrete-noun", "no item of `covers:` is named in this paragraph"))
        total_words += len(wordlist(t))
    if series_exp:
        for ln, code, msg, sev in expert_findings(says):
            if exp: (errs if sev == "e" else warns).append((ln, code, msg))
            else: warns.append((ln, "expert-" + code, msg))
    if not exp and not re.search(OPENING, says[0].args.lower()):
        errs.append((says[0].line, "opening", "the first line must say what the viewer will be able to do ('you will be able to ...')"))
    if not exp and not re.search(CLOSING, says[-1].args.lower()):
        errs.append((says[-1].line, "closing", "the last line must be a one-sentence summary ('In summary, ...')"))
    if not exp and len(says[-1].args.split(". ")) > 2 and len(sentences(says[-1].args)) > 2:
        warns.append((says[-1].line, "closing-long", "the summary should be one sentence"))
    if all_sent:
        avg = sum(all_sent) / len(all_sent)
        if not exp and not 12 <= avg <= 22: warns.append((0, "avg-sentence", f"average sentence is {avg:.1f} words (aim for 12 to 22)"))
    # speaking rate
    secs, measured = None, False
    if narrator and cfg:
        try:
            import soundfile as sf
            ds = []
            for st in says:
                p = narrator.cache / f"{narrator.key(st.args)}.wav"
                if not p.exists(): ds = None; break
                ds.append(sf.info(str(p)).duration)
            if ds: secs, measured = sum(ds) + 0.45 * (len(ds) - 1), True
        except Exception:
            pass
    if secs is None:
        est = float((cfg or {}).get("voice", {}).get("estimated_wpm", 150))
        secs = total_words / est * 60
    wpm = total_words / secs * 60 if secs else 0
    tag = "measured" if measured else "estimated"
    if wpm > 160: errs.append((0, "rate", f"{wpm:.0f} words per minute ({tag}); target 140-155: slow the voice or shorten lines"))
    elif wpm > 155 or wpm < 135: warns.append((0, "rate", f"{wpm:.0f} words per minute ({tag}); target 140-155"))
    ch.lint_info = dict(words=total_words, seconds=round(secs), wpm=round(wpm), measured=measured)
    return errs, warns

def report(ch, errs, warns):
    for ln, code, msg in sorted(errs + [(l, c, m) for l, c, m in warns], key=lambda x: x[0]):
        sev = "error" if (ln, code, msg) in errs else "warning"
        print(f"{ch.path.name}:{ln}: {sev} {code}: {msg}")

def main():
    a = sys.argv[1:]
    if a and a[0] == "--spelling":
        sys.exit(1 if check_spelling(a[1:]) else 0)
    if not a: sys.exit(__doc__)
    cast = load_cast()
    series = a[0]; which = a[1] if len(a) > 1 and not a[1].startswith("--") else "all"
    measure = "--measure" in a
    cfg = cast.settings(series)
    try:
        import voice as vmod
        narrator = vmod.Narrator(cfg["voice"], series, cast.SC / "models", cast.SC / "cache" / "tts")
    except Exception:
        narrator = None
    nerr = 0; rules = {}; tot = [0, 0, 0]
    for ch in cast.chapters_of(series, which):
        errs, warns = lint_chapter(ch, cfg, narrator, measure=measure)
        if measure:
            for _, code, _ in errs + warns: rules[code] = rules.get(code, 0) + 1
            info = getattr(ch, "lint_info", {}); legacy = {"opening", "closing", "no-concrete-noun", "closing-long", "avg-sentence", "question"}
            e = [x for x in errs if x[1] not in legacy]; w = [x for x in warns if x[1] not in legacy]
            tot[0] += len(e); tot[1] += len(w); tot[2] += info.get("words", 0)
            print(f"{ch.path.name:<58} {len(e):>3} errors {len(w):>3} warnings {info.get('words', 0):>5} words  (" + ", ".join(sorted({x[1] for x in e}))[:80] + ")")
            continue
        report(ch, errs, warns)
        info = getattr(ch, "lint_info", {})
        print(f"{ch.path.name}: {len(errs)} error(s), {len(warns)} warning(s); {info.get('words', 0)} words, about {info.get('seconds', 0)} s, "
              f"{info.get('wpm', 0)} wpm ({'measured' if info.get('measured') else 'estimated'})")
        nerr += len(errs)
    if measure:
        print(f"\nTOTAL: {tot[0]} errors, {tot[1]} warnings in {tot[2]} words ({tot[0] / max(1, tot[2]) * 1000:.1f} errors per 1000 words)")
        print("by rule: " + ", ".join(f"{k} {v}" for k, v in sorted(rules.items(), key=lambda kv: -kv[1])))
        sys.exit(0)
    sys.exit(1 if nerr else 0)

if __name__ == "__main__":
    main()
