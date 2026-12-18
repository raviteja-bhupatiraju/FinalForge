from .base import Inline


class Text(Inline):
    def __init__(self, value: str) -> None:
        super().__init__()
        self.value = value

    def accept(self, visitor):
        return visitor.visit_text(self)


class Emphasis(Inline):
    strong = False

    def accept(self, visitor):
        return visitor.visit_emphasis(self)


class Link(Inline):
    def __init__(self, url: str, title: str | None = None, *content: Inline) -> None:
        super().__init__(*content)
        self.url = url
        self.title = title

    def accept(self, visitor):
        return visitor.visit_link(self)


class Image(Link):
    alt: str = ""

    def accept(self, visitor):
        return visitor.visit_image(self)
