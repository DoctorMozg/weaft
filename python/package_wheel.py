"""Build PyPI wheels around verified weaft release executables, or the fallback wheel."""

import argparse
import hashlib
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile
from pathlib import Path
from typing import NamedTuple

PYTHON_PROJECT = Path(__file__).resolve().parent
FALLBACK = "any"


class Target(NamedTuple):
    runner_platform: str | None
    extension: str
    exe_suffix: str


# Static musl binaries run on glibc and musl alike, so each one ships under
# a fixed manylinux tag and a musllinux tag and may be packed on any host.
LINUX_TAGS = {
    "x86_64-unknown-linux-musl": ("manylinux_2_17_x86_64", "musllinux_1_2_x86_64"),
    "aarch64-unknown-linux-musl": ("manylinux_2_17_aarch64", "musllinux_1_2_aarch64"),
}
MACOS_ARCHS = {"aarch64-apple-darwin": "arm64", "x86_64-apple-darwin": "x86_64"}
WINDOWS_TAGS = {
    "x86_64-pc-windows-msvc": "win_amd64",
    "aarch64-pc-windows-msvc": "win_arm64",
}
TARGETS = {
    **{target: Target(None, ".tar.gz", "") for target in LINUX_TAGS},
    **{target: Target("darwin", ".tar.gz", "") for target in MACOS_ARCHS},
    **{target: Target("win32", ".zip", ".exe") for target in WINDOWS_TAGS},
}
EXECUTABLES = ("weaft", "weaft-lint")


def verify_checksum(archive: Path) -> None:
    sidecar = Path(f"{archive}.sha256")
    checksum = re.match(
        r"([0-9a-fA-F]{64})(?:\s|$)", sidecar.read_text(encoding="ascii")
    )
    if checksum is None:
        raise ValueError(f"invalid SHA-256 sidecar for {archive.name}")
    with archive.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    if digest != checksum.group(1).lower():
        raise ValueError(f"SHA-256 mismatch for {archive.name}")


def extract_binaries(archive: Path, names: list[str], staging: Path) -> list[Path]:
    verify_checksum(archive)
    extracted = []
    for name in names:
        executable = staging / name
        with executable.open("wb") as destination:
            if archive.suffix == ".zip":
                with (
                    zipfile.ZipFile(archive) as bundle,
                    bundle.open(name) as source,
                ):
                    shutil.copyfileobj(source, destination)
            else:
                with tarfile.open(archive, "r:gz") as bundle:
                    member = bundle.getmember(name)
                    source = bundle.extractfile(member) if member.isfile() else None
                    if source is None:
                        raise ValueError(
                            f"missing regular executable {name} in {archive.name}"
                        )
                    with source:
                        shutil.copyfileobj(source, destination)
        executable.chmod(0o755)
        extracted.append(executable)
    return extracted


def build_wheel(
    executables: list[Path], platform_tag: str, destination: Path
) -> Path:
    env = {**os.environ, "WEAFT_WHEEL_PLATFORM": platform_tag}
    env.pop("WEAFT_WHEEL_BINARIES", None)
    if executables:
        env["WEAFT_WHEEL_BINARIES"] = os.pathsep.join(map(str, executables))
    subprocess.run(
        [
            sys.executable,
            "-m",
            "build",
            "--wheel",
            "--outdir",
            destination,
            PYTHON_PROJECT,
        ],
        check=True,
        env=env,
    )
    wheels = list(destination.glob(f"weaft-*-py3-none-{platform_tag}.whl"))
    if len(wheels) != 1:
        raise RuntimeError(f"expected one weaft wheel with tag {platform_tag}")
    return wheels[0]


def require_static_elf(executable: Path) -> None:
    headers = subprocess.run(
        ["readelf", "--program-headers", "--dynamic", "--wide", executable],
        stdout=subprocess.PIPE,
        text=True,
        check=True,
    ).stdout
    if re.search(r"^\s*INTERP\s", headers, re.MULTILINE) or "(NEEDED)" in headers:
        print(headers)
        raise ValueError(f"{executable.name} is not statically linked")


def macos_platform_tag(executables: list[Path], arch: str) -> str:
    # The wheel's floor is the highest deployment target among its executables.
    minimum_major = 0
    for executable in executables:
        output = subprocess.run(
            ["otool", "-arch", arch, "-l", executable],
            stdout=subprocess.PIPE,
            text=True,
            check=True,
        ).stdout
        match = re.search(r"(?m)^\s*minos\s+(\d+)\.(\d+)(?:\.(\d+))?\s*$", output)
        if match is None:
            raise ValueError(
                f"{executable.name} ({arch}) does not declare a macOS deployment target"
            )
        major, minor, patch = match.groups()
        # For macOS 11 and later pip enumerates only major-release tags. Round
        # up a deployment target that requires a minor or patch release.
        minimum_major = max(
            minimum_major, int(major) + (int(minor) > 0 or int(patch or 0) > 0)
        )
    return f"macosx_{minimum_major}_0_{arch}"


def require_tag_matches_cargo(tag: str) -> None:
    with (PYTHON_PROJECT.parent / "Cargo.toml").open("rb") as manifest:
        cargo_version = tomllib.load(manifest)["workspace"]["package"]["version"]
    if tag != f"v{cargo_version}":
        raise ValueError(f"tag {tag} does not match the Cargo workspace version")


def package_wheels(
    tag: str, target: str, assets: Path | None, destination: Path
) -> list[Path]:
    require_tag_matches_cargo(tag)
    destination.mkdir(parents=True, exist_ok=True)
    if target == FALLBACK:
        return [build_wheel([], FALLBACK, destination)]

    runner_platform, extension, exe_suffix = TARGETS[target]
    if runner_platform is not None and sys.platform != runner_platform:
        raise ValueError(f"pack {target} on a {runner_platform} runner")
    if assets is None:
        raise ValueError(f"--assets is required for {target}")
    archive = assets / f"weaft-{tag}-{target}{extension}"
    names = [name + exe_suffix for name in EXECUTABLES]
    with tempfile.TemporaryDirectory(prefix="weaft-wheel-") as staging:
        executables = extract_binaries(archive, names, Path(staging))
        if target in LINUX_TAGS:
            for executable in executables:
                require_static_elf(executable)
            platform_tags = list(LINUX_TAGS[target])
        elif target in MACOS_ARCHS:
            platform_tags = [macos_platform_tag(executables, MACOS_ARCHS[target])]
        else:
            platform_tags = [WINDOWS_TAGS[target]]
        return [build_wheel(executables, p, destination) for p in platform_tags]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tag")
    parser.add_argument("target", choices=[*TARGETS, FALLBACK])
    parser.add_argument("destination", type=Path)
    parser.add_argument(
        "--assets", type=Path, help="directory with the release archive and sidecar"
    )
    args = parser.parse_args()
    for wheel in package_wheels(args.tag, args.target, args.assets, args.destination):
        print(wheel)


if __name__ == "__main__":
    main()
