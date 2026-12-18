# Narration style guide

The voice of both series is a calm, knowledgeable colleague teaching a new user. It explains what a feature is for and why it
exists, then shows how to use it. The narration is the chapter: write it first, then add the steps that show it.
`lint-narration.py` enforces the rules below; it runs before every synthesis and recording (`./run.sh <series> lint`).

## Rules

1. **Plain declarative sentences, present tense, second person.** "The Object Inspector shows the properties of the selected
   component. You change a value by clicking it and typing."
2. **One idea per sentence.** Average 12 to 22 words, never more than 28 (the linter fails a longer sentence). If a sentence needs
   a semicolon or two "and"s, split it.
3. **Why before how.** Say what problem the feature solves, then show it. For Craw chapters, state the problem and the design
   idea first, then demonstrate, then say what it costs.
4. **Concrete, specific nouns.** Name the pane, the menu, the property, the command, the file. Every line must name something from
   the chapter's `covers:` list (the linter checks the middle lines).
5. **No jokes, quips, puns, hype or flourishes.** Banned: magic, awesome, super, just, simply, boom, amazing, cool, easy, powerful,
   seamless, "let's", "dive in", "of course", "basically", "actually", exclamation marks, rhetorical questions.
6. **No filler transitions.** Do not start sentences with So, Now, Okay, Well, Alright, Anyway. Link ideas by their content:
   "The handler runs when you click the button." follows "Double-click the button."
7. **Open with what the viewer will be able to do.** The first line contains "you will" or "you can":
   "After this chapter you will be able to name every part of the window."
8. **Close with a one-sentence summary.** The last line starts "In summary," (or "In short," / "To summarize,"): one sentence
   that restates the idea to keep.
9. **Acknowledge limits honestly.** If a feature is experimental, approximate, slower, or missing on a platform, say so in a plain
   sentence, with the specific limit. Never promise what the demonstration does not show.
10. **Write for the ear.** Spell out what the voice would stumble on: read the Pronunciation section. Avoid more than one number or
    identifier per sentence. Refer to a key as "Control plus S" by writing `Ctrl+S`; the engine says it.
11. **US spelling** (color, analyze, canceled, center, dialog). The repository test `ccl::us_spelling` also covers these files.
12. **Pace: 140 to 155 words per minute.** Kokoro speaks fast; each series sets a speed that lands in this range. Do not write
    more than about 45 words for a step that takes 10 seconds on screen. Silence while something happens on screen is correct.

## Before and after

| Quip-centric (rejected) | In the voice of the series |
|---|---|
| "And boom! Just click the button and watch the magic happen!" | "Click the button. The handler runs and the label shows the new text." |
| "So, what is the Object Inspector? Great question!" | "The Object Inspector shows the properties and events of the selected component." |
| "Let's dive in and simply drop a button on the form." | "Click Button in the Tool Palette, then click the form to place it." |
| "This super powerful feature makes debugging a breeze." | "The debugger stops the program at a breakpoint and shows the values of the local variables." |
| "Craw is basically Rust but way easier, no more fighting the borrow checker!" | "Craw leaves out type annotations and ownership rules. Craw turns your program into Rust, and the Rust compiler compiles it." |
| "Of course, nothing's perfect, but hey, it works!" | "The untyped mode runs slower than typed code and slower than Rust you write by hand." |

## The arc of a chapter

Each chapter's narration follows five parts. Short chapters give some parts one sentence.

1. **Goal** (1 sentence): what the viewer can do afterwards. "After this chapter you will be able to add a database table to a form."
2. **Why** (1 to 3 sentences): the problem and the idea. For Craw: the problem, then the design choice.
3. **Demonstration** (the body): one sentence per step, spoken while the step happens; name what is on screen.
4. **Edge or limit** (1 to 2 sentences): what the feature does not do, where it is approximate, what to do instead.
5. **Summary** (1 sentence): "In summary, ..."

Example (the opening and closing of a chapter on the Object Inspector):

```text
say: After this chapter you will be able to read and change any property of a component.
say: A form is a set of components, and each component is described by its properties. The Object Inspector lists them.
...
say: The inspector shows only published properties, so a field you add to your own struct does not appear there.
say: In summary, the Object Inspector is where you read and set the properties and events of the selected component.
```

## Pronunciation

`pronounce.toml` converts the text before synthesis; the linter rejects anything still unpronounceable afterwards.

- **Abbreviations** are spelled out in the `[words]` table: R C L, I D E, sequel (SQL), jason (JSON). Add a word when you use a
  new one.
- **Key chords** are converted by rule: `Ctrl+Shift+N` is spoken "Control Shift N", `F9` "F 9". Write the chord in the text.
- **Menu paths**: ` > ` becomes ", then": `File > New Items` is "File, then New Items". `=>` is "leads to", `->` is "to".
- **File extensions** are converted by rule: `main.rs` is "main dot R S". Write file names in backticks or plain; the extension
  list is in `pronounce.toml`.
- **Code identifiers**: backticks are dropped, `snake_case` and `CamelCase` are split into words. Write short identifiers; describe
  long ones ("the click handler") instead of reading them.
- **Phoneme hints**: for a product word the model says wrongly, add `"word" = "ipa"` under `[phonemes]` (IPA as espeak reads it) or
  write `[word](/ipa/)` in the text.
- **Numbers**: write them as digits when short ("342"); spell out very large or ambiguous ones.

## Visual cues in the narration

Use the presentation steps to carry detail the voice should not read: a `callout:` for a label, `keys:` for a shortcut, a
`slide:` with a code card for a listing. The voice says what the viewer should look at ("the highlighted line"), not what is
written there.
