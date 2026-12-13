import os
import stat
from pathlib import Path

import pytest

from weaft import _binary

SUFFIX = ".exe" if os.name == "nt" else ""


def write_executable(directory: Path, name: str, content: bytes) -> Path:
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / f"{name}{SUFFIX}"
    path.write_bytes(content)
    path.chmod(path.stat().st_mode | stat.S_IXUSR)
    return path.resolve()


@pytest.fixture
def scripts_dir(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    """Isolate lookup from the developer's environment: no bundled copy, empty PATH."""
    monkeypatch.setattr(_binary, "_BIN_DIR", tmp_path / "missing")
    scripts = (tmp_path / "venv-scripts").resolve()
    monkeypatch.setattr(_binary, "_own_scripts_dirs", lambda: {scripts})
    monkeypatch.setenv("PATH", "")
    return scripts


def set_path(monkeypatch: pytest.MonkeyPatch, *entries: Path) -> None:
    monkeypatch.setenv("PATH", os.pathsep.join(str(entry) for entry in entries))


@pytest.mark.parametrize("name", ["weaft", "weaft-lint"])
class TestBinaryPath:
    def test_bundled_binary_wins_over_path(
        self, scripts_dir: Path, tmp_path: Path, monkeypatch: pytest.MonkeyPatch, name: str
    ) -> None:
        bundled = write_executable(tmp_path / "_bin", name, b"\x7fELF bundled")
        monkeypatch.setattr(_binary, "_BIN_DIR", bundled.parent)
        set_path(monkeypatch, write_executable(tmp_path / "bin", name, b"\x7fELF").parent)
        assert _binary.binary_path(name) == bundled

    def test_falls_back_to_native_binary_on_path(
        self, scripts_dir: Path, tmp_path: Path, monkeypatch: pytest.MonkeyPatch, name: str
    ) -> None:
        native = write_executable(tmp_path / "cargo-bin", name, b"\x7fELF native")
        set_path(monkeypatch, tmp_path / "empty", native.parent)
        assert _binary.binary_path(name) == native

    def test_skips_shim_in_own_scripts_directory(
        self, scripts_dir: Path, tmp_path: Path, monkeypatch: pytest.MonkeyPatch, name: str
    ) -> None:
        write_executable(scripts_dir, name, b"#!/usr/bin/python\nimport sys\n")
        native = write_executable(tmp_path / "cargo-bin", name, b"\x7fELF native")
        set_path(monkeypatch, scripts_dir, native.parent)
        assert _binary.binary_path(name) == native

    @pytest.mark.parametrize(
        "shim",
        [
            b"#!/other/venv/bin/python\nfrom weaft._cli import weaft\n",
            b"MZ launcher"
            + b"\0" * 20000
            + b"PK__main__.py from weaft._cli import weaft",
        ],
        ids=["posix-script", "windows-launcher"],
    )
    def test_skips_shim_from_another_environment(
        self,
        scripts_dir: Path,
        tmp_path: Path,
        monkeypatch: pytest.MonkeyPatch,
        name: str,
        shim: bytes,
    ) -> None:
        write_executable(tmp_path / "other-venv", name, shim)
        native = write_executable(tmp_path / "cargo-bin", name, b"\x7fELF native")
        set_path(monkeypatch, tmp_path / "other-venv", native.parent)
        assert _binary.binary_path(name) == native


class TestMissingBinary:
    @pytest.mark.parametrize(
        ("name", "hint"),
        [("weaft", "cargo install weaft-cli"), ("weaft-lint", "cargo install weaft-lint")],
    )
    def test_reports_install_routes_when_nothing_is_found(
        self, scripts_dir: Path, monkeypatch: pytest.MonkeyPatch, name: str, hint: str
    ) -> None:
        write_executable(scripts_dir, name, b"#!/usr/bin/python\nfrom weaft._cli import weaft\n")
        set_path(monkeypatch, scripts_dir)
        with pytest.raises(FileNotFoundError) as excinfo:
            _binary.binary_path(name)
        assert "pip install" in str(excinfo.value)
        assert hint in str(excinfo.value)

    def test_rejects_unknown_executable_name(self) -> None:
        with pytest.raises(ValueError, match="other"):
            _binary.binary_path("other")
