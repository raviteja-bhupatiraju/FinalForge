import weakref
from abc import ABC, abstractmethod
from typing import Callable, Protocol, Awaitable, Union

from .events import Event, EventKind

Callback = Callable[[Event], None]
AsyncCallback = Callable[[Event], Awaitable[None]]


class Filter(Protocol):
    def matches(self, event: Event) -> bool: ...


class KindFilter:
    def __init__(self, *kinds: EventKind) -> None:
        self.kinds = frozenset(kinds)

    def matches(self, event: Event) -> bool:
        return event.kind in self.kinds


class AndFilter:
    def __init__(self, left: Filter, right: Filter) -> None:
        self.left = left
        self.right = right

    def matches(self, event: Event) -> bool:
        return self.left.matches(event) and self.right.matches(event)


class Subscription(ABC):
    """A handle returned by subscribe()."""

    priority: int = 0

    def __init__(self, filter: Filter | None = None, once: bool = False) -> None:
        self.filter = filter
        self.once = once
        self._active = True

    @property
    def active(self) -> bool:
        return self._active

    def close(self) -> None:
        self._active = False

    @abstractmethod
    def deliver(self, event: Event) -> None: ...

    def __enter__(self) -> "Subscription":
        return self

    def __exit__(self, *exc) -> None:
        self.close()

    def __lt__(self, other: "Subscription") -> bool:
        return self.priority > other.priority


class FunctionSubscription(Subscription):
    def __init__(self, fn: Callback, **kw) -> None:
        super().__init__(**kw)
        self._fn = fn

    def deliver(self, event: Event) -> None:
        self._fn(event)


class WeakMethodSubscription(Subscription):
    def __init__(self, method, **kw) -> None:
        super().__init__(**kw)
        self._ref = weakref.WeakMethod(method)

    def deliver(self, event: Event) -> None:
        fn = self._ref()
        if fn is not None:
            fn(event)
