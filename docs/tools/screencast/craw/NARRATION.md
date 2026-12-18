# Craw narration guide (expert audience)

This replaces `../NARRATION.md` for the Craw series. The Final Forge series keeps the old guide.
The linter enforces the rules marked **[lint]**: `./run.sh craw lint NN`, or locally `python3 lint-narration.py craw NN`.
A chapter opts in with the header `style: expert`; a chapter without it still gets the old arc rules, plus these findings as warnings.
`python3 lint-narration.py craw all --measure` prints how AI-like the whole series is by these rules; it edits nothing.

## The listener

A programmer who knows Python and Rust well. They have written a trait, a closure and a comprehension today. They watch to learn
three things: what is different from what they know, what Craw costs, and where it will bite them. Everything else they can read.

1. **Never explain a concept they know.** No "a list is an ordered collection", no "a closure captures variables", no "a Result
   is either Ok or Err". Say how Craw's version differs from Python's and from Rust's, in one or two sentences, then show it.
2. **Name the equivalent.** "Python's `a[::-1]`", "what `?` does in Rust", "the NumPy trap in reverse". A comparison is worth
   more than a definition, and costs fewer words.
3. **Every claim about Python or Rust must be true.** Check it before it goes into a line, on dn1:
   `python3 -c '...'` (3.13, NumPy installed) and a scratch `rustc` file (debug and `-O`; overflow, `match` and `zip` all differ between
   the two). Every claim about Craw comes from the real output on the slide or from `craw repl`, `craw run` and `craw run --release`.
4. **Spend words on what is different:** semantics that differ from Python (`//` truncation, `%` sign, no bignums, tuples and lists
   as different patterns), what compiles differently from Rust (no exhaustiveness check, tagged values), what the transpiler
   emits, traps, trade-offs, and limits. State a limit plainly, with the value that shows it.
5. **Basic chapters are short comparisons.** Scalars, collections, strings, control flow, comprehensions, functions: 60 to 120
   seconds, or merged with a neighbor. Propose a merge in the plan; a merged chapter keeps the `feature:` ids of its parts.

## The voice

A working programmer who built this, showing a peer. Direct, specific, a little dry, with opinions ("I'd call that a rough edge",
"this one you'll hit once", "I wouldn't use it in a library"). Contractions are wanted: it's, doesn't, you'll, I'd. "I" and "we" are fine
where they come naturally. Uneven sentences: a four word one next to a twenty five word one. Numbers, names and values instead of
generalities: "about a megabyte", "minus nine quintillion", not "quite small" or "a very large number". Never sell.

## Shapes, not a template

No chapter needs a stated goal, a problem, idea, demo, limit, summary arc, "you will" opener or "In summary" closer. Open on the
thing itself and stop when the content stops. Some shapes that work, to rotate between chapters:

- **The surprising line first.** Show `-7 // 2` and its output, then say why Python readers will be wrong.
- **The question a Python or Rust programmer would ask**, asked once and answered by the code. ("Does a list match a tuple pattern?")
- **The comparison table**, one row each for Python, NumPy, Rust and Craw, then only the differences in words.
- **The trap chapter.** Run the failing case early; the explanation follows the error message.
- **What the transpiler emits.** Put the Rust on screen and say what it costs.
- **The short one.** A single idea, 60 seconds, no ending line at all.

End on the last true thing you have to say. Often that is a limit or a rough edge. Never a moral.

## What to remove [lint]

Each of these is an error in a `style: expert` chapter. The matched phrase is printed with the line.

| Class | Phrases |
|---|---|
| openers | "In this chapter / video", "Let's", "Now,", "Here,", "So,", "Next,", "Then,", "Okay,", "Welcome" |
| promises | "you will learn", "you will be able to", "by the end" |
| closers | "In summary", "To summarize", "To sum up", "In conclusion", "In short", "That's it", "and that's" |
| hedges | "Notice that", "Note that", "It's worth noting", "It is important to note", "Keep in mind", "Remember that", "as we've seen" |
| buzzwords | simply, just, easily, seamlessly, powerful, robust, elegant, flexible, flexibility, intuitive, under the hood, dive, journey, unlock, leverage, streamline, ecosystem, game changer, magic, comprehensive, straightforward (a code term in backticks is exempt) |
| contrast frame | "not just X, but Y", "not only X but also Y" |
| filler | "This means that", "In other words", essentially, basically, ultimately, fundamentally, significantly |
| stock phrases | "when it comes to", "a variety of", "a range of" |
| restating the slide | "as you can see", "on screen", "you can see" |
| punctuation | em dash, en dash, semicolon, parentheses, spaced hyphen, `--` (the voice cannot say them) |
| same frame | two consecutive lines that start with the same two words ("Craw lets you ... / Craw lets you ...") |

Warnings: three sentences in a row starting with the same word; more than 60 percent of the sentences between 12 and 20 words
(monotone); no contraction anywhere in a chapter of six or more sentences; more than two questions; a sentence over 28 words.
The old banned list (just, simply, magic, awesome, let's, basically, actually, of course ...) still applies, as do exclamation marks,
US spelling and the pronunciation check. Not lintable, so review for them: stock triplets ("fast, safe and ergonomic"), a rhetorical
question the narrator answers at once, a chapter that ends on a tidy moral, and a line that only says what the code obviously does.

## Before and after

Real lines from the old script, and what replaced them.

| Old | New |
|---|---|
| "After this video you will be able to say what problem Craw solves, and run one program three ways." | "A Rust program costs a lot to write. There's a type on every binding, lifetimes the moment a function returns a reference, and a compile before you see any output." |
| "Rust gives you speed and safety, and it asks for a lot in return." | (cut: the listener wrote the Rust) |
| "Craw is a high-level language that becomes Rust. You write short code, Craw translates it to Rust, and the Rust compiler produces the program. You keep Rust's speed and its libraries." | "It's a language that transpiles to Rust. The syntax is close to Python, type annotations are optional, and the generated code goes through rustc like any other crate." |
| "You keep Rust's speed" (not true of untyped Craw) | "Without annotations, Craw compiles to Rust that carries a tagged value for everything. That's slower than typed Craw, and a good deal slower than Rust you'd write yourself." |
| "Craw is experimental. Code without type annotations runs slower than typed code, and slower than Rust you write by hand." | "The costs are real." then the same facts, with the mechanism. |
| "In summary, Craw trades some of Rust's rigor for speed of writing, and keeps the way to Rust open." | "I'd reach for Craw where I'd have used Python, for scripts, tools and small forms, with Rust one inline block away. I'd stay with Rust for anything that lives for years or has a hot loop." |
| "Adding ten to every item of a list normally needs a loop, an empty result list and an append." | "Add two lists in Python and you get a longer list. Add them in NumPy and you get sums, but only because someone wrapped them in arrays." |
| "Three lines of loop bookkeeping hide a single idea: do the same thing to each element." | (cut: the slide shows the loop, and they know it) |
| "Broadcasting takes the first item of each list and adds them." / "The second pair of elements is added next." | (cut: four lines walking one addition) |
| "Broadcasting stretches a scalar, but it does not guess how to match lists of different lengths." | "Mismatched lengths are an error. Python's zip and Rust's zip both stop at the shorter list and say nothing, which is where a lot of quiet bugs come from." |
| "Seven divided by two is 3 in C, and 3.5 in Python." (a lecture on division) | "Double slash truncates toward zero, like Rust's integer division, so minus seven over two is minus three where Python says minus four." |
| "Craw has five scalar types, and each one has a literal form. Int is a 64-bit whole number, for example 7." (five lines, one per type) | "Five scalar types, and none of them will surprise you." |
| "This is the rule Rust uses, so Craw code and the Rust it becomes always agree." | "Percent keeps the sign of the dividend, again like Rust. Minus seven mod three is minus one. Python gives two." |
| "A function often has to look at the shape of a value and decide what to do." | "If you've written Python 3.10 match, you can read this." |
| "The output is identical to the nested version, and each shape is visible in one line of the program." | (cut: the output is on the slide) |
| "In summary, match and case describe the shape of the data you expect, and the first pattern that fits runs its body." | ends on the last limit: "A body on the same line as the case fails to parse too." |

## Hygiene for the voice

- No parentheses, dashes or semicolons in a `say:` line (the linter checks). Short clauses; read it aloud and breathe where the
  commas are. `//` in a line is the paragraph break, so write "double slash".
- Say symbols as words: "dot plus", "pipe forward", "the division sign". Backticks around a code term are dropped when spoken.
- One number or identifier per sentence where you can. Spell large numbers the way they are said ("minus nine quintillion"
  when the exact digits are on the slide).
- `pronounce.toml` still converts abbreviations and file names; add a word when you use a new one. US spelling.
- Rate: 140 to 155 words per minute. A short chapter is fine. Silence while something runs is right.

## Self-review checklist

1. Read each line aloud. Would a colleague say this at a whiteboard? If you wouldn't, rewrite it.
2. Delete a line if the slide already says it. Delete it if the output on screen says it.
3. Could a Python or Rust programmer have written the sentence you just explained? Delete it.
4. Does each claim about Python or Rust have a command you ran? Does each claim about Craw come from output you can point at?
5. Is there at least one opinion, one number and one limit in the chapter? Is the end the last true thing, not a summary?
6. Look at the last three chapters you wrote. Do they open and close the same way? Change the shape.
7. Run `./run.sh craw lint NN`. Zero errors, and read the warnings.
