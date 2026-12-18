import pytest

from ccl import ScreenError, Screen, on
from ccl.screen import FormMeta

from conftest import FORM, PLAIN


def test_on_collects_targets(write_rfm):
    rfm = write_rfm(PLAIN)

    class Main(Screen, rfm=rfm):
        @on("button1.click", "label1.click")
        def either(self): ...

    got = {(b.component, b.event, b.method) for b in Main.bindings}
    assert ("button1", "OnClick", "either") in got and ("label1", "OnClick", "either") in got


def test_bare_event_targets_the_form(write_rfm):
    rfm = write_rfm(PLAIN)

    class Main(Screen, rfm=rfm):
        @on("key_down")
        def keys(self, sender, args): ...

    assert [(b.component, b.event, b.arity) for b in Main.bindings if b.method == "keys"] == [("Form1", "OnKeyDown", 2)]


def test_unknown_component_names_class_target_and_suggestion(write_rfm):
    rfm = write_rfm(PLAIN)
    with pytest.raises(ScreenError, match=r"Main.*buton1.*button1"):

        class Main(Screen, rfm=rfm):
            @on("buton1.click")
            def go(self): ...


def test_unknown_event_is_rejected(write_rfm):
    rfm = write_rfm(PLAIN)
    with pytest.raises(ScreenError, match=r"button1.*clack"):

        class Main(Screen, rfm=rfm):
            @on("button1.clack")
            def go(self): ...


def test_rfm_handler_without_method_names_the_line(write_rfm):
    rfm = write_rfm()
    with pytest.raises(ScreenError, match=r"OnCreate.*form_create.*line 4"):

        class Main(Screen, rfm=rfm):
            def button1_click(self): ...


def test_convention_binds_component_event_methods(write_rfm):
    rfm = write_rfm()

    class Main(Screen, rfm=rfm):
        def form_create(self): ...
        def button1_click(self): ...
        def label1_dbl_click(self): ...
        def helper_thing(self): ...

    got = {(b.component, b.event) for b in Main.bindings}
    assert {("button1", "OnClick"), ("label1", "OnDblClick"), ("Form1", "OnCreate")} <= got
    assert "helper_thing" not in {b.method for b in Main.bindings}


@pytest.mark.parametrize("newline,bom", [("\r\n", False), ("\n", True), ("\r\n", True)])
def test_crlf_and_bom_rfm_loads(write_rfm, newline, bom):
    rfm = write_rfm(newline=newline, bom=bom)

    class Main(Screen, rfm=rfm):
        def form_create(self): ...
        def button1_click(self): ...

    assert Main.components == {"Form1": "Form", "button1": "Button", "label1": "Label"}


def test_missing_rfm_names_the_path(tmp_path):
    missing = str(tmp_path / "nope.rfm")
    with pytest.raises(ScreenError, match="nope.rfm"):

        class Main(Screen, rfm=missing): ...


def test_screen_without_rfm_is_the_plain_base():
    assert isinstance(Screen, FormMeta)


@pytest.mark.library
def test_click_runs_decorated_method(write_rfm):
    from ccl.screen import launch

    rfm = write_rfm()

    class Main(Screen, rfm=rfm):
        clicks = 0

        def form_create(self):
            self.label1.Caption = "Created"

        @on("button1.click")
        def count(self):
            self.clicks += 1
            self.label1.Caption = f"Clicked {self.clicks} times"

        def button1_click(self): ...

    app, screen = launch(Main)
    try:
        assert screen.label1.Caption == "Created"
        app.click(screen.button1)
        app.click(screen.button1)
        assert screen.label1.Caption == "Clicked 2 times"
    finally:
        app.close()


@pytest.mark.library
def test_handler_arities(write_rfm):
    from ccl.screen import launch

    rfm = write_rfm()
    seen = []

    class Main(Screen, rfm=rfm):
        def form_create(self):
            seen.append("none")

        def button1_click(self, sender):
            seen.append(sender.Name)

        @on("label1.click")
        def two(self, sender): ...

    app, screen = launch(Main)
    try:
        app.click(screen.button1)
        assert seen == ["none", "button1"]
    finally:
        app.close()


@pytest.mark.library
def test_unknown_attribute_raises_attribute_error(write_rfm):
    from ccl.screen import launch

    rfm = write_rfm()

    class Main(Screen, rfm=rfm):
        def form_create(self): ...
        def button1_click(self): ...

    app, screen = launch(Main)
    try:
        with pytest.raises(AttributeError, match="nope"):
            screen.nope
        with pytest.raises(AttributeError, match="button1"):
            screen.buton1
    finally:
        app.close()


@pytest.mark.library
def test_run_ends_when_the_screen_closes(write_rfm):
    from ccl import run

    rfm = write_rfm()

    class Main(Screen, rfm=rfm):
        def form_create(self):
            self.close()

        def button1_click(self): ...

    run(Main)


@pytest.mark.library
def test_closing_the_form_ends_the_program_unless_the_screen_was_replaced(write_rfm):
    from ccl.screen import launch

    rfm = write_rfm(PLAIN)

    class Main(Screen, rfm=rfm): ...

    ended = []
    app, replaced = launch(Main)
    app2, live = launch(Main)
    app.terminate = lambda: ended.append("replaced")
    app2.terminate = lambda: ended.append("live")
    try:
        replaced._replaced = True  # what a reload sets before it closes the old form (its OnClose may come later)
        replaced.form.Close()
        assert ended == []
        live.form.Close()
        assert ended == ["live"]
    finally:
        app.close()
        app2.close()


def test_relative_rfm_is_found_next_to_the_defining_file(tmp_path, monkeypatch, write_rfm):
    import importlib.util
    import sys

    write_rfm(PLAIN)
    (tmp_path / "defmod.py").write_text('from ccl import Screen\n\n\nclass Main(Screen, rfm="unit1.rfm"): ...\n')
    monkeypatch.setattr(sys, "argv", ["pytest"])  # not the program's folder, as under a test runner
    monkeypatch.delattr(sys, "frozen", raising=False)
    spec = importlib.util.spec_from_file_location("defmod", tmp_path / "defmod.py")
    module = importlib.util.module_from_spec(spec)
    sys.modules["defmod"] = module
    try:
        spec.loader.exec_module(module)
        assert module.Main.rfm_path == (tmp_path / "unit1.rfm").resolve()
    finally:
        del sys.modules["defmod"]


def test_a_two_argument_handler_needs_an_event_with_arguments(write_rfm):
    rfm = write_rfm(PLAIN)
    with pytest.raises(ScreenError, match=r"click.*no arguments"):

        class Main(Screen, rfm=rfm):
            @on("button1.click")
            def two(self, sender, args): ...

    with pytest.raises(ScreenError, match=r"create.*no arguments"):

        class Other(Screen, rfm=rfm):
            @on("create")
            def made(self, sender, args): ...


def test_on_works_on_underscore_methods_and_designer_names(write_rfm):
    rfm = write_rfm(FORM.replace("button1_click", "_clicked"))

    class Main(Screen, rfm=rfm):
        def form_create(self): ...
        def _clicked(self): ...

        @on("label1.click")
        def _private(self): ...

    got = {(b.component, b.event, b.method) for b in Main.bindings}
    assert ("button1", "OnClick", "_clicked") in got and ("label1", "OnClick", "_private") in got


COLLECTION = """object Form1: Form
  object panel1: Panel
    Items = <
      item
        Caption = 'a'
      end
      item
        Caption = 'b'
      end
    >
    OnClick = p_click
    object inner1: Panel
      OnClick = in_click
    end
    OnDblClick = p_dbl
  end
  Object label1: Label
  End
  inherited button1: Button
    OnClick = b_click
  end
end
"""


def test_collection_items_do_not_close_objects_and_keywords_are_case_insensitive(write_rfm):
    rfm = write_rfm(COLLECTION)

    class Main(Screen, rfm=rfm):
        def p_click(self): ...
        def in_click(self): ...
        def p_dbl(self): ...
        def b_click(self): ...

    got = {(b.component, b.event, b.method) for b in Main.bindings}
    assert got == {("panel1", "OnClick", "p_click"), ("inner1", "OnClick", "in_click"), ("panel1", "OnDblClick", "p_dbl"), ("button1", "OnClick", "b_click")}
    assert set(Main.components) == {"Form1", "panel1", "inner1", "label1", "button1"}


def test_an_unbalanced_end_names_its_line(write_rfm):
    rfm = write_rfm("object Form1: Form\nend\nend\n")
    with pytest.raises(ScreenError, match=r"line 3"):

        class Main(Screen, rfm=rfm): ...


def test_frozen_form_is_found_next_to_the_module_then_in_the_bundle(tmp_path, monkeypatch):
    import sys
    import types

    from ccl.screen import _form_path

    bundle, ui = tmp_path / "bundle", tmp_path / "bundle" / "ui"
    ui.mkdir(parents=True)
    module = types.ModuleType("frozenmod")
    module.__file__ = str(ui / "screens.pyc")
    monkeypatch.setitem(sys.modules, "frozenmod", module)
    monkeypatch.setattr(sys, "frozen", True, raising=False)
    monkeypatch.setattr(sys, "_MEIPASS", str(bundle), raising=False)
    (ui / "unit1.rfm").write_text("x")
    assert _form_path("unit1.rfm", "frozenmod") == ui / "unit1.rfm"
    (ui / "unit1.rfm").unlink()
    (bundle / "unit1.rfm").write_text("x")
    assert _form_path("unit1.rfm", "frozenmod") == bundle / "unit1.rfm"


@pytest.mark.library
def test_a_failing_close_handler_still_ends_the_program(write_rfm):
    from ccl.screen import launch

    rfm = write_rfm(PLAIN)

    class Main(Screen, rfm=rfm):
        @on("close")
        def closing(self, sender, args):
            raise RuntimeError("boom")

    ended = []
    app, screen = launch(Main)
    app.terminate = lambda: ended.append(1)
    try:
        screen.form.Close()
        assert ended == [1]
    finally:
        app.close()


@pytest.mark.library
def test_a_close_handler_can_cancel_the_close(write_rfm):
    from ccl.screen import launch

    rfm = write_rfm(PLAIN)

    class Main(Screen, rfm=rfm):
        @on("close")
        def closing(self, sender, args):
            args.set_int("action", 0)  # caNone: stay open

    ended = []
    app, screen = launch(Main)
    app.terminate = lambda: ended.append(1)
    try:
        screen.form.Close()
        assert ended == []
    finally:
        app.close()
