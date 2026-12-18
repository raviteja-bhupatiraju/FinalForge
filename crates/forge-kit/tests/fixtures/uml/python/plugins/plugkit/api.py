"""Public plugin API (abstract factory + template method)."""
import abc
import enum
import typing as t
from dataclasses import dataclass, field


class Capability(enum.Flag):
    NONE = 0
    READ = 1
    WRITE = 2
    NETWORK = 4
    ALL = READ | WRITE | NETWORK


class Version(t.NamedTuple):
    major: int
    minor: int = 0
    patch: int = 0


@dataclass(order=True)
class PluginInfo:
    name: str
    version: Version
    requires: list["PluginInfo"] = field(default_factory=list)
    capabilities: Capability = Capability.NONE
    author: t.Optional[str] = None


class PluginError(RuntimeError):
    def __init__(self, info: PluginInfo, msg: str) -> None:
        super().__init__(msg)
        self.info = info


class Plugin(metaclass=abc.ABCMeta):
    """Lifecycle: load -> activate -> deactivate."""

    info: t.ClassVar[PluginInfo]

    def __init__(self, ctx: "Context") -> None:
        self.ctx = ctx
        self._state: "State" = State.NEW

    def activate(self) -> None:
        self._on_activate()
        self._state = State.ACTIVE

    @abc.abstractmethod
    def _on_activate(self) -> None: ...

    def deactivate(self) -> None:
        self._state = State.STOPPED

    @property
    def state(self) -> "State":
        return self._state

    @abc.abstractproperty
    def widgets(self) -> t.Sequence["Widget"]: ...


class State(enum.IntEnum):
    NEW = 0
    ACTIVE = 1
    STOPPED = 2


class Context:
    def __init__(self, manager: "PluginManager", config: dict[str, t.Any]) -> None:
        self.manager = manager
        self.config = config
        self.services: dict[type, object] = {}

    def service(self, kind: type[t.Any]) -> t.Any:
        return self.services[kind]


class PluginFactory(abc.ABC):
    """Abstract factory: one family of related objects per plugin kind."""

    @abc.abstractmethod
    def create_plugin(self, ctx: Context) -> Plugin: ...

    @abc.abstractmethod
    def create_widget(self, plugin: Plugin) -> "Widget": ...

    @abc.abstractmethod
    def create_loader(self) -> "Loader": ...

    @classmethod
    def for_kind(cls, kind: str) -> "PluginFactory":
        from plugkit.loaders.registry import FACTORIES
        return FACTORIES[kind]()


from plugkit.ui.widgets import Widget  # noqa
from plugkit.loaders.base import Loader  # noqa
from plugkit.manager import PluginManager  # noqa
