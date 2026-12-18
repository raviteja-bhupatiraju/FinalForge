"""CCL from Python, straight through its precompiled C library (no Rust, no cargo).

    from ccl import App, Button, Label

    app = App()
    form = app.load_form(RFM)
    button1 = form.find("button1", Button)
    button1.OnClick = lambda sender: ...
    app.run(form)

The classes are typed (properties under CCL's names, `OnX` event properties, methods), so an editor's IntelliSense knows
them.  `ccl.dll` (`libccl.so`, `libccl.dylib`) is looked for beside this package.
"""

from ._core import App, Color, Component, EventArgs, CclError, find_library, library_name
from .classes import *  # noqa: F403
from ._paths import resource
from .screen import Screen, ScreenError, launch, on, run

__all__ = ["App", "Color", "Component", "EventArgs", "CclError", "find_library", "library_name", "Screen", "ScreenError", "launch", "on", "run", "resource",
    "Form", "Label", "Button", "Edit", "Memo", "CheckBox", "RadioButton", "ListBox", "ComboBox", "Panel", "GroupBox", "ProgressBar", "Timer"]
