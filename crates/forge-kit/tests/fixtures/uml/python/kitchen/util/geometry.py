from dataclasses import dataclass


@dataclass
class Point:
    x: float = 0.0
    y: float = 0.0


class Vector(Point):
    def length(self) -> float:
        return (self.x**2 + self.y**2) ** 0.5

    def scale[N: (int, float)](self, k: N) -> "Vector":
        return self


class Stack[T]:
    def __init__(self) -> None:
        self.items: list[T] = []

    def push(self, item: T) -> None:
        self.items.append(item)


type PointList = list[Point]
