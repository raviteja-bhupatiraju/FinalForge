from dataclasses import dataclass, field
from enum import Enum, IntEnum
from typing import NamedTuple, TypedDict, Optional, ClassVar

from .base import Shape, Drawable, Canvas, Repository
from ..util.geometry import Point, Vector


class Unit(Enum):
    MM = "mm"
    CM = "cm"
    INCH = "in"


class Priority(IntEnum):
    LOW = 1
    HIGH = 2


class Rgb(NamedTuple):
    r: int
    g: int
    b: int


class Meta(TypedDict):
    title: str
    unit: Unit


@dataclass
class Circle(Shape, Drawable):
    radius: float = 1.0
    center: Point = field(default_factory=Point)
    tags: list[str] = field(default_factory=list)
    unit: Unit = Unit.MM
    count: ClassVar[int] = 0

    def area(self) -> float:
        return 3.14 * self.radius**2

    def perimeter(self) -> float:
        return 2 * 3.14 * self.radius

    def draw(self, canvas: Canvas) -> None:
        canvas.add(self)

    @property
    def visible(self) -> bool:
        return True


@dataclass(frozen=True)
class Rect(Shape):
    w: float
    h: float
    corners: tuple[Point, Point] = ()
    meta: Optional[Meta] = None
    colors: dict[str, Rgb] = field(default_factory=dict)

    def area(self) -> float:
        return self.w * self.h

    def perimeter(self) -> float:
        return 2 * (self.w + self.h)

    def move(self, by: Vector) -> "Rect":
        return self


class ShapeRepo(Repository[Shape]):
    def __init__(self, canvas: Canvas) -> None:
        super().__init__()
        self.canvas = canvas
        self.history: list[Circle | Rect] = []
        self.last: Optional[Circle] = None
