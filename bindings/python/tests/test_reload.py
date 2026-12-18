import importlib.util
import os
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest

from conftest import PLAIN
from ccl import CclError, Screen, ScreenError
from ccl.reload import Watcher, reexec


class Sig:
    """A fake `os.stat`: (mtime_ns, size) per path, None for a missing file."""

    def __init__(self, table):
        self.table = table

    def __call__(self, path):
        value = self.table[path]
        if value is None:
            raise FileNotFoundError(path)
        return SimpleNamespace(st_mtime_ns=value[0], st_size=value[1])


def test_watcher_reports_a_change_once():
    a = Path("a.py")
    table = {a: (1, 10)}
    w = Watcher([a], stat=Sig(table))
    assert w.changed() is False
    table[a] = (2, 10)
    assert w.changed() is True
    assert w.changed() is False


def test_watcher_ignores_a_vanished_file_until_it_returns():
    a = Path("a.py")
    table = {a: (1, 10)}
    w = Watcher([a], stat=Sig(table))
    table[a] = None
    assert w.changed() is False  # an editor saving through a temp file
    table[a] = (1, 10)
    assert w.changed() is False  # back, unchanged
    table[a] = None
    assert w.changed() is False
    table[a] = (3, 11)
    assert w.changed() is True


def load(path: Path, name: str):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


@pytest.fixture
def project(tmp_path, monkeypatch):
    """A project folder that is the program's folder (argv[0]) and on sys.path; its modules are dropped afterwards."""
    monkeypatch.delattr(sys, "frozen", raising=False)
    monkeypatch.setattr(sys, "argv", [str(tmp_path / "main.py")])
    monkeypatch.syspath_prepend(str(tmp_path))
    before = set(sys.modules)
    yield tmp_path
    for name in set(sys.modules) - before:
        del sys.modules[name]


def test_reexec_returns_the_new_class_and_drops_project_modules(project):
    (project / "helper.py").write_text("VALUE = 1\n")
    screen_file = project / "screenmod.py"
    screen_file.write_text("import helper\nfrom ccl import Screen\n\n\nclass Main(Screen):\n    value = helper.VALUE\n")
    old = load(screen_file, "screenmod").Main
    assert old.value == 1
    (project / "helper.py").write_text("VALUE = 2\n")
    new = reexec(old)
    assert new is not old and new.value == 2 and issubclass(new, Screen)


def test_reexec_does_not_start_run_twice(project):
    screen_file = project / "screenmod2.py"
    screen_file.write_text('from ccl import Screen\n\nRAN = []\nif __name__ == "__main__":\n    RAN.append(1)\n\n\nclass Main(Screen): ...\n')
    new = reexec(load(screen_file, "screenmod2").Main)
    assert sys.modules[new.__module__].RAN == []


def test_reexec_names_a_class_that_went_missing(project):
    screen_file = project / "screenmod3.py"
    screen_file.write_text("from ccl import Screen\n\n\nclass Main(Screen): ...\n")
    old = load(screen_file, "screenmod3").Main
    screen_file.write_text("from ccl import Screen\n\n\nclass Other(Screen): ...\n")
    with pytest.raises(ScreenError, match="Main"):
        reexec(old)


def source(text: str) -> str:
    return f'from ccl import Screen, on\n\n\nclass Main(Screen, rfm="unit1.rfm"):\n    @on("button1.click")\n    def go(self):\n        self.label1.Caption = "{text}"\n'


def touch(path: Path, text: str, bump: int) -> None:
    path.write_text(text)
    stat = path.stat()
    os.utime(path, ns=(stat.st_atime_ns, stat.st_mtime_ns + bump * 2_000_000_000))


@pytest.fixture
def running(project, write_rfm):
    from ccl.reload import Reloader
    from ccl.screen import launch

    write_rfm(PLAIN)
    screen_file = project / "screenmod4.py"
    screen_file.write_text(source("v1"))
    app, screen = launch(load(screen_file, "screenmod4").Main)
    reloader = Reloader(app, screen)
    yield app, screen, reloader, screen_file
    app.close()


@pytest.mark.library
def test_reopen_picks_up_a_handler_change(running):
    app, screen, reloader, screen_file = running
    app.click(screen.button1)
    assert screen.label1.Caption == "v1"
    touch(screen_file, source("v2"), 1)
    assert reloader.reopen() is True
    assert reloader.screen is not screen
    app.click(reloader.screen.button1)
    assert reloader.screen.label1.Caption == "v2"


@pytest.mark.library
def test_reopen_with_a_syntax_error_keeps_the_old_form(running, capsys):
    app, screen, reloader, screen_file = running
    touch(screen_file, "class Main(Screen rfm=\n", 1)
    assert reloader.reopen() is False
    assert reloader.screen is screen
    assert "reload failed" in screen.form.Caption
    assert "SyntaxError" in capsys.readouterr().err
    touch(screen_file, source("v3"), 2)
    assert reloader.reopen() is True
    app.click(reloader.screen.button1)
    assert reloader.screen.label1.Caption == "v3"
    assert "reload failed" not in reloader.screen.form.Caption


@pytest.mark.library
def test_a_broken_file_is_reported_once_until_it_changes_again(running, capsys):
    app, screen, reloader, screen_file = running
    touch(screen_file, "class Main(Screen rfm=\n", 1)
    reloader.poll()
    first = capsys.readouterr().err
    reloader.poll()
    reloader.poll()
    assert "SyntaxError" in first and capsys.readouterr().err == ""
    touch(screen_file, "class Main(Screen rfm= again\n", 2)
    reloader.poll()
    assert "SyntaxError" in capsys.readouterr().err


@pytest.mark.library
def test_timer_tick_reloads_changed_files(running):
    from ccl.reload import start_reload

    app, screen, _, screen_file = running
    reloader = start_reload(app, screen)
    reloader.timer.FireNow()
    assert reloader.screen is screen  # nothing changed
    touch(screen_file, source("tick"), 1)
    reloader.timer.FireNow()
    assert reloader.screen is not screen
    app.click(reloader.screen.button1)
    assert reloader.screen.label1.Caption == "tick"


@pytest.mark.library
def test_run_ignores_reload_when_frozen(monkeypatch, write_rfm):
    from ccl import run

    started = []
    monkeypatch.setattr("ccl.reload.start_reload", lambda *a, **k: started.append(1))
    monkeypatch.setattr(sys, "frozen", True, raising=False)
    rfm = write_rfm()

    class Main(Screen, rfm=rfm):
        def form_create(self):
            self.close()

        def button1_click(self): ...

    run(Main, reload=True)
    assert started == []


@pytest.mark.library
def test_run_makes_the_hidden_host_before_the_screen(monkeypatch, write_rfm):
    """CCL ends the loop when its first form (the main form) closes: that must be the hidden host, never a screen."""
    import ccl.reload
    import ccl.screen
    from ccl import run

    order = []
    for module, name, label in ((ccl.reload, "open_host", "host"), (ccl.screen, "_attach", "screen")):
        original = getattr(module, name)
        monkeypatch.setattr(module, name, lambda *a, _o=original, _l=label, **k: (order.append(_l), _o(*a, **k))[1])
    rfm = write_rfm()

    class Main(Screen, rfm=rfm):
        def form_create(self):
            self.close()

        def button1_click(self): ...

    run(Main, reload=True)
    assert order[:2] == ["host", "screen"]


@pytest.mark.library
def test_reopen_releases_the_old_form(project, write_rfm):
    """Only the main form is freed on Close; in a reloading program that is the hidden host, so screens must be released."""
    from ccl import App
    from ccl.reload import Reloader, open_host
    from ccl.screen import _attach

    write_rfm(PLAIN)
    screen_file = project / "screenmod5.py"
    screen_file.write_text(source("v1"))
    app = App()
    try:
        open_host(app)
        screen = _attach(app, load(screen_file, "screenmod5").Main)
        app.show(screen.form)
        reloader = Reloader(app, screen)
        touch(screen_file, source("v2"), 1)
        assert reloader.reopen() is True
        app.process_messages()
        with pytest.raises(CclError):
            screen.form.Caption  # freed, not just hidden: its timers and handlers are gone
    finally:
        app.close()


BOOM = source("v1") + '\n    @on("create")\n    def boom(self):\n        raise RuntimeError("bad create")\n'


@pytest.mark.library
def test_a_failed_attach_leaves_no_wired_orphan(running):
    app, screen, reloader, screen_file = running
    created, load = [], app.load_form
    app.load_form = lambda *a, **k: (created.append(load(*a, **k)), created[-1])[1]
    touch(screen_file, BOOM, 1)
    assert reloader.reopen() is False
    app.process_messages()
    assert len(created) == 1
    with pytest.raises(CclError):
        created[0].Caption


def helper_source(text_expr: str) -> str:
    return source("x").replace("from ccl import Screen, on\n", "from ccl import Screen, on\nfrom newhelper import TEXT\n").replace('"x"', text_expr)


@pytest.mark.library
def test_a_helper_created_after_a_failed_reload_triggers_the_next_one(running):
    app, screen, reloader, screen_file = running
    touch(screen_file, helper_source("TEXT"), 1)
    reloader.poll()  # newhelper does not exist yet: fails
    assert reloader.screen is screen
    (screen_file.parent / "newhelper.py").write_text('TEXT = "from helper"\n')
    reloader.poll()
    assert reloader.screen is not screen
    app.click(reloader.screen.button1)
    assert reloader.screen.label1.Caption == "from helper"


@pytest.mark.library
def test_a_helper_fixed_after_a_syntax_error_triggers_the_next_reload(running):
    app, screen, reloader, screen_file = running
    helper = screen_file.parent / "newhelper.py"
    helper.write_text("TEXT = (\n")
    touch(screen_file, helper_source("TEXT"), 1)
    reloader.poll()
    assert reloader.screen is screen
    touch(helper, 'TEXT = "fixed"\n', 2)
    reloader.poll()
    assert reloader.screen is not screen
    app.click(reloader.screen.button1)
    assert reloader.screen.label1.Caption == "fixed"
