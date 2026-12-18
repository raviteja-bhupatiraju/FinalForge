"""Where a program's own files (forms, images, the CCL library) are: in the bundle when frozen, else next to the entry script."""

from __future__ import annotations

import sys
from pathlib import Path


def base_dir() -> Path:
    """The folder of the program's files: PyInstaller's bundle when frozen, else the folder of the entry script."""
    if getattr(sys, "frozen", False):
        return Path(getattr(sys, "_MEIPASS", None) or Path(sys.executable).parent)
    return Path(sys.argv[0]).resolve().parent if sys.argv and sys.argv[0] else Path.cwd().resolve()


def resource(name: str) -> Path:
    """The path of the file `name` that ships with the program (an absolute `name` is returned as it is)."""
    return base_dir() / name
