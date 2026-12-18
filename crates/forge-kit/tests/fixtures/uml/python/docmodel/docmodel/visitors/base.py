from __future__ import annotations

from abc import ABC, abstractmethod
from typing import Generic, TypeVar

from ..nodes import (Document, Paragraph, Heading, CodeBlock, ListBlock, ListItem, Table,
                     Text, Emphasis, Link, Image, Node)

R = TypeVar("R")


class Visitor(ABC, Generic[R]):
    @abstractmethod
    def visit_document(self, n: Document) -> R: ...
    @abstractmethod
    def visit_paragraph(self, n: Paragraph) -> R: ...
    @abstractmethod
    def visit_heading(self, n: Heading) -> R: ...
    @abstractmethod
    def visit_code_block(self, n: CodeBlock) -> R: ...
    @abstractmethod
    def visit_list(self, n: ListBlock) -> R: ...
    @abstractmethod
    def visit_list_item(self, n: ListItem) -> R: ...
    @abstractmethod
    def visit_table(self, n: Table) -> R: ...
    @abstractmethod
    def visit_text(self, n: Text) -> R: ...
    @abstractmethod
    def visit_emphasis(self, n: Emphasis) -> R: ...
    @abstractmethod
    def visit_link(self, n: Link) -> R: ...
    @abstractmethod
    def visit_image(self, n: Image) -> R: ...


class WalkingVisitor(Visitor[None]):
    """Visits children by default."""

    def generic(self, n: Node) -> None:
        for c in n:
            c.accept(self)

    def visit_document(self, n): self.generic(n)
    def visit_paragraph(self, n): self.generic(n)
    def visit_heading(self, n): self.generic(n)
    def visit_code_block(self, n): pass
    def visit_list(self, n): self.generic(n)
    def visit_list_item(self, n): self.generic(n)
    def visit_table(self, n): pass
    def visit_text(self, n): pass
    def visit_emphasis(self, n): self.generic(n)
    def visit_link(self, n): self.generic(n)
    def visit_image(self, n): pass
