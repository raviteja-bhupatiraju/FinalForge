// Checks the built help's search from the page script itself: loads
// docs/out/html/assets/search-index.js and app.js with a stand-in
// document, then runs queries and checks their best results.
//
//   node docs/tools/check-search.js
"use strict";
const fs = require("fs");
const path = require("path");
const vm = require("vm");

// Loads one help set (a folder with assets/search-index.js and app.js) into its own context.
function load(dir) {
  const el = () => ({ addEventListener() {}, classList: { toggle() {}, add() {}, remove() {}, contains() { return false; } }, querySelector() { return null; }, querySelectorAll() { return []; }, appendChild() {}, setAttribute() {}, getAttribute() { return null; }, hasAttribute() { return false; }, innerHTML: "", contains() { return false; } });
  const body = el();
  body.getAttribute = (n) => (n === "data-root" ? "" : n === "data-page" ? "index.html" : null);
  const sandbox = {
    window: {},
    document: { body, documentElement: el(), head: el(), getElementById: () => null, createElement: el, addEventListener() {}, activeElement: { tagName: "BODY" } },
    localStorage: { getItem: () => null, setItem() {} },
    location: { search: "", hash: "" },
  };
  sandbox.window.matchMedia = () => ({ matches: false });
  sandbox.window.addEventListener = () => {};
  vm.createContext(sandbox);
  vm.runInContext(fs.readFileSync(path.join(dir, "assets", "search-index.js"), "utf8"), sandbox);
  vm.runInContext(fs.readFileSync(path.join(dir, "assets", "app.js"), "utf8"), sandbox);
  return sandbox.window;
}
const html = path.join(__dirname, "..", "out", "html");
const sets = { ide: load(html), ccl: load(path.join(html, "ccl")) };

// query -> a page that must be among the first `within` results.
const cases = [
  // the Final Forge help

  ["anchors", "guides/form-designer.html", 3],
  ["installer", "guides/packaging.html", 2],
  ["inherited form", "guides/form-inheritance.html", 2],
  ["mcp", "guides/ai-assistant.html", 2],
  ["class diagram", "guides/model-views.html", 2],
  ["debugger", "guides/debugging.html", 2],
  ["shortcut", "guides/keyboard-shortcuts.html", 5],
  ["anch", "guides/form-designer.html", 3],
  ["new project", "guides/getting-started.html", 5],
];
// the CCL documentation (its own index)
const cclCases = [
  ["button", "components/Button.html", 1],
  ["OnKeyPress", "components/Control.html", 3],
  ["anchors", "components/Control.html", 15],
  ["sqlitetable", "components/SQLiteTable.html", 1],
  ["fields editor", "guides/data-access.html", 3],
  ["widgetset", "guides/widgetset-porting.html", 3],
  ["platforms", "guides/platforms.html", 3],
];
let failed = 0;
function run(name, w, list) {
  const docs = w.RS_SEARCH.docs;
  for (const [q, want, within] of list) {
    const hits = w.RS_QUERY(q).slice(0, within).map((d) => docs[d][1]);
    const ok = hits.includes(want);
    if (!ok) failed++;
    console.log(`${ok ? "ok  " : "FAIL"} [${name}] ${JSON.stringify(q)} -> ${hits.slice(0, 3).join(", ")}`);
  }
  if (w.RS_QUERY("zzzz qqqq").length !== 0) { console.log(`FAIL [${name}] nonsense query found pages`); failed++; }
  console.log(`[${name}] ${docs.length} pages, ${Object.keys(w.RS_SEARCH.terms).length} terms`);
}
run("ide", sets.ide, cases);
run("ccl", sets.ccl, cclCases);
// The sets keep to their own pages.
if (sets.ide.RS_SEARCH.docs.some((d) => d[1].startsWith("ccl/") || d[1].startsWith("components/"))) { console.log("FAIL the Final Forge index holds CCL pages"); failed++; }
console.log(failed ? `${failed} search checks failed` : "search: all checks pass");
process.exit(failed ? 1 : 0);
