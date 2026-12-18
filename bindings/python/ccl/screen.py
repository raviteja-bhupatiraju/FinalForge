"""Declarative screens: a form is a class, its handlers are methods.

    class Main(Screen, rfm="unit1.rfm"):
        @on("button1.click")
        def count(self):
            self.label1.Caption = "Clicked"

    run(Main)

The metaclass reads the `.rfm` when the class is made, so a wrong component or event name fails there, with the line.
"""

from __future__ import annotations

import contextlib
import difflib
import inspect
import re
import sys
from collections.abc import Callable
from pathlib import Path
from typing import Any, NamedTuple, TypeVar

from . import classes
from ._core import App, Component, CclError
from ._paths import resource

__all__ = ["Screen", "ScreenError", "launch", "on", "run"]

F = TypeVar("F", bound=Callable[..., Any])


class ScreenError(Exception):
    """A mistake in a screen class (a wrong component, event or handler), found when the class is made."""


class Binding(NamedTuple):
    """`method` of the screen answers `event` of `component` and takes `arity` arguments (0: none, 1: sender, 2: sender, args)."""

    component: str
    event: str
    method: str
    arity: int


class _Form(NamedTuple):
    components: dict[str, str]  # name -> CCL class, the form first
    refs: list[tuple[int, str, str, str]]  # (line, component, event, method) of the designer's `OnXxx = method`
    plain: str  # the text without those lines (they are bound by the screen)


_OBJECT = re.compile(r"^\s*(?:object|inherited|inline)\s+(\w+)\s*:\s*(\w+)\s*$", re.I)
_ITEM = re.compile(r"^\s*item\s*$", re.I)
_END = re.compile(r"^\s*end\s*$", re.I)
_HANDLER = re.compile(r"^\s*(On\w+)\s*=\s*([A-Za-z_]\w*)\s*$")


def on(*targets: str) -> Callable[[F], F]:
    """Binds the method to `"component.event"` (`"button1.click"`); a bare `"event"` is the form's own."""
    if not targets:
        raise TypeError("on() needs a target such as 'button1.click'")

    def mark(method: F) -> F:
        method._ccl_on = (*getattr(method, "_ccl_on", ()), *targets)  # type: ignore[attr-defined]
        return method

    return mark


def _event_name(word: str) -> str:
    """`click` -> `OnClick`, `key_down` -> `OnKeyDown`; `OnClick` stays."""
    if word.startswith("On") and word[2:3].isupper():
        return word
    return "On" + "".join(part.capitalize() for part in word.split("_"))


def _event_has_args(typed: type[Component], event: str) -> bool:
    """Whether the typed event passes `EventArgs` (its handler type, in the generated class, says so)."""
    return "EventArgs" in str(getattr(typed, event).fget.__annotations__.get("return", ""))


def _typed(class_name: str) -> type[Component] | None:
    found = getattr(classes, class_name, None)
    return found if isinstance(found, type) and issubclass(found, Component) else None


def _form_path(rfm: str, module_name: str) -> Path:
    """A relative `rfm` is next to the file that defines the class (like QML); a packed app also tries the bundle's root."""
    if Path(rfm).is_absolute():
        return Path(rfm)
    file = getattr(sys.modules.get(module_name), "__file__", None)
    beside = Path(file).resolve().parent / rfm if file else None
    if getattr(sys, "frozen", False):
        return beside if beside is not None and beside.is_file() else resource(rfm)
    return beside if beside is not None else resource(rfm)


def _read(path: Path, owner: str) -> str:
    try:
        data = path.read_bytes()
    except OSError as e:
        raise ScreenError(f"{owner}: cannot read the form file {path}: {e.strerror}") from None
    return data.decode("utf-8-sig").replace("\r\n", "\n").replace("\r", "\n")


def _parse(text: str) -> _Form:
    components: dict[str, str] = {}
    refs: list[tuple[int, str, str, str]] = []
    plain: list[str] = []
    blocks: list[str | None] = []  # open `object`s (their name) and collection `item`s (None), each closed by `end`
    for number, line in enumerate(text.split("\n"), 1):
        if m := _OBJECT.match(line):
            components[m[1]] = m[2]
            blocks.append(m[1])
        elif _ITEM.match(line):
            blocks.append(None)
        elif _END.match(line):
            if not blocks:
                raise ScreenError(f"line {number}: 'end' without an object or item to close")
            blocks.pop()
        elif (m := _HANDLER.match(line)) and blocks and blocks[-1] is not None:
            refs.append((number, blocks[-1], m[1], m[2]))
            line = ""  # keeps the line numbers
        plain.append(line)
    return _Form(components, refs, "\n".join(plain))


def _arity(function: Callable[..., Any], owner: str, method: str) -> int:
    params = inspect.signature(function).parameters.values()
    if any(p.kind is p.VAR_POSITIONAL for p in params):
        return 2
    count = sum(p.kind in (p.POSITIONAL_ONLY, p.POSITIONAL_OR_KEYWORD) for p in params) - 1  # self
    if not 0 <= count <= 2:
        raise ScreenError(f"{owner}.{method} takes {count} arguments besides self; a handler takes none, (sender) or (sender, args)")
    return count


def _methods(cls: type) -> dict[str, Callable[..., Any]]:
    """The screen's own methods (base classes first, so an override wins), without `__dunder__` names."""
    found: dict[str, Callable[..., Any]] = {}
    for klass in reversed(cls.__mro__):
        if klass is object or klass.__name__ == "Screen" and klass.__module__ == __name__:
            continue
        found.update({n: v for n, v in vars(klass).items() if inspect.isfunction(v) and not (n.startswith("__") and n.endswith("__"))})
    return found


def _collect(cls: type, form: _Form, path: Path) -> tuple[Binding, ...]:
    owner, comps = cls.__name__, form.components
    methods = _methods(cls)
    found: list[Binding] = []

    def add(component: str, word: str, method: str, where: str) -> None:
        typed = _typed(comps[component])
        if typed is None:
            raise ScreenError(f"{owner}: {where}: {component} is a {comps[component]}, which has no handlers in this version")
        event = _event_name(word)
        if not isinstance(getattr(typed, event, None), property):
            raise ScreenError(f"{owner}: {where}: {component} ({comps[component]}) has no event {word!r} ({event})")
        binding = Binding(component, event, method, _arity(methods[method], owner, method))
        if binding.arity == 2 and not _event_has_args(typed, event):
            raise ScreenError(f"{owner}: {where}: {component}.{word} has no arguments, so {method} takes () or (sender), not (sender, args)")
        if binding not in found:
            found.append(binding)

    for line, component, event, method in form.refs:
        if method not in methods:
            raise ScreenError(f"{owner}: {event} = {method} (line {line} of {path.name}) has no method {method} in {owner}")
        add(component, event, method, f"line {line} of {path.name}")
    first = next(iter(comps))
    for method, function in methods.items():
        for target in getattr(function, "_ccl_on", ()):
            component, _, word = target.partition(".") if "." in target else (first, "", target)
            if component not in comps:
                close = difflib.get_close_matches(component, comps, n=1)
                hint = f"; did you mean {close[0]!r}?" if close else ""
                raise ScreenError(f"{owner}: @on({target!r}) on {method}: no component {component!r} in {path.name}{hint}")
            add(component, word, method, f"@on({target!r}) on {method}")
        if hasattr(function, "_ccl_on") or method.startswith("_"):  # private helpers are never bound by name
            continue
        for component in sorted(comps, key=len, reverse=True):  # `button1_click`: the longest component name wins
            word = method[len(component) + 1 :]
            if method.startswith(component + "_") and isinstance(getattr(_typed(comps[component]), _event_name(word), None), property):
                add(component, word, method, f"method {method}")
                break
    return tuple(found)


class FormMeta(type):
    """Reads the `.rfm` named by `rfm=` and collects the screen's bindings when the class is made."""

    def __new__(mcls, name: str, bases: tuple[type, ...], ns: dict[str, Any], rfm: str | None = None, **kw: Any):
        cls = super().__new__(mcls, name, bases, ns, **kw)
        parent = next((b for b in bases if getattr(b, "rfm_name", None)), None)
        rfm = rfm or (parent.rfm_name if parent else None)
        if rfm is not None:
            path = parent.rfm_path if parent and rfm == parent.rfm_name else _form_path(rfm, ns.get("__module__", ""))
            try:
                form = _parse(_read(path, name))
            except ScreenError as error:
                raise ScreenError(f"{name}: {path.name}: {error}") from None
            cls.rfm_name, cls.rfm_path, cls.rfm_text = rfm, path, form.plain
            cls.components = form.components
            cls.bindings = _collect(cls, form, path)
        return cls

    def __init__(cls, name: str, bases: tuple[type, ...], ns: dict[str, Any], rfm: str | None = None, **kw: Any) -> None:
        super().__init__(name, bases, ns, **kw)


class Screen(metaclass=FormMeta):
    """Base of a form class: `self.form` is the form, `self.<component>` its components, `self.close()` ends the program."""

    components: dict[str, str] = {}
    bindings: tuple[Binding, ...] = ()

    def __init__(self, app: App, form: Component) -> None:
        self.app = app
        self.form = form

    def __getattr__(self, name: str) -> Any:
        if name.startswith("_") or name in ("app", "form"):
            raise AttributeError(name)
        comps = type(self).components
        if name in comps:
            return self.form if name == next(iter(comps)) else self.form.find(name, _typed(comps[name]) or Component)
        close = difflib.get_close_matches(name, comps, n=1)
        hint = f"; did you mean {close[0]!r}?" if close else ""
        raise AttributeError(f"{type(self).__name__} has no attribute or component {name!r}{hint}")

    def close(self) -> None:
        self.app.terminate()


def _dispatcher(screen: Screen, bindings: list[Binding]) -> Callable[..., None]:
    calls = [(getattr(screen, b.method), b.arity) for b in bindings]

    def call(sender: Component, *args: Any) -> None:
        for method, arity in calls:
            if arity == 0:
                method()
            elif arity == 1:
                method(sender)
            else:
                method(sender, *args)

    return call


def _wire(screen: Screen) -> None:
    comps = type(screen).components
    form_name = next(iter(comps))
    groups: dict[tuple[str, str], list[Binding]] = {}
    for b in type(screen).bindings:
        groups.setdefault((b.component, b.event), []).append(b)
    for (component, event), bindings in groups.items():
        if component == form_name and event in ("OnCreate", "OnClose"):
            continue  # OnCreate fired while loading, before anything could be bound; OnClose is set below
        setattr(getattr(screen, component), event, _dispatcher(screen, bindings))
    closers = groups.get((form_name, "OnClose"))
    on_close = _dispatcher(screen, closers) if closers else None

    def closing(sender: Component, *args: Any) -> None:
        try:
            if on_close:
                on_close(sender, *args)
        finally:  # a failing handler must not leave a windowless program running
            cancelled = bool(args) and args[0].get_int("action") == 0  # the handler chose caNone: the window stays
            if not cancelled and not getattr(screen, "_replaced", False):  # a reload closes the old form without ending the program
                screen.app.terminate()

    screen.form.OnClose = closing  # type: ignore[attr-defined]
    if (form_name, "OnCreate") in groups:
        _dispatcher(screen, groups[(form_name, "OnCreate")])(screen.form)


def _attach(app: App, cls: type[Screen]) -> Screen:
    """Loads the screen's form into `app` (not shown) and binds its handlers."""
    if not cls.components:
        raise ScreenError(f"{cls.__name__} has no form: write class {cls.__name__}(Screen, rfm='unit1.rfm')")
    form = app.load_form(cls.rfm_text)
    try:
        screen = cls(app, form)
        _wire(screen)
    except BaseException:
        with contextlib.suppress(CclError):
            form.Release()  # nobody holds it: without this it would keep running its handlers and timers
        raise
    return screen


def launch(cls: type[Screen], widgetset: str | None = None) -> tuple[App, Screen]:
    """The App and the screen's live instance, loaded and wired but not shown (for tests: `CCL_WIDGETSET=text` runs without a window).

    Close the App when done: `app.close()`."""
    app = App(widgetset)
    try:
        return app, _attach(app, cls)
    except BaseException:
        app.close()
        raise


def run(screen: type[Screen], *, reload: bool = False, widgetset: str | None = None) -> None:
    """Shows the screen and runs the program until its window closes (or `self.close()`).

    `reload=True` watches the form and the project's `.py` files and reopens the screen when one changes (not in a packed app).
    """
    from . import reload as live

    app = App(widgetset)
    try:
        timer = live.open_host(app) if reload and not getattr(sys, "frozen", False) else None  # before any screen
        instance = _attach(app, screen)
        if timer is not None:
            live.start_reload(app, instance, timer)
        app.run(instance.form)
    finally:
        app.close()
