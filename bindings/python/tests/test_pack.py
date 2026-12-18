import os
import sys
from pathlib import Path

import pytest

from ccl import pack


def test_build_command_onedir_windowed(tmp_path):
    entry, lib = tmp_path / "main.py", tmp_path / "ccl.dll"
    command = pack.build_command(entry, "My App", onefile=False, console=False, data=[], library=lib)
    assert command == [
        sys.executable, "-m", "PyInstaller", "--noconfirm", "--onedir", "--windowed", "--name", "My App",
        "--paths", str(tmp_path), "--add-binary", f"{lib}{os.pathsep}.", str(entry),
    ]


def test_build_command_onefile_console(tmp_path):
    command = pack.build_command(tmp_path / "main.py", "app", onefile=True, console=True, data=[], library=tmp_path / "l.dll")
    assert "--onefile" in command and "--onedir" not in command and "--windowed" not in command


def test_library_and_data_are_added(tmp_path):
    forms = [tmp_path / "unit1.rfm", tmp_path / "a.png"]
    command = pack.build_command(tmp_path / "main.py", "app", onefile=False, console=False, data=forms, library=tmp_path / "l.dll")
    pairs = [command[i + 1] for i, word in enumerate(command) if word == "--add-data"]
    assert pairs == [f"{p}{os.pathsep}." for p in forms]
    assert command.count("--add-binary") == 1


def test_project_files_lists_forms_anywhere_and_assets_beside_entry(tmp_path):
    for name in ("unit1.rfm", "a.png", "icon.ico", "cfg.json", "x.txt", "main.py"):
        (tmp_path / name).write_text("x")
    (tmp_path / "ui").mkdir()
    (tmp_path / "ui" / "b.rfm").write_text("x")
    (tmp_path / "ui" / "c.png").write_text("x")
    for skipped in (".venv", "build", "dist", "tests", "__pycache__"):
        (tmp_path / skipped).mkdir()
        (tmp_path / skipped / "z.rfm").write_text("x")
    found = [p.relative_to(tmp_path).as_posix() for p in pack.project_files(tmp_path)]
    assert found == ["a.png", "cfg.json", "icon.ico", "ui/b.rfm", "unit1.rfm"]


def test_data_keeps_its_folder_in_the_bundle(tmp_path):
    entry = tmp_path / "main.py"
    command = pack.build_command(entry, "app", onefile=False, console=False, data=[tmp_path / "ui" / "unit1.rfm", tmp_path / "a.png"], library=tmp_path / "l.dll")
    pairs = [command[i + 1] for i, word in enumerate(command) if word == "--add-data"]
    assert pairs == [f"{tmp_path / 'ui' / 'unit1.rfm'}{os.pathsep}ui", f"{tmp_path / 'a.png'}{os.pathsep}."]


def test_inno_script_is_stable_and_upgrades_in_place():
    a = pack.inno_script("My App", "1.2.3", "Me", "My App.exe", onefile=False)
    assert a == pack.inno_script("My App", "1.2.3", "Me", "My App.exe", onefile=False)
    assert pack.inno_script("Other", "1.2.3", "Me", "Other.exe", onefile=False) != a
    assert "OutputDir=..\\dist\\installer" in a and "AppVersion=1.2.3" in a and "AppId={{" in a
    assert 'Source: "..\\dist\\My App\\*"' in a
    onefile = pack.inno_script("My App", "1.2.3", "Me", "My App.exe", onefile=True)
    assert 'Source: "..\\dist\\My App.exe"' in onefile


def project(tmp_path, monkeypatch, version="0.4.0"):
    (tmp_path / "pyproject.toml").write_text(f'[project]\nname = "demo-app"\nversion = "{version}"\n')
    (tmp_path / "main.py").write_text("print(1)\n")
    (tmp_path / "unit1.rfm").write_text("object Form1: Form\nend\n")
    (tmp_path / "ccl.dll").write_bytes(b"x")
    monkeypatch.chdir(tmp_path)
    monkeypatch.setenv("CCL_CAPI_LIBRARY", str(tmp_path / "ccl.dll"))


def test_main_without_pyinstaller_says_how_to_get_it(tmp_path, monkeypatch, capsys):
    project(tmp_path, monkeypatch)
    monkeypatch.setattr("importlib.util.find_spec", lambda name: None)
    assert pack.main([]) == 1
    assert "uv run --with pyinstaller" in capsys.readouterr().err


def test_main_reads_name_and_version_from_pyproject(tmp_path, monkeypatch):
    project(tmp_path, monkeypatch)
    seen = []

    def fake_run(command, check):
        seen.append(command)
        (tmp_path / "dist" / "demo-app").mkdir(parents=True)
        (tmp_path / "dist" / "demo-app" / "demo-app.exe").write_bytes(b"x" * 10)
        return type("R", (), {"returncode": 0})()

    monkeypatch.setattr("importlib.util.find_spec", lambda name: object())
    monkeypatch.setattr("subprocess.run", fake_run)
    assert pack.main(["--installer"]) == 0
    assert seen[0][seen[0].index("--name") + 1] == "demo-app"
    iss = (tmp_path / "installer" / "demo-app.iss").read_text()
    assert "AppVersion=0.4.0" in iss and "demo-app.exe" in iss


def test_main_without_an_entry_script_fails_clearly(tmp_path, monkeypatch, capsys):
    project(tmp_path, monkeypatch)
    monkeypatch.setattr("importlib.util.find_spec", lambda name: object())
    assert pack.main(["--entry", "nope.py"]) == 1
    assert "nope.py" in capsys.readouterr().err
