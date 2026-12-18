import asyncio
import logging
from collections import defaultdict
from threading import RLock
from typing import Iterable, Optional, TYPE_CHECKING

from .events import Event, EventKind
from .subscription import Subscription, FunctionSubscription, Filter, Callback

if TYPE_CHECKING:
    from ..transport.base import Transport
    from ..handlers.registry import HandlerRegistry

log = logging.getLogger(__name__)


class BusError(Exception):
    pass


class DeadEvent(Event):
    """Published when nobody listened."""


class EventBus:
    def __init__(self, name: str = "default", transport: Optional["Transport"] = None) -> None:
        self.name = name
        self._subs: dict[EventKind, list[Subscription]] = defaultdict(list)
        self._lock = RLock()
        self.transport = transport
        self.registry: "HandlerRegistry | None" = None
        self.dead: list[DeadEvent] = []

    def subscribe(self, kind: EventKind, fn: Callback, *, filter: Filter | None = None) -> Subscription:
        sub = FunctionSubscription(fn, filter=filter)
        with self._lock:
            self._subs[kind].append(sub)
        return sub

    def publish(self, event: Event) -> int:
        delivered = 0
        for sub in self._snapshot(event.kind):
            if sub.filter is None or sub.filter.matches(event):
                sub.deliver(event)
                delivered += 1
        if not delivered:
            self.dead.append(DeadEvent(event.kind, event))
        if self.transport:
            self.transport.send(event)
        return delivered

    def _snapshot(self, kind: EventKind) -> Iterable[Subscription]:
        with self._lock:
            return sorted(self._subs.get(kind, []))

    @classmethod
    def default(cls) -> "EventBus":
        return cls()

    @staticmethod
    def version() -> str:
        return "1"


class AsyncEventBus(EventBus):
    def __init__(self, loop: asyncio.AbstractEventLoop | None = None, **kw) -> None:
        super().__init__(**kw)
        self.loop = loop or asyncio.get_event_loop()
        self.queue: asyncio.Queue[Event] = asyncio.Queue()

    async def publish_async(self, event: Event) -> int:
        await self.queue.put(event)
        return self.publish(event)

    async def drain(self) -> list[Event]:
        out = []
        while not self.queue.empty():
            out.append(await self.queue.get())
        return out
