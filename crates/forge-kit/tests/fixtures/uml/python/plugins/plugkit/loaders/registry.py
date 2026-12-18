from typing import Callable, Type

from plugkit.api import PluginFactory

FACTORIES: dict[str, Callable[[], PluginFactory]] = {}


def register(kind: str):
    def deco(cls: Type[PluginFactory]) -> Type[PluginFactory]:
        FACTORIES[kind] = cls
        return cls
    return deco
