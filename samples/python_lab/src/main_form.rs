//! Event handlers of MainForm (main_form.rfm).
//!
//! Python Lab: a Python console in a CCL form, and a tour of
//! Python4Rust.  Pick an example on the left, change it, Run it (F9):
//!
//! * `PythonEngine1` loads the Python on this machine and runs the
//!   `InitScript`; `PythonIO` puts what Python prints in `OutputMemo` and
//!   asks `input()` with a dialog.
//! * `LabModule` is `import lab`.  Its `PythonFunction`s (`status`,
//!   `progress`, `message`, `refresh`) are the handlers below;
//!   `SliderVar` is `lab.slider`, whose `Value` is the track bar's
//!   position, both ways; `FormWrapper` is `lab.form`, this form, whose
//!   controls Python reads, sets, gives handlers to and adds to.
//! * `HelpersScript` runs on load: `clear()` and `components()` are there
//!   for the examples.

#![allow(unused_variables, unused_imports)]

use ccl::prelude::*;
use python4rust::{PyCallArgs, PyValue, PyVarArgs, PythonEngine, PythonFunction, PythonRustVar};

ccl::form! {
    /// The form's components by their designer names (Final Forge keeps
    /// this list up to date): `self.Edit1()` is the control.
    pub MainForm in "main_form.rfm" {
        ExamplesList: ListBox,
        ExamplesSplitter: Splitter,
        StatusBar1: StatusBar,
        ToolPanel: Panel,
        RunButton: Button,
        ClearButton: Button,
        EvalEdit: Edit,
        EvalButton: Button,
        ResultLabel: Label,
        ScriptMemo: Memo,
        ScriptSplitter: Splitter,
        PlayPanel: Panel,
        SliderLabel: Label,
        TrackBar1: ccl::comctrls::TrackBar,
        ProgressBar1: ProgressBar,
        PlayArea: Panel,
        OutputMemo: Memo,
        PythonEngine1: python4rust::PythonEngine,
        PythonIO: python4rust::PythonGUIInputOutput,
        LabModule: python4rust::PythonModule,
        StatusFunction: python4rust::PythonFunction,
        ProgressFunction: python4rust::PythonFunction,
        MessageFunction: python4rust::PythonFunction,
        RefreshFunction: python4rust::PythonFunction,
        SliderVar: python4rust::PythonRustVar,
        FormWrapper: python4rust::PyRustWrapper,
        HelpersScript: python4rust::PythonScript,
    }
}

/// The examples: a title and its Python.
pub const EXAMPLES: &[(&str, &str)] = &[
    (
        "1. Hello, Python",
        r#"# What Python prints goes to the output below (PythonGUIInputOutput).
import sys, platform
print("Hello from Python", platform.python_version(), "on", platform.system())
for i in range(1, 4):
    print("  line", i, "squared is", i * i)
print("The interpreter:", sys.executable)
"#,
    ),
    (
        "2. The form from Python",
        r#"# lab.form is this form (PyRustWrapper): properties by name,
# its components as attributes, and it iterates over them.
f = lab.form
f.Caption = "Python Lab - changed by Python"
f.EvalEdit.Text = "lab.form.TrackBar1.Position * 2"
print(f.ClassName, "has", f.ComponentCount, "components:")
for name, cls in components()[:8]:
    print("  %-16s %s" % (name, cls))
print("RunButton is at", f.RunButton.Left, f.RunButton.Top)
"#,
    ),
    (
        "3. Rust functions",
        r#"# lab.status, lab.progress and lab.message are PythonFunctions:
# Rust handlers (StatusFunctionExecute...) answer them.
import time
lab.status("Counting with Python...")
for p in range(0, 101, 5):
    lab.progress(p)
    lab.refresh()          # repaint now, inside the loop
    time.sleep(0.03)
lab.status("Done: the progress bar was driven from Python")
print("progress() returns the old value:", lab.progress(0))
print(lab.progress.__doc__)
"#,
    ),
    (
        "4. A shared variable",
        r#"# lab.slider is a PythonRustVar: reading Value asks the track bar
# (OnGetData), setting it moves the track bar (OnSetData).
print("The slider is at", lab.slider.Value)
for v in (0, 25, 50, 75, 100, 42):
    lab.slider.Value = v
    lab.refresh()
print("Now it is at", lab.slider.Value, "- move it and Evaluate lab.slider.Value")
"#,
    ),
    (
        "5. Python handlers for Rust events",
        r#"# Any event takes a Python function; it gets the Sender.
clicks = {"n": 0}
def on_click(Sender):
    clicks["n"] += 1
    Sender.Caption = "Clicked %d" % clicks["n"]
    lab.status("%s clicked from Python" % Sender.Name)
lab.form.ClearButton.OnClick = on_click
print("Click 'Clear output': Python handles it now")
print("(the Rust handler comes back when the program starts again).")
"#,
    ),
    (
        "6. Make controls in Python",
        r#"# CreateComponent: new controls on the form, with Python handlers.
area = lab.form.PlayArea
colours = ["clRed", "clGreen", "clBlue", "clPurple", "clTeal"]
for i, name in enumerate(["Ada", "Grace", "Linus", "Guido", "Ferris"]):
    b = lab.CreateComponent("Button", area, "Py" + name, Caption=name, Left=8 + i * 110, Top=12, Width=100)
    b.OnClick = lambda Sender: print("Hello,", Sender.Caption + "!")
print("Five buttons were made in Python: click them.")
"#,
    ),
    (
        "7. Errors and tracebacks",
        r#"# A Rust function can raise (the handler sets args.error); Python
# catches it like any exception.  An uncaught one prints its traceback.
try:
    lab.progress(150)
except RuntimeError as e:
    print("Caught from Rust:", e)

def deep(n):
    return 1 / n if n == 0 else deep(n - 1)
deep(3)
"#,
    ),
    (
        "8. The standard library",
        r#"# The whole Python of the machine: its standard library and packages.
import json, statistics, datetime, collections
data = [3, 1, 4, 1, 5, 9, 2, 6, 5, 3, 5]
print("mean", statistics.mean(data), "median", statistics.median(data))
print("most common", collections.Counter(data).most_common(2))
print(json.dumps({"today": str(datetime.date.today()), "data": data}, indent=2))
"#,
    ),
    (
        "9. input()",
        r#"# input() asks with a dialog (PythonGUIInputOutput).
name = input("What is your name? ")
print("Nice to meet you,", name or "stranger")
lab.message("Hello, %s!" % (name or "stranger"), title="From Python")
"#,
    ),
    (
        "10. BindMethodsToEvents",
        r#"# Methods named handle_<Component>_<Event> are bound in one go.
class Handlers:
    def handle_TrackBar1_OnChange(self, Sender):
        lab.form.ResultLabel.Caption = "slider: %d (a Python handler)" % Sender.Position
    def handle_EvalEdit_OnChange(self, Sender):
        lab.status("typing: " + Sender.Text)
bound = lab.BindMethodsToEvents(lab.form, Handlers())
print("Bound", len(bound), "handlers:", [(c.Name, e) for c, e, _ in bound])
print("Move the slider, type in the expression box.")
"#,
    ),
];

impl MainForm {
    fn show_example(&mut self, i: usize) {
        if let Some((_, code)) = EXAMPLES.get(i) {
            self.ScriptMemo().set_text(&code.replace('\n', "\r\n"));
        }
    }

    fn evaluate(&mut self) {
        let expr = self.EvalEdit().text().trim().to_string();
        if expr.is_empty() {
            return;
        }
        let text = match python4rust::eval_string(self, &expr) {
            Ok(v) => format!("= {}   ({})", v.text(), v.type_name()),
            Err(e) => format!("{e}"),
        };
        self.ResultLabel().set_caption(text);
    }
}

#[ccl::handlers]
impl MainForm {
    /// Handles `OnCreate`.
    fn form_create(&mut self, sender: &mut Form) {
        let list = self.ExamplesList();
        for (title, _) in EXAMPLES {
            list.items_mut().add(*title);
        }
        list.set_item_index(0);
        self.show_example(0);
    }

    /// Handles `OnClick`.
    fn examples_list_click(&mut self, sender: &mut ListBox) {
        let i = sender.item_index();
        if let Ok(i) = usize::try_from(i) {
            self.show_example(i);
        }
    }

    /// Handles `OnClick`: the script runs
    /// (the button too is in reach of Python while it does).
    fn run_button_click(&mut self, sender: &mut Button) {
        let code = self.ScriptMemo().text().replace("\r\n", "\n");
        self.StatusBar1().set_simple_text("Running...");
        let r = python4rust::exec_string_from(self, sender, &code);
        let status = match r {
            Ok(()) => "Ran the script.".to_string(),
            Err(e) => format!("The script raised {e} (its traceback is in the output)."),
        };
        if !self.StatusBar1().simple_text().starts_with("Running") {
            return;
        }
        self.StatusBar1().set_simple_text(status);
    }

    /// Handles `OnClick`.
    fn clear_button_click(&mut self, sender: &mut Button) {
        self.OutputMemo().set_text("");
    }

    /// Handles `OnClick`.
    fn eval_button_click(&mut self, sender: &mut Button) {
        self.evaluate();
    }

    /// Handles `OnKeyPress`: Enter
    /// evaluates.
    fn eval_edit_key_press(&mut self, sender: &mut Edit, args: &mut KeyPressArgs) {
        if args.ch == Some('\r') {
            args.ch = None;
            self.evaluate();
        }
    }

    /// Handles `OnChange`.
    fn track_bar1_change(&mut self, sender: &mut ccl::comctrls::TrackBar) {
        let p = sender.position();
        self.SliderLabel().set_caption(format!("lab.slider: {p}"));
    }

    /// Handles `OnAfterInit`.
    fn python_engine1_after_init(&mut self, sender: &mut PythonEngine) {
        let lib = python4rust::library()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        self.StatusBar1().set_simple_text(format!(
            "Python {} ({lib})",
            sender
                .version()
                .split_whitespace()
                .next()
                .unwrap_or_default()
        ));
    }

    /// Handles `OnExecute`:
    /// `lab.status(text)`.
    fn status_function_execute(&mut self, sender: &mut PythonFunction, args: &mut PyCallArgs) {
        let text = args.arg(0, "text").map(PyValue::text).unwrap_or_default();
        self.StatusBar1().set_simple_text(text);
    }

    /// Handles `OnExecute`:
    /// `lab.progress(percent)` gives the old value; out of range raises.
    fn progress_function_execute(&mut self, sender: &mut PythonFunction, args: &mut PyCallArgs) {
        let Some(p) = args.arg(0, "percent").and_then(PyValue::as_i64) else {
            args.error = Some("progress(percent) takes a number".into());
            return;
        };
        if !(0..=100).contains(&p) {
            args.error = Some(format!("{p} is not a percentage (0 to 100)"));
            return;
        }
        let old = self.ProgressBar1().position();
        self.ProgressBar1().set_position(p as i32);
        args.result = Some(PyValue::Int(old as i64));
    }

    /// Handles `OnExecute`:
    /// `lab.message(text, title=...)`.
    fn message_function_execute(&mut self, sender: &mut PythonFunction, args: &mut PyCallArgs) {
        let text = args.arg(0, "text").map(PyValue::text).unwrap_or_default();
        let title = args
            .arg(1, "title")
            .map(PyValue::text)
            .unwrap_or_else(|| "Python Lab".into());
        self.message_dlg(
            &title,
            &text,
            MsgDlgType::Information,
            MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
        );
    }

    /// Handles `OnExecute`:
    /// `lab.refresh()` repaints now.
    fn refresh_function_execute(&mut self, sender: &mut PythonFunction, args: &mut PyCallArgs) {
        self.sync();
    }

    /// Handles `OnGetData`: Python reads
    /// `lab.slider.Value`.
    fn slider_var_get_data(&mut self, sender: &mut PythonRustVar, args: &mut PyVarArgs) {
        args.value = Some(PyValue::Int(self.TrackBar1().position() as i64));
    }

    /// Handles `OnSetData`: Python sets it.
    fn slider_var_set_data(&mut self, sender: &mut PythonRustVar, args: &mut PyVarArgs) {
        if let Some(v) = args.value.as_ref().and_then(PyValue::as_i64) {
            self.TrackBar1().set_position(v.clamp(0, 100) as i32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::widgetsets::text::TextWidgetset;

    /// The form loads, Python starts (when the machine has one), and every
    /// example runs: only the one about errors raises.
    #[test]
    fn every_example_runs() {
        let mut app = App::lean(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        python4rust::register_classes(&mut app.classes);
        register_classes(&mut app.classes);
        register(&mut app.methods);
        let form = MainForm::create(&mut app).expect("the form loads");
        if python4rust::version().is_empty() {
            eprintln!("no Python on this machine: skipped");
            return;
        }
        let out = |app: &App| {
            app.find::<Memo>(form, "OutputMemo")
                .map(|m| app[m].lines().to_vec())
                .unwrap_or_default()
        };
        assert!(
            out(&app)
                .first()
                .is_some_and(|l| l.starts_with("Python 3.")),
            "{:?}",
            out(&app)
        );
        for (i, (title, code)) in EXAMPLES.iter().enumerate() {
            if title.contains("input()") {
                continue;
            }
            let r = python4rust::exec_string(&mut app, code);
            if title.contains("Errors") {
                let e = r.unwrap_err();
                assert_eq!(e.kind, "ZeroDivisionError", "{e:?}");
                assert!(
                    out(&app)
                        .iter()
                        .any(|l| l.contains("Caught from Rust: 150 is not a percentage")),
                    "{:?}",
                    out(&app)
                );
            } else {
                assert!(r.is_ok(), "{title}: {:?}\n{}", r, out(&app).join("\n"));
            }
            eprintln!("ran {i}: {title}");
        }
        // What the examples did to the form.
        let slider = app
            .find::<ccl::comctrls::TrackBar>(form, "TrackBar1")
            .unwrap();
        assert_eq!(app[slider].position(), 42);
        assert!(
            app.find_component(form, "PyFerris").is_some(),
            "example 6 made buttons"
        );
        let clear = app.find::<Button>(form, "ClearButton").unwrap();
        app.click(clear.id());
        assert_eq!(
            app[clear].caption(),
            "Clicked 1",
            "example 5's Python handler"
        );
        let v = python4rust::eval_string(&mut app, "lab.slider.Value + 1").unwrap();
        assert_eq!(v, PyValue::Int(43));
    }
}
