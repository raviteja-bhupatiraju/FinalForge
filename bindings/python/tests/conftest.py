"""Shared test setup: the `ccl` package is imported from the folder above; tests marked `library` need CCL's C library."""

import os
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
os.environ.setdefault("CCL_WIDGETSET", "text")

FORM = """object Form1: Form
  Caption = 'T'
  ClientWidth = 360
  OnCreate = form_create
  object button1: Button
    Left = 24
    Width = 120
    Caption = 'Click me'
    OnClick = button1_click
  end
  object label1: Label
    Left = 24
    Caption = 'Ready'
  end
end
"""

# The same form without the handler lines the designer writes.
PLAIN = "".join(line for line in FORM.splitlines(keepends=True) if "On" not in line.split("=")[0])


def pytest_configure(config: pytest.Config) -> None:
    config.addinivalue_line("markers", "library: needs CCL's C library (ccl.dll, libccl.so)")


def pytest_collection_modifyitems(items: list[pytest.Item]) -> None:
    from ccl import CclError, find_library

    try:
        find_library()
        return
    except CclError:
        pass
    skip = pytest.mark.skip(reason="CCL's C library not found (set CCL_CAPI_LIBRARY)")
    for item in items:
        if "library" in item.keywords:
            item.add_marker(skip)


@pytest.fixture
def write_rfm(tmp_path: Path):
    def write(text: str = FORM, name: str = "unit1.rfm", newline: str | None = None, bom: bool = False) -> str:
        path = tmp_path / name
        data = text.replace("\n", newline) if newline else text
        path.write_bytes((b"\xef\xbb\xbf" if bom else b"") + data.encode("utf-8"))
        return str(path)

    return write
