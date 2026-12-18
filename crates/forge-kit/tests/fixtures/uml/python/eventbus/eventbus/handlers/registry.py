from __future__ import annotations

from typing import Callable, Dict, Type, TypeVar

from ..core.bus import EventBus
from ..core.events import Event, EventKind
from ..core.subscription import Subscription

H = TypeVar("H", bound="Handler")


class Handler:
    kinds: tuple[EventKind, ...] = ()

    def __init__(self, bus: EventBus) -> None:
        self.bus = bus
        self.subscriptions: list[Subscription] = []

    def attach(self) -> None:
        for k in self.kinds:
            self.subscriptions.append(self.bus.subscribe(k, self.handle))

    def handle(self, event: Event) -> None:
        raise NotImplementedError

    def detach(self) -> None:
        for s in self.subscriptions:
            s.close()


class LoggingHandler(Handler):
    kinds = (EventKind.CREATED, EventKind.UPDATED, EventKind.DELETED)

    def handle(self, event: Event) -> None:
        print(event)


class HandlerRegistry:
    _instance: HandlerRegistry | None = None

    def __init__(self, bus: EventBus) -> None:
        self.bus = bus
        self.handlers: Dict[str, Handler] = {}
        self.factories: dict[str, Callable[[EventBus], Handler]] = {}

    def register(self, name: str, cls: Type[H]) -> Type[H]:
        self.factories[name] = cls
        return cls

    def create(self, name: str) -> Handler:
        h = self.factories[name](self.bus)
        self.handlers[name] = h
        return h

    @classmethod
    def instance(cls, bus: EventBus) -> "HandlerRegistry":
        if cls._instance is None:
            cls._instance = cls(bus)
        return cls._instance
