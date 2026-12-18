# Python with uv and Pixi

Final Forge develops Python applications as projects of their own,
managed by [uv](https://docs.astral.sh/uv/) or [Pixi](https://pixi.sh):
it makes them from templates, keeps their environment up to date, runs
them through their manager, runs their pytest tests and gives their `.py`
files a language server that sees the packages installed in the
project's environment.

A folder is a Python project when it has `pyproject.toml`, `uv.lock`,
`pixi.toml` or `pixi.lock`. It is a **Pixi** project when it has
`pixi.toml` (or `pixi.lock`, or a `pyproject.toml` with `[tool.pixi]`),
otherwise a **uv** project.

## Starting a project

**File > New Items...** (and the assistant's `new_project` tool) has:

| Template | What you get |
|---|---|
| **Python: Application** (`python_application`) | the common empty main form (`Form1`, 480 x 360, centered). Python cannot make CCL forms by itself, so it is Python4Rust's way: a Rust crate (F9 is `cargo run`) whose form Python scripts, with the Python in `src/handlers.py` (`app.form` is the form). Needs Rust and Python 3.10+ |
| **Python: Button and Event Demo** (`python_button_demo`) | that form with `Button1` and `Label1`; the click handler is already written, in Python, in `src/handlers.py` |
| **Python: CCL Direct (no Rust)** (`python_ccl_direct`) | CCL straight from Python through its precompiled C library: no Rust and no cargo. The folder holds `ccl.dll` / `libccl.so` (copied from the runtime), a small typed pure-Python `ccl` package (ctypes: `Form`, `Button`, `Label`, `Edit`... with properties and events, `py.typed` so completion works) `unit1.rfm` (the form, edited in the designer) and `main.py`: a `Screen` class with `button1` and `label1`, an `@on("create")` step that sets the label and a click counter; saving either file reopens the window at once. A uv project: F9 runs `uv run python main.py`. Needs uv only |
| **Python: Console Application** (`python_uv_app`) | `uv init`'s layout: `pyproject.toml` with a `[project.scripts]` entry, `.python-version`, `src/<name>/__init__.py` with `main()`, `tests/test_<name>.py`; pytest and basedpyright in the `dev` dependency group |
| **Python: Library** (`python_library`) | a uv package without a program: `pyproject.toml` (uv_build), `src/<name>/__init__.py` with `py.typed`, a pytest test |
| **Python: Console Application (Pixi)** (`python_pixi_app`) | `pixi.toml` with Python, pytest and basedpyright from conda-forge and `start` and `test` tasks, `main.py`, `tests/test_main.py` |

`.python-version` and the Pixi project's Python follow the interpreter
set in **Tools > Options > Python** (else the one on the `PATH`, else
3.12). When a Python project opens without its environment, Final Forge
makes it at once (`uv sync`, `pixi install`, in the Messages pane), so the
language server that comes with it starts right away.

## Building and running

- <kbd>Ctrl</kbd>+<kbd>F9</kbd> brings the environment up to date (`uv
  sync` or `pixi install`), then compiles every `.py` file of the project
  with the environment's Python: a syntax error is a message like any
  compiler's. A manifest error (`TOML parse error at line 3, column 8`)
  points into `pyproject.toml` or `pixi.toml`.
- <kbd>F9</kbd> does the same, then runs the project's entry point: for a
  Pixi project its `start` task (or `run`, `main`, `dev`, `serve`), else
  the first `[project.scripts]` entry (`uv run <name>`), else `main.py`,
  else `python -m <package>` for a `src/<package>/__main__.py`, else the
  `.py` file in the editor. **Run > Parameters** are passed on. The output
  is in the Output pane.
- When the program stops with a traceback, the exception is a row in the
  Messages pane at the innermost line of the project's own code (with the
  lines that called it as notes): double-click it to go there.
- A `.py` file outside any project still runs with the interpreter set in
  **Tools > Options > Python**.

**Project > Sync Python Environment** runs `uv sync` / `pixi install` on
its own.

## CCL Direct: a form as a class

In the **CCL Direct** template the form is a `.rfm` file that the designer
edits, and the program is a class that names it. The handlers are plain
methods; nothing else is registered:

```python
from ccl import Screen, on, run


class Main(Screen, rfm="unit1.rfm"):
    clicks = 0

    @on("button1.click")
    def count(self):
        self.clicks += 1
        self.label1.Caption = f"Clicked {self.clicks} times"


if __name__ == "__main__":
    run(Main, reload=True)
```

- The components of the form are attributes: `self.label1`, typed, so the
  editor completes `Caption`.
- A handler takes `()`, `(sender)` or `(sender, args)`, whichever it needs
  (`args` carries the key or the close action, for the events that have one).
- A method binds three ways: `@on("button1.click")` (`@on("click")` is the
  form's own event, and several targets are allowed), the name
  `button1_click` (`<component>_<event>`), or the `OnClick = name` line the
  designer wrote into the `.rfm`.
- A mistake fails when the class is defined, with the line: an `@on`
  naming a component that is not in the form (it suggests the nearest
  name), an event the control does not have, or an `OnClick = name` with
  no such method.
- A relative `rfm=` is looked up next to the file that defines the class (in a
  packed program it keeps that place inside the bundle).
- A handler that takes `(sender, args)` needs an event that has arguments
  (`key_down`, `close`); asking for them on `click` fails when the class is
  defined. In a `close` handler `args.set_int("action", 0)` keeps the window
  open.

**Live reload.** `run(Main, reload=True)` watches `unit1.rfm` and the
project's own `.py` files. When one is saved, the window is made again from
the files, in the same Python process, and the old one closes; it takes about
a third of a second after the save. Values kept on the screen (`self.clicks`)
start over. A syntax error, or a form that no longer matches, leaves the old
window open and says so in its title bar (`... - reload failed: ...`), with
the traceback on stderr; the next good save reloads. In a packed program the
reload is off.

**Tests.** `launch(Main)` returns `(app, screen)` without showing a window;
with `CCL_WIDGETSET=text` it runs headless, as the template's `tests/` do.
Call `app.close()` afterwards.

**Packing.** `uv run --with pyinstaller python -m ccl.pack` bundles the
interpreter, the packages, CCL's library and the `.rfm` files with
PyInstaller into `dist/<name>/<name>.exe` (a folder: it starts fastest; the
forms keep their folders, the assets sit beside the entry script);
`--onefile` makes a single `.exe`, `--console` keeps a console window,
`--data FILE` adds a file, and `--installer` also writes `installer/<name>.iss`
for Inno Setup (name and version come from `pyproject.toml`; Final Forge
does not run Inno Setup for you).

## The language server

`.py` files get completion, hover, signature help, diagnostics, go to
definition, references, rename and formatting from basedpyright, pyright,
pylsp or jedi-language-server. The server is the one set in **Tools >
Options > Python > Language server**, else the first found in the
project's environment (`.venv` for uv, `.pixi/envs/default` for Pixi),
beside the interpreter, or on the `PATH`.

Whichever it is, it analyses with the project's environment: Final Forge
gives it the environment's Python (`python.pythonPath`, and `venvPath` /
`venv`, for pyright and basedpyright; the jedi environment for pylsp and
jedi-language-server), so imports of the project's dependencies resolve
and go to definition opens their sources. After a sync that changes the
environment (a new dependency, a new lock file) the server starts again.

When no server is found for a project, Final Forge offers to add
basedpyright to it (`uv add --dev basedpyright`, `pixi add basedpyright`)
or to run it with `uvx` without adding it (that sets the language server
command in Options). **Project > Add Python Language Server to Project**
does the first at any time.

## Tests

The Test Explorer finds pytest's tests (`test_` functions of
`test_*.py` and `*_test.py` files, and methods of `Test` classes) and runs
them through the manager: `uv run pytest`, `pixi run python -m pytest`. A
failure shows pytest's message and goes to the line where it failed.

## Where uv and Pixi come from

**Tools > Options > Python** has a box for each (empty: as found). Final
Forge looks on the `PATH`, then where their installers put them:
`UV_INSTALL_DIR`, `XDG_BIN_HOME`, `%USERPROFILE%\.local\bin` and
`%USERPROFILE%\.cargo\bin` for uv; `PIXI_HOME\bin` and
`%USERPROFILE%\.pixi\bin` for Pixi. **Install...** beside a missing uv
(or language server) installs it for you, after showing the commands
(`winget install --id astral-sh.uv`, `uv tool install basedpyright`; see
[Setting up the languages](building-running.markdown#setting-up-the-languages)).
By hand, neither needs administrator rights:

```text
powershell -c "irm https://astral.sh/uv/install.ps1 | iex"
powershell -c "irm https://pixi.sh/install.ps1 | iex"
```
