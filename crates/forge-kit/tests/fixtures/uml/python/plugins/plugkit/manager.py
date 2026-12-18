import importlib
import threading
from typing import Iterator, Mapping

from plugkit.api import Plugin, PluginFactory, PluginInfo, Context, PluginError, State
from plugkit.loaders.base import Loader


class PluginManager:
    _lock = threading.Lock()

    def __init__(self, loaders: list[Loader] | None = None) -> None:
        self.loaders = loaders or []
        self.plugins: dict[str, Plugin] = {}
        self.factories: Mapping[str, PluginFactory] = {}
        self.context = Context(self, {})
        self.failed: list[PluginError] = []

    def discover(self) -> Iterator[PluginInfo]:
        for loader in self.loaders:
            yield from loader.scan()

    def load(self, info: PluginInfo) -> Plugin | None:
        for loader in self.loaders:
            plugin = loader.load(info, self.context)
            if plugin is not None:
                self.plugins[info.name] = plugin
                return plugin
        self.failed.append(PluginError(info, "not found"))
        return None

    def active(self) -> list[Plugin]:
        return [p for p in self.plugins.values() if p.state == State.ACTIVE]

    def __iter__(self):
        return iter(self.plugins.values())

    def __len__(self) -> int:
        return len(self.plugins)
