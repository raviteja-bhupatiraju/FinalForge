import abc
from pathlib import Path
from typing import Iterable, Optional

from plugkit.api import Plugin, PluginInfo, Context


class Loader(abc.ABC):
    @abc.abstractmethod
    def scan(self) -> Iterable[PluginInfo]: ...

    @abc.abstractmethod
    def load(self, info: PluginInfo, ctx: Context) -> Optional[Plugin]: ...


class DirectoryLoader(Loader):
    def __init__(self, root: Path, *, recursive: bool = False) -> None:
        self.root = root
        self.recursive = recursive
        self._cache: dict[str, PluginInfo] = {}

    def scan(self) -> Iterable[PluginInfo]:
        return self._cache.values()

    def load(self, info: PluginInfo, ctx: Context) -> Optional[Plugin]:
        return None


class EntryPointLoader(Loader):
    group = "plugkit.plugins"

    def scan(self) -> Iterable[PluginInfo]:
        return []

    def load(self, info, ctx):
        return None


class CompositeLoader(Loader):
    def __init__(self, *loaders: Loader) -> None:
        self.children: tuple[Loader, ...] = loaders

    def scan(self) -> Iterable[PluginInfo]:
        for c in self.children:
            yield from c.scan()

    def load(self, info: PluginInfo, ctx: Context) -> Optional[Plugin]:
        return next((p for c in self.children if (p := c.load(info, ctx))), None)
