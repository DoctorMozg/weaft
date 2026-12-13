"""Use the Cargo version and include the executables in platform wheels."""

import os
import shutil
import tomllib
from pathlib import Path

from hatchling.builders.hooks.plugin.interface import BuildHookInterface
from packaging.version import Version

_PROJECT = Path(__file__).resolve().parent
_ROOT = _PROJECT.parent
_VERSION_FILE = _PROJECT / "src" / "weaft" / "_version.py"


def _cargo_version() -> str:
    manifest_path = _ROOT / "Cargo.toml"
    if not manifest_path.is_file():
        raise FileNotFoundError(f"{manifest_path} not found: build from a weaft checkout")
    with manifest_path.open("rb") as manifest:
        package = tomllib.load(manifest).get("workspace", {}).get("package", {})
    version = package.get("version")
    if not isinstance(version, str):
        raise ValueError(f"{manifest_path} has no [workspace.package] version")
    return str(Version(version))


def project_version() -> str:
    version = _cargo_version()
    # Hatchling resolves the version, then globs license-files, before any build hook,
    # so LICENSE is copied here; _version.py is written here to keep one version site.
    _VERSION_FILE.write_text(f'VERSION = "{version}"\n', encoding="utf-8")
    shutil.copyfile(_ROOT / "LICENSE", _PROJECT / "LICENSE")
    return version


class CustomBuildHook(BuildHookInterface):
    def initialize(self, version: str, build_data: dict[str, object]) -> None:
        if version == "editable":
            return
        platform_tag = os.environ.get("WEAFT_WHEEL_PLATFORM", "any")
        if platform_tag == "any":
            # The fallback wheel finds native executables at run time instead.
            self.app.display_debug("building the py3-none-any fallback wheel")
            return
        listed = os.environ.get("WEAFT_WHEEL_BINARIES")
        if not listed:
            raise RuntimeError(f"WEAFT_WHEEL_BINARIES is required for {platform_tag}")
        executables = [Path(entry) for entry in listed.split(os.pathsep) if entry]
        build_data["tag"] = f"py3-none-{platform_tag}"
        build_data["pure_python"] = False
        build_data["force_include"] = {
            str(executable): f"weaft/_bin/{executable.name}"
            for executable in executables
        }
