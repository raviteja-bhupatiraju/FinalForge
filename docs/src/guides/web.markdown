# HTML, CSS and JavaScript

Final Forge edits web pages, style sheets and scripts with the same
language-server features Rust has: completion, hover, signature help,
diagnostics in the editor and the Problems pane, go to definition
(<kbd>F12</kbd>), find references, rename, formatting and document
symbols. <kbd>F9</kbd> shows a page in the browser or runs a Node.js
program.

| Language | Files | Language server |
|---|---|---|
| HTML | `.html` `.htm` `.xhtml` | `vscode-html-language-server` (CSS and JavaScript inside the page included) |
| CSS | `.css` `.scss` `.less` | `vscode-css-language-server` |
| JavaScript and TypeScript | `.js` `.mjs` `.cjs` `.jsx` `.ts` `.mts` `.cts` `.tsx` | TypeScript 7's `tsc --lsp`, else `typescript-language-server` |
| JSON | `.json` `.jsonc` | `vscode-json-language-server` |
| Emmet (optional, in HTML and CSS) | | `emmet-language-server` (VS Code's own Emmet engine) |

## Installing the language servers

The servers are npm packages, so they need [Node.js](https://nodejs.org).
**Tools > Install Web Language Servers** runs

```text
npm install --global vscode-langservers-extracted typescript
```

and shows its output in the Output pane. When it finishes, the servers
start for the files you have open. The first time you open a web file
whose server is missing, a bar over the editor offers to install it
(Node.js first, when it is missing too); **Don't Ask Again** turns the
offer off. See
[Setting up the languages](building-running.markdown#setting-up-the-languages).

Final Forge looks for the servers on the `PATH` and in npm's global
folder (`npm prefix -g`, `%APPDATA%\npm` on Windows). To use another
server, or another `node`, set it under **Tools > Options > Languages**.
A server's box takes a command line, for example
`typescript-language-server --stdio`.

From TypeScript 7 on, the TypeScript compiler is itself the language
server for JavaScript and TypeScript. With an older TypeScript, install
`typescript-language-server` as well.

Emmet is optional: without `emmet-language-server` everything else
works, only abbreviations are not offered. To leave Emmet off although
it is installed, set the environment variable `FINAL_FORGE_NO_EMMET`.

## Editing HTML

These are the same servers VS Code ships, and Final Forge uses them the
way VS Code does, so HTML editing behaves as you know it:

| You do | You get | From |
|---|---|---|
| Type `<div>` | `</div>` appears after the caret | HTML server (`html/autoInsert`) |
| Type `</` | the end tag of the open element is completed | HTML server (`html/autoInsert`) |
| Type `class=` | `class=""` with the caret between the quotes; <kbd>Tab</kbd> leaves them | HTML server (`html/autoInsert`) |
| Rename a start tag's name | the end tag's name changes with it | HTML server (linked editing) |
| Type `<`, a name in a tag, `="`, `&` | completion of elements, attributes, attribute values and entities | HTML server |
| Type in a `<style>` element or a `style=""` attribute | CSS completion, hover and diagnostics | HTML server (embedded CSS) |
| Type in a `<script>` element | JavaScript completion, signature help and diagnostics | HTML server (embedded JavaScript) |
| Type `ul>li*3`, `div.card`, `!` | the Emmet expansion in the completion list; <kbd>Tab</kbd> or <kbd>Enter</kbd> expands it (`!` is a page's boilerplate) | Emmet server |
| Rest the mouse on an element or attribute | its MDN documentation | HTML server |
| Put the caret on a tag | the matching tag is highlighted | HTML server |
| <kbd>Ctrl</kbd>+Click on an `href` or `src` | the file opens (a web address opens in the browser) | HTML server (document links) |
| <kbd>Enter</kbd> between `<div>` and `</div>` | an indented line, the end tag below | editor |
| <kbd>Ctrl</kbd>+<kbd>/</kbd> | `<!-- -->` around the lines; `//` in a `<script>`, `/* */` in a `<style>` | editor |
| <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F</kbd> / <kbd>Ctrl</kbd>+<kbd>K</kbd> <kbd>Ctrl</kbd>+<kbd>F</kbd> | format the page / the selection (`<script>` and `<style>` too) | HTML server |
| <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>Right</kbd> / <kbd>Left</kbd> | expand / shrink the selection: attribute, element, parent element | HTML server (selection ranges) |
| <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>O</kbd> | the page's outline, to jump to an element | HTML server |
| <kbd>F2</kbd> on a tag | renames the element (both tags) | HTML server |

`<` is not paired automatically (the closing tag comes when you type
`>`), and quotes and brackets are paired as in VS Code. Folding follows
the elements.

CSS, SCSS and Less get completion as you type (`:` asks for property
values), hover with MDN links, validation and lint warnings, go to
definition of custom properties, rename, formatting, quick fixes
(<kbd>Ctrl</kbd>+<kbd>.</kbd>), Emmet (`m10` becomes `margin: 10px;`) and
a color swatch before each color. JavaScript and TypeScript get the
TypeScript server's completion (with auto-imports), signature help,
rename, quick fixes and refactorings, organize imports and formatting.

## Seeing the page

<kbd>F9</kbd> serves the page and opens it in your browser (see below).
Save, then reload the browser to see the change: nothing is cached.

## Projects

A folder with a `package.json`, `jsconfig.json` or `tsconfig.json` is a
JavaScript project. HTML and CSS files need no project: their servers use
the open folder, or else the file's own folder. **File > New Items** has
these templates; the first four are the starting points every language has
(a browser has no CCL form, so the Application is an empty page and the Button and
Event Demo a page with a button, a label and a click handler):

| Template | What you get | F9 |
|---|---|---|
| **Web: Application** | an empty page titled `Form1`: `index.html`, `style.css`, `app.js` (an ES module), and a `jsconfig.json` that type-checks `app.js` (`checkJs`) | serves the folder and opens `index.html` in the browser |
| **Web: Button and Event Demo** | that page with `#Button1` (*Click me*) and `#Label1` (*Ready*); the click handler in `app.js` counts the clicks | the same |
| **Web: Console Application** | Node.js: a `package.json` whose `start` script runs `index.js` (first argument, exit code) | `npm start` in a terminal tab |
| **Web: Library** | an ES module package (`src/index.js`) with `test/index.test.js` | `npm test` runs `node --test` |
| **Web: Greeting Page (HTML, CSS, JavaScript)** | a page with a greeting form and a counter button | serves the folder |

## F9 on web files

- **An HTML file in the editor**: Final Forge serves its folder on a local
  address (`http://127.0.0.1:<port>/`) and opens the page in your browser.
  If the page is inside the open project, the whole project folder is
  served. ES modules, `fetch` and other features that don't work from
  `file://` work here. Nothing is cached, so reloading the browser shows
  your latest save. **Run > Stop Web Servers** stops the servers. They also
  stop when Final Forge exits.
- **A JavaScript project**: if its `package.json` has a `start` script,
  F9 runs `npm start` in a terminal tab. Otherwise, if it has an
  `index.html`, F9 serves the project and opens that page.
- **A JavaScript file outside any project**: F9 runs it with `node` in a
  terminal tab.

In a Rust, Nim or Zig project, F9 builds and runs that project as usual,
unless the editor shows an HTML file.
