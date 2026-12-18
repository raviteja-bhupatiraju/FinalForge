import sys
from pathlib import Path

import pytest

from ccl import CclError, find_library, library_name, resource
from ccl._paths import base_dir


def test_base_dir_is_the_bundle_when_frozen(monkeypatch, tmp_path):
    monkeypatch.setattr(sys, "frozen", True, raising=False)
    monkeypatch.setattr(sys, "_MEIPASS", str(tmp_path), raising=False)
    assert base_dir() == tmp_path


def test_base_dir_is_the_script_folder_unfrozen(monkeypatch, tmp_path):
    monkeypatch.delattr(sys, "frozen", raising=False)
    monkeypatch.setattr(sys, "argv", [str(tmp_path / "main.py")])
    monkeypatch.chdir(Path(__file__).parent)
    assert base_dir() == tmp_path.resolve()


def test_base_dir_falls_back_to_cwd_without_a_script(monkeypatch, tmp_path):
    monkeypatch.delattr(sys, "frozen", raising=False)
    monkeypatch.setattr(sys, "argv", [""])
    monkeypatch.chdir(tmp_path)
    assert base_dir() == tmp_path.resolve()


def test_library_name_is_ccl():
    want = {"win32": "ccl.dll", "darwin": "libccl.dylib"}.get(sys.platform, "libccl.so")
    assert library_name() == want


def test_find_library_looks_in_the_bundle(monkeypatch, tmp_path):
    (tmp_path / library_name()).write_bytes(b"x")
    monkeypatch.setattr(sys, "frozen", True, raising=False)
    monkeypatch.setattr(sys, "_MEIPASS", str(tmp_path), raising=False)
    monkeypatch.delenv("CCL_CAPI_LIBRARY", raising=False)
    monkeypatch.chdir(Path(__file__).parent)
    assert Path(find_library()) == tmp_path / library_name()


def test_find_library_names_the_file_when_missing(monkeypatch, tmp_path):
    monkeypatch.setattr(sys, "frozen", True, raising=False)
    monkeypatch.setattr(sys, "_MEIPASS", str(tmp_path), raising=False)
    monkeypatch.delenv("CCL_CAPI_LIBRARY", raising=False)
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr("ccl._core.__file__", str(tmp_path / "pkg" / "_core.py"))
    with pytest.raises(CclError, match=library_name().replace(".", r"\.")):
        find_library()


def test_resource_with_spaces_and_non_ascii(monkeypatch, tmp_path):
    folder = tmp_path / "my äpp"
    folder.mkdir()
    monkeypatch.delattr(sys, "frozen", raising=False)
    monkeypatch.setattr(sys, "argv", [str(folder / "main.py")])
    assert resource("unit1.rfm") == folder.resolve() / "unit1.rfm"


def test_resource_keeps_an_absolute_path(tmp_path):
    assert resource(str(tmp_path / "a.rfm")) == tmp_path / "a.rfm"
