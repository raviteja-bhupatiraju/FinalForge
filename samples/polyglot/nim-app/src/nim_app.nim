## Created by Final Forge: the program and its forms.
##
## CCL_TEST_WIDGETSET=nogui runs it headless and checks it (nimble test).

import std/[os, strutils]
# rust-studio: modules
import unit1
# rust-studio: end of modules

let app = newApp(widgetset = getEnv("CCL_TEST_WIDGETSET"))
# rust-studio: units
Form1.registerClasses(app)
# rust-studio: forms (created at start-up; the first form is the main form)
let f = Form1.create(app)
# rust-studio: end
if existsEnv("CCL_TEST_WIDGETSET"):
  # Each button once, through the Rust library.
  doAssert f.StatusLabel.caption.startsWith("Using rustkit "), f.StatusLabel.caption
  f.FindButton.click()
  doAssert f.OutputMemo.lines.len == 14 and f.OutputMemo.lines[0].endsWith("Polyglot"), $f.OutputMemo.lines
  f.PatternEdit.text = "(unclosed"
  f.FindButton.click()
  doAssert f.StatusLabel.caption == "Not a regular expression.", f.StatusLabel.caption
  doAssert "unclosed group" in f.OutputMemo.lines.join("\n"), $f.OutputMemo.lines
  f.RenderButton.click()
  doAssert f.OutputMemo.lines[0] == "<h1>Polyglot</h1>" and "<del>Slow</del>" in f.OutputMemo.lines.join("\n"), $f.OutputMemo.lines
  f.WordsButton.click()
  doAssert f.OutputMemo.lines[0].endsWith("  rust"), $f.OutputMemo.lines
  echo "selftest ok: ", f.StatusLabel.caption
else:
  app.run()
