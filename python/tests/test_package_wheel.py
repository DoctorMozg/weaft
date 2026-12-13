import hashlib
import io
import re
import tarfile
import zipfile
from pathlib import Path

import pytest

import package_wheel

TAG = "v0.0.0-test"


@pytest.fixture
def archive_dir(tmp_path: Path) -> Path:
    directory = tmp_path / "assets"
    directory.mkdir()
    return directory


def write_sidecar(archive: Path, digest: str | None = None) -> None:
    digest = digest or hashlib.sha256(archive.read_bytes()).hexdigest()
    Path(f"{archive}.sha256").write_text(f"{digest}  {archive.name}\n", encoding="ascii")


def make_tar(archive_dir: Path, names: tuple[str, ...]) -> Path:
    archive = archive_dir / "weaft.tar.gz"
    with tarfile.open(archive, "w:gz") as bundle:
        for name in names:
            data = f"payload of {name}".encode()
            info = tarfile.TarInfo(name)
            info.size = len(data)
            bundle.addfile(info, io.BytesIO(data))
    return archive


class TestExtractBinaries:
    def test_extracts_both_executables_from_tar(
        self, archive_dir: Path, tmp_path: Path
    ) -> None:
        archive = make_tar(archive_dir, package_wheel.EXECUTABLES)
        write_sidecar(archive)
        staging = tmp_path / "staging"
        staging.mkdir()

        paths = package_wheel.extract_binaries(
            archive, list(package_wheel.EXECUTABLES), staging
        )

        assert [p.name for p in paths] == ["weaft", "weaft-lint"]
        assert paths[1].read_bytes() == b"payload of weaft-lint"

    def test_extracts_exe_files_from_zip(self, archive_dir: Path, tmp_path: Path) -> None:
        archive = archive_dir / "weaft.zip"
        with zipfile.ZipFile(archive, "w") as bundle:
            bundle.writestr("weaft.exe", b"a")
            bundle.writestr("weaft-lint.exe", b"b")
        write_sidecar(archive)
        staging = tmp_path / "staging"
        staging.mkdir()

        paths = package_wheel.extract_binaries(
            archive, ["weaft.exe", "weaft-lint.exe"], staging
        )

        assert [p.read_bytes() for p in paths] == [b"a", b"b"]

    def test_rejects_checksum_mismatch(self, archive_dir: Path, tmp_path: Path) -> None:
        archive = make_tar(archive_dir, package_wheel.EXECUTABLES)
        write_sidecar(archive, "0" * 64)
        with pytest.raises(ValueError, match="SHA-256 mismatch"):
            package_wheel.extract_binaries(archive, ["weaft"], tmp_path)

    def test_rejects_malformed_sidecar(self, archive_dir: Path, tmp_path: Path) -> None:
        archive = make_tar(archive_dir, package_wheel.EXECUTABLES)
        Path(f"{archive}.sha256").write_text("not a digest", encoding="ascii")
        with pytest.raises(ValueError, match="invalid SHA-256 sidecar"):
            package_wheel.extract_binaries(archive, ["weaft"], tmp_path)

    def test_rejects_archive_missing_an_executable(
        self, archive_dir: Path, tmp_path: Path
    ) -> None:
        archive = make_tar(archive_dir, ("weaft",))
        write_sidecar(archive)
        with pytest.raises(KeyError):
            package_wheel.extract_binaries(archive, ["weaft", "weaft-lint"], tmp_path)


class TestTagCheck:
    def test_rejects_tag_that_differs_from_cargo_version(self, tmp_path: Path) -> None:
        with pytest.raises(ValueError, match="does not match"):
            package_wheel.package_wheels(TAG, "any", None, tmp_path)

    def test_accepts_tag_matching_cargo_version(self) -> None:
        import tomllib

        manifest = package_wheel.PYTHON_PROJECT.parent / "Cargo.toml"
        version = tomllib.loads(manifest.read_text())["workspace"]["package"]["version"]
        package_wheel.require_tag_matches_cargo(f"v{version}")


class TestReleaseWheelCount:
    def test_publish_job_expects_every_wheel_the_matrix_builds(self) -> None:
        # publish-pypi only runs after approval, so a stale count would surface too late.
        release = Path(__file__).parents[2] / ".github/workflows/release.yml"
        expected = re.search(r"len\(wheels\) != (\d+)", release.read_text(encoding="utf-8"))
        assert expected is not None
        built = sum(len(tags) for tags in package_wheel.LINUX_TAGS.values())
        built += len(package_wheel.MACOS_ARCHS) + len(package_wheel.WINDOWS_TAGS) + 1
        assert int(expected.group(1)) == built
