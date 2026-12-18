from __future__ import annotations

from abc import ABC, abstractmethod
from typing import Generic, TypeVar, Optional

T = TypeVar("T")


class Widget(ABC):
    parent: Optional[Container] = None
    visible = True
    x = y = 0

    @abstractmethod
    def paint(self, surface: "Surface") -> None: ...

    def move(self, dx: int, dy: int) -> Widget:
        self.x += dx
        self.y += dy
        return self


class Container(Widget):
    def __init__(self) -> None:
        self.children: list[Widget] = []

    def add(self, w: Widget) -> None:
        w.parent = self
        self.children.append(w)

    def paint(self, surface: "Surface") -> None:
        for c in self.children:
            c.paint(surface)


class Panel(Container):
    border: int = 1


class Label(Widget):
    def __init__(self, text: str) -> None:
        self.text = text

    def paint(self, surface: "Surface") -> None:
        surface.draw_text(self.x, self.y, self.text)


class Input(Widget, Generic[T]):
    value: T

    def __init__(self, initial: T) -> None:
        self.value = initial
        self.listeners: list = []

    def paint(self, surface: "Surface") -> None: ...


class Surface:
    def draw_text(self, x: int, y: int, text: str) -> None: ...
