from __future__ import annotations

import abc
from typing import TYPE_CHECKING, Iterator, Generic, TypeVar, overload

if TYPE_CHECKING:
    from ..visitors.base import Visitor

R = TypeVar("R")


class Span:
    __slots__ = ("start", "end")

    def __init__(self, start: int, end: int):
        self.start, self.end = start, end


class Node(abc.ABC):
    """Root of the document tree (composite + visitor)."""

    parent: Node | None = None
    span: Span | None = None

    def __init__(self, *children: Node) -> None:
        self._children: list[Node] = []
        for c in children:
            self.append(c)

    @abc.abstractmethod
    def accept(self, visitor: Visitor[R]) -> R:
        """Double dispatch."""

    def append(self, child: Node) -> None:
        child.parent = self
        self._children.append(child)

    @property
    def children(self) -> tuple[Node, ...]:
        return tuple(self._children)

    @overload
    def __getitem__(self, i: int) -> Node: ...
    @overload
    def __getitem__(self, i: slice) -> list[Node]: ...
    def __getitem__(self, i):
        return self._children[i]

    def walk(self) -> Iterator[Node]:
        yield self
        for c in self._children:
            yield from c.walk()

    def __iter__(self) -> Iterator[Node]:
        return iter(self._children)


class Block(Node):
    """Block-level node."""


class Inline(Node):
    """Inline node: no block children."""

    def append(self, child: Node) -> None:
        if not isinstance(child, Inline):
            raise TypeError(child)
        super().append(child)
