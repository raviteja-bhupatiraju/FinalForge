import html
from io import StringIO

from .base import Visitor
from ..nodes import Document, Text, Node


class HtmlRenderer(Visitor[str]):
    def __init__(self, pretty: bool = False) -> None:
        self.pretty = pretty
        self._out = StringIO()
        self._depth = 0

    def render(self, doc: Document) -> str:
        return doc.accept(self)

    def visit_document(self, n: Document) -> str:
        return "".join(c.accept(self) for c in n)

    def visit_text(self, n: Text) -> str:
        return html.escape(n.value)

    def __getattr__(self, name: str):
        if name.startswith("visit_"):
            return lambda n: "".join(c.accept(self) for c in n)
        raise AttributeError(name)


class OutlineBuilder(Visitor[list]):
    class Entry:
        level: int
        title: str

    def __init__(self) -> None:
        self.entries: list[OutlineBuilder.Entry] = []
