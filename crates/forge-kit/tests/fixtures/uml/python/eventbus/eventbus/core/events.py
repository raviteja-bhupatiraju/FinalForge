from __future__ import annotations

import enum
import time
import uuid
from dataclasses import dataclass, field
from typing import Any, Generic, Optional, TypeVar

P = TypeVar("P")


class EventKind(enum.Enum):
    CREATED = enum.auto()
    UPDATED = enum.auto()
    DELETED = enum.auto()

    @property
    def is_mutation(self) -> bool:
        return self is not EventKind.CREATED


@dataclass(frozen=True)
class Event(Generic[P]):
    kind: EventKind
    payload: P
    source: Optional["EventSource"] = None
    id: str = field(default_factory=lambda: uuid.uuid4().hex)
    created: float = field(default_factory=time.time)
    meta: dict[str, Any] = field(default_factory=dict)

    def with_meta(self, **kw: Any) -> "Event[P]":
        return Event(self.kind, self.payload, self.source, self.id, self.created, {**self.meta, **kw})


class EventSource:
    """Anything that can emit events."""

    def __init__(self, name: str) -> None:
        self.name = name
        self._last: Event | None = None

    def emit(self, bus: "EventBus", kind: EventKind, payload: Any) -> Event:
        ev = Event(kind, payload, self)
        self._last = ev
        bus.publish(ev)
        return ev


class Cancellable:
    def __init__(self) -> None:
        self.cancelled = False

    def cancel(self) -> None:
        self.cancelled = True


class CancellableEvent(Event[P], Cancellable):
    pass


from .bus import EventBus  # noqa: E402  (circular on purpose)
