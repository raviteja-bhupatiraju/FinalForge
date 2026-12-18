from __future__ import annotations

from abc import ABC, abstractmethod
from typing import Protocol, Generic, TypeVar, TYPE_CHECKING, runtime_checkable

if TYPE_CHECKING:
    from .shapes2d import Circle
    from ..util.geometry import Point

T = TypeVar("T")


@runtime_checkable
class Drawable(Protocol):
    """Anything that can draw itself."""

    def draw(self, canvas: "Canvas") -> None: ...

    @property
    def visible(self) -> bool: ...


class Canvas:
    def __init__(self, width: int, height: int):
        self.width = width
        self.height = height
        self.items: list[Drawable] = []

    def add(self, item: Drawable) -> None:
        self.items.append(item)


class Serializable:
    """Mixin."""

    def to_json(self) -> str:
        return "{}"


class Loggable:
    """Mixin."""

    _log: list[str] = []

    def log(self, msg: str) -> None:
        self._log.append(msg)


class Shape(Serializable, Loggable, ABC):
    sides: int = 0
    _registry: dict[str, "Shape"] = {}
    __slots__ = ()

    def __init__(self, name: str, origin: Point | None = None):
        self.name = name
        self.origin: Point | None = origin
        self._parent: Shape | None = None
        self.__id: int = 0

    @abstractmethod
    def area(self) -> float: ...

    @abstractmethod
    def perimeter(self) -> float:
        raise NotImplementedError

    @property
    def label(self) -> str:
        return self.name

    @label.setter
    def label(self, value: str) -> None:
        self.name = value

    @classmethod
    def create(cls, kind: str) -> "Shape":
        raise NotImplementedError

    @staticmethod
    def unit() -> float:
        return 1.0

    async def render(self, canvas: Canvas) -> bytes:
        return b""

    def _helper(self) -> None: ...

    def __private(self) -> None: ...

    class Style:
        color: str = "black"
        width: int = 1


class Repository(Generic[T]):
    def __init__(self) -> None:
        self._items: dict[str, T] = {}

    def get(self, key: str) -> T | None:
        return self._items.get(key)

    def all(self) -> list[T]:
        return list(self._items.values())
