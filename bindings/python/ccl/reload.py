"""Live reload: when the form or a project `.py` file is saved, the screen is read again and reopened in the same program.

A hidden form holds a Timer that polls the files' modification times (no dependency, and CCL calls stay on the UI thread).
"""

from __future__ import annotations

import contextlib
import importlib.util
import itertools
import os
import sys
import traceback
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import Any

from ._core import CclError
from ._paths import base_dir
from .classes import Timer
from .screen import Screen, ScreenError, _attach

POLL_MS = 300
_HOST = f"object ReloadHost: Form\n  object tick: Timer\n    Interval = {POLL_MS}\n    Enabled = True\n  end\nend\n"
_counter = itertools.count(1)


class Watcher:
    """Tells whether any of `paths` changed (modification time or size) since the last look."""

    def __init__(self, paths: Sequence[Path], stat: Callable[[Path], os.stat_result] = os.stat) -> None:
        self._paths, self._stat = list(paths), stat
        self._seen = {p: self._signature(p) for p in self._paths}

    def _signature(self, path: Path) -> tuple[int, int] | None:
        try:
            st = self._stat(path)
        except OSError:
            return None
        return (st.st_mtime_ns, st.st_size)

    def changed(self) -> bool:
        changed = False
        for path in self._paths:
            signature = self._signature(path)
            if signature is None:  # an editor saving through a temporary file: wait for it to return
                continue
            if signature != self._seen[path]:
                self._seen[path], changed = signature, True
        return changed


def _project_modules() -> dict[str, Path]:
    """The loaded modules that are the program's own files (under its folder, not packages, not `ccl`)."""
    root, found = base_dir().resolve(), {}
    for name, module in list(sys.modules.items()):
        file = getattr(module, "__file__", None)
        if not file or name == "ccl" or name.startswith("ccl."):
            continue
        path = Path(file).resolve()
        if path.suffix == ".py" and root in path.parents and not {"site-packages", ".venv", "venv"} & set(path.parts):
            found[name] = path
    return found


def _module_file(screen: type[Screen]) -> str | None:
    return getattr(sys.modules.get(screen.__module__), "__file__", None)


def reexec(screen: type[Screen], file: str | None = None) -> type[Screen]:
    """The same-named screen class from a fresh run of its file (`file`, else its module's); the project's other modules are imported again too."""
    file = file or _module_file(screen)
    if not file:
        raise ScreenError(f"{screen.__name__}: cannot reload, its module has no file")
    for name, path in _project_modules().items():
        if name != "__main__":
            sys.modules.pop(name, None)
            Path(importlib.util.cache_from_source(str(path))).unlink(missing_ok=True)  # a same-size edit within a second
    importlib.invalidate_caches()
    name = f"__ccl_reload_{next(_counter)}__"
    spec = importlib.util.spec_from_file_location(name, file)
    fresh = importlib.util.module_from_spec(spec)
    sys.modules[name] = fresh
    try:
        spec.loader.exec_module(fresh)
    except BaseException:
        sys.modules.pop(name, None)
        raise
    new = getattr(fresh, screen.__name__, None)
    if not (isinstance(new, type) and issubclass(new, Screen)):
        raise ScreenError(f"{screen.__name__}: {Path(file).name} no longer defines the screen class {screen.__name__}")
    return new


class Reloader:
    """Reopens the running program's screen from its files; `screen` is always the live one."""

    def __init__(self, app: Any, screen: Screen) -> None:
        self.app, self.screen = app, screen
        self._file = _module_file(type(screen))  # kept: a failed reload drops the module from sys.modules
        self.timer: Timer | None = None
        self._paths: set[Path] = set()
        self._caption: str | None = None
        self._rewatch()

    def _folder(self) -> Path | None:
        return Path(self._file).resolve().parent if self._file else None

    def _listing(self) -> frozenset[str]:
        """The `.py` files in the screen's folder: a new one (an import that did not exist yet) is a change too."""
        folder = self._folder()
        return frozenset(p.name for p in folder.glob("*.py")) if folder else frozenset()

    def _rewatch(self, extra: set[Path] = frozenset()) -> None:
        # Never shrinks: after a failed reload the modules are gone from sys.modules, but their files stay watched.
        own = {Path(self._file).resolve()} if self._file else set()
        self._paths |= {type(self.screen).rfm_path.resolve(), *_project_modules().values(), *own, *extra}
        self.watcher = Watcher(sorted(self._paths))
        self._seen = self._listing()

    def poll(self) -> None:
        listing = self._listing()
        files_changed = self.watcher.changed()
        if files_changed or listing != self._seen:
            self.reopen()

    def reopen(self) -> bool:
        """Shows a new screen made from the files, then closes the old one; on an error the old one stays and says so."""
        old, app = self.screen, self.app
        try:
            new = _attach(app, reexec(type(old), self._file))
            app.show(new.form)
            old._replaced = True  # its OnClose may arrive after this returns (win32): it must not end the program
            old.form.Close()
            with contextlib.suppress(CclError):
                old.form.Release()  # Close only hides a form that is not the main one: free it with its timers
        except Exception as error:
            traceback.print_exc()
            self._caption = self._caption if self._caption is not None else old.form.Caption
            reason = (str(error).splitlines() or [type(error).__name__])[0]
            old.form.Caption = f"{self._caption} - reload failed: {reason}"
            self._rewatch(_files_in(error))  # the file that failed to import may be the one that gets fixed
            return False
        self.screen, self._caption = new, None
        self._rewatch()
        return True


def _files_in(error: BaseException) -> set[Path]:
    """The project files named by an exception: a syntax error's file and every file in its traceback."""
    names = {error.filename} if isinstance(error, SyntaxError) and error.filename else set()
    names |= {frame.f_code.co_filename for frame, _ in traceback.walk_tb(error.__traceback__)}
    return {path.resolve() for path in map(Path, names) if path.suffix == ".py" and path.is_file()}


def open_host(app: Any) -> Timer:
    """Loads the hidden form with the poll timer.  It must be the program's first form: CCL ends its loop when the first
    (main) form closes, and a reload closes screens."""
    host = app.load_form(_HOST)
    app._keep.append(host)
    return host.find("tick", Timer)


def start_reload(app: Any, screen: Screen, timer: Timer | None = None) -> Reloader:
    """Starts polling the screen's files with `timer` (the hidden host's, made before the screen; made here if not given)."""
    reloader = Reloader(app, screen)
    reloader.timer = timer if timer is not None else open_host(app)
    reloader.timer.OnTimer = lambda _sender: reloader.poll()
    app._keep.append(reloader)
    return reloader
