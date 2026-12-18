"""The sample project (what the Python template creates) works headless."""

import importlib.util
import sys
from pathlib import Path

import pytest

SAMPLE = Path(__file__).resolve().parent.parent / "sample"


@pytest.fixture
def sample_main():
    spec = importlib.util.spec_from_file_location("sample_main", SAMPLE / "main.py")
    module = importlib.util.module_from_spec(spec)
    sys.modules["sample_main"] = module
    spec.loader.exec_module(module)
    yield module
    del sys.modules["sample_main"]


@pytest.mark.library
def test_sample_sets_the_label_and_counts_clicks(sample_main):
    from ccl import launch

    app, screen = launch(sample_main.Main)
    try:
        assert screen.label1.Caption == "Set by OnCreate"
        app.click(screen.button1)
        assert screen.label1.Caption == "Clicked 1 time"
        app.click(screen.button1)
        assert screen.label1.Caption == "Clicked 2 times"
    finally:
        app.close()
