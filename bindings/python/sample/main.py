"""CCL straight from Python: a window with a button and a label, declared as a class.

No Rust and no cargo are involved: `ccl.dll` (CCL's precompiled C library) sits in this folder and the `ccl` package
talks to it with ctypes.  Run it with `python main.py` or `uv run main.py` (F9 in Final Forge).  Save this file or
`unit1.rfm` (the form the designer edits) while it runs and the window reopens at once.
"""

from ccl import Screen, on, run


class Main(Screen, rfm="unit1.rfm"):
    clicks = 0  # state restarts when the window is reopened by a reload

    @on("create")
    def start(self):
        self.label1.Caption = "Set by OnCreate"

    @on("button1.click")
    def count(self):
        self.clicks += 1
        self.label1.Caption = f"Clicked {self.clicks} time{'' if self.clicks == 1 else 's'}"


if __name__ == "__main__":
    run(Main, reload=True)
