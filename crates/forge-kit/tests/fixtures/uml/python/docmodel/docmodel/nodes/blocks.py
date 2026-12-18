import enum
from dataclasses import dataclass
from typing import Literal, Optional

from .base import Block, Node, Span
from .inlines import Inline


class Align(enum.Enum):
    LEFT = "left"
    CENTER = "center"
    RIGHT = "right"


class Document(Block):
    def __init__(self, title: str = "", *children: Block) -> None:
        super().__init__(*children)
        self.title = title
        self.meta: dict[str, str] = {}

    def accept(self, visitor):
        return visitor.visit_document(self)


class Paragraph(Block):
    def accept(self, visitor):
        return visitor.visit_paragraph(self)


class Heading(Block):
    def __init__(self, level: Literal[1, 2, 3, 4, 5, 6], *inlines: Inline) -> None:
        super().__init__(*inlines)
        self.level = level

    def accept(self, visitor):
        return visitor.visit_heading(self)


@dataclass
class CodeBlock(Block):
    code: str = ""
    language: Optional[str] = None
    span: Optional[Span] = None

    def accept(self, visitor):
        return visitor.visit_code_block(self)


class ListBlock(Block):
    ordered: bool = False

    def accept(self, visitor):
        return visitor.visit_list(self)


class ListItem(Block):
    checked: bool | None = None

    def accept(self, visitor):
        return visitor.visit_list_item(self)


class Table(Block):
    def __init__(self, header: list[list[Inline]], rows: list[list[list[Inline]]],
                 aligns: list[Align]) -> None:
        super().__init__()
        self.header = header
        self.rows = rows
        self.aligns = aligns

    def accept(self, visitor):
        return visitor.visit_table(self)
