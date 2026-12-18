from abc import ABC, abstractmethod
import json
import socket

from ..core.events import Event


class Transport(ABC):
    @abstractmethod
    def send(self, event: Event) -> None:
        ...

    @abstractmethod
    def close(self) -> None:
        ...

    def encode(self, event: Event) -> bytes:
        return json.dumps({"kind": event.kind.name}).encode()


class NullTransport(Transport):
    def send(self, event: Event) -> None:
        pass

    def close(self) -> None:
        pass


class SocketTransport(Transport):
    def __init__(self, host: str, port: int) -> None:
        self.sock: socket.socket | None = None
        self.addr: tuple[str, int] = (host, port)
        self._sent = 0

    def send(self, event: Event) -> None:
        assert self.sock is not None
        self.sock.sendall(self.encode(event))
        self._sent += 1

    def close(self) -> None:
        if self.sock:
            self.sock.close()


class BufferedTransport(Transport):
    def __init__(self, inner: Transport, capacity: int = 100) -> None:
        self.inner = inner
        self.buffer: list[Event] = []
        self.capacity = capacity

    def send(self, event: Event) -> None:
        self.buffer.append(event)
        if len(self.buffer) >= self.capacity:
            self.flush()

    def flush(self) -> None:
        for e in self.buffer:
            self.inner.send(e)
        self.buffer.clear()

    def close(self) -> None:
        self.flush()
        self.inner.close()
