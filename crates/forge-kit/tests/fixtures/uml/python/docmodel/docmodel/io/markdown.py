from typing import Protocol, runtime_checkable, TextIO

from ..nodes import Document, Node


@runtime_checkable
class Parser(Protocol):
    def parse(self, source: str) -> Document: ...


@runtime_checkable
class Writer(Protocol):
    def write(self, doc: Document, out: TextIO) -> None: ...
    def flush(self) -> None: ...


class MarkdownParser:
    def __init__(self, strict: bool = False):
        self.strict = strict

    def parse(self, source: str) -> Document:
        return Document()


class MarkdownWriter:
    def write(self, doc: Document, out: TextIO) -> None:
        out.write("x")

    def flush(self) -> None:
        pass


class PartialWriter:
    def write(self, doc: Document, out: TextIO) -> None:
        pass
