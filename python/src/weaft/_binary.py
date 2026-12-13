"""Locate a native weaft executable: the wheel's own copy, or PATH."""

import os
import shutil
import sysconfig
from pathlib import Path

_BIN_DIR = Path(__file__).resolve().with_name("_bin")
# Console-script shims carry this import in a text header on POSIX and in a
# zip appended to the launcher on Windows, so the head and tail suffice.
_SHIM_MARKER = b"weaft._cli"
_SHIM_PROBE_BYTES = 8192
_CARGO_HINTS = {
    "weaft": "cargo install weaft-cli",
    "weaft-lint": "cargo install weaft-lint",
}


def _file_name(name: str) -> str:
    return f"{name}.exe" if os.name == "nt" else name


def binary_path(name: str) -> Path:
    """Resolve the executable `name` ("weaft" or "weaft-lint")."""
    if name not in _CARGO_HINTS:
        raise ValueError(f"unknown weaft executable {name!r}")
    file_name = _file_name(name)
    bundled = _BIN_DIR / file_name
    if bundled.is_file():
        return bundled
    found = _path_binary(file_name)
    if found is None:
        raise FileNotFoundError(
            f"{name} executable not found. Install a platform wheel with "
            f"`pip install weaft`, or run `{_CARGO_HINTS[name]}`."
        )
    return found


def _path_binary(file_name: str) -> Path | None:
    own_scripts = _own_scripts_dirs()
    for entry in os.environ.get("PATH", "").split(os.pathsep):
        if not entry:
            continue
        hit = shutil.which(file_name, path=entry)
        if hit is None:
            continue
        candidate = Path(hit).resolve()
        # Running our own shim would exec this module again forever.
        if candidate.parent in own_scripts or _is_shim(candidate):
            continue
        return candidate
    return None


def _own_scripts_dirs() -> set[Path]:
    schemes = {sysconfig.get_default_scheme(), sysconfig.get_preferred_scheme("user")}
    return {Path(sysconfig.get_path("scripts", scheme)).resolve() for scheme in schemes}


def _is_shim(candidate: Path) -> bool:
    try:
        with candidate.open("rb") as stream:
            head = stream.read(_SHIM_PROBE_BYTES)
            size = stream.seek(0, os.SEEK_END)
            stream.seek(max(size - _SHIM_PROBE_BYTES, 0))
            tail = stream.read()
    except OSError:
        return False
    return _SHIM_MARKER in head or _SHIM_MARKER in tail
