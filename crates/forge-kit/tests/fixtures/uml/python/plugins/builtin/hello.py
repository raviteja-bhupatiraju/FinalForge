from plugkit.api import Plugin, PluginFactory, PluginInfo, Version, Context, Capability
from plugkit.ui.widgets import Widget, Label, Panel
from plugkit.loaders.base import Loader, DirectoryLoader
from plugkit.loaders.registry import register


class HelloPlugin(Plugin):
    info = PluginInfo("hello", Version(1, 0), capabilities=Capability.READ)

    def __init__(self, ctx: Context) -> None:
        super().__init__(ctx)
        self.panel = Panel()
        self.greeting = Label("hi")

    def _on_activate(self) -> None:
        self.panel.add(self.greeting)

    @property
    def widgets(self) -> list[Widget]:
        return [self.panel]


@register("hello")
class HelloFactory(PluginFactory):
    def create_plugin(self, ctx: Context) -> Plugin:
        return HelloPlugin(ctx)

    def create_widget(self, plugin: Plugin) -> Widget:
        return Label(plugin.info.name)

    def create_loader(self) -> Loader:
        return DirectoryLoader(None)
