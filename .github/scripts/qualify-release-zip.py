"""Run the release checklist ZIP matrix for the exact candidate on a native runner."""

import hashlib
import json
import os
import platform
from pathlib import Path
import shutil
import subprocess
import sys
import time
import zipfile

candidate, scratch = (Path(arg).resolve() for arg in sys.argv[1:3])
commit = sys.argv[3]
fixtures = {"quickstart": "reviewer_focus=security", "plugin-collection": "tone=formal"}
evidence = scratch / "evidence"
evidence.mkdir(parents=True)
runtime_manifest = candidate / "examples/zip-runtime/Cargo.toml"
windows = os.name == "nt"
suffix = ".exe" if windows else ""


def run(label: str, *args: Path | str, env: dict[str, str] | None = None) -> tuple[str, float]:
    command = list(map(str, args))
    print(f"Running {label}", flush=True)
    start = time.monotonic()
    result = subprocess.run(
        command, cwd=candidate, env=env, capture_output=True, text=True, errors="replace",
        timeout=20 * 60, check=False,
    )
    elapsed = round(time.monotonic() - start, 3)
    log = evidence / f"{label}.log"
    log.write_text(
        f"{json.dumps(command)}\nExit {result.returncode} in {elapsed}s\n"
        f"--- stdout ---\n{result.stdout}\n--- stderr ---\n{result.stderr}",
        encoding="utf-8",
    )
    if result.returncode:
        print((result.stdout + result.stderr)[-8000:], file=sys.stderr, flush=True)
        raise RuntimeError(f"{label} failed, see {log.name}")
    return result.stdout.strip(), elapsed


def fingerprint(path: Path) -> dict[str, str | int]:
    with path.open("rb") as source:
        return {"sha256": hashlib.file_digest(source, "sha256").hexdigest(), "bytes": path.stat().st_size}


def files(directory: Path) -> dict[str, dict[str, str | int]]:
    assert directory.is_dir(), directory
    return {
        file.relative_to(directory).as_posix(): fingerprint(file)
        for file in sorted(directory.rglob("*"))
        if file.is_file()
    }


def archive_evidence(path: Path) -> dict[str, str | int]:
    with zipfile.ZipFile(path) as archive:
        assert archive.testzip() is None, path
        members = archive.infolist()
        assert members and all(member.compress_type == zipfile.ZIP_STORED for member in members), path
        result = fingerprint(path)
        result["members"] = len(members)
        return result


def qualify_fixture(fixture: str, param: str, compiler: Path, runtime: Path) -> dict:
    pair = scratch / fixture
    app = pair / "app"
    app.mkdir(parents=True, mode=0o700)
    source = pair / "source"
    shutil.copytree(scratch / "fixtures/examples" / fixture, source)
    direct = pair / "direct"
    repeated = pair / "repeat"
    host_zip, source_zip = pair / "claude-code.zip", pair / "source.zip"
    build = (compiler, "build", "--manifest-path", source, "--target", "claude-code", "--param", param)
    bundle = (compiler, "bundle-source", source)
    metrics = {}
    _, metrics["directory_build_s"] = run(f"{fixture}-direct", *build, "--out", direct)
    _, metrics["host_zip_s"] = run(f"{fixture}-host-zip", *build, "--zip", "--out", pair)
    _, metrics["source_zip_s"] = run(f"{fixture}-source-zip", *bundle, "--out", source_zip)
    archives = {"host": archive_evidence(host_zip), "source": archive_evidence(source_zip)}
    run(f"{fixture}-repeat-host", *build, "--zip", "--out", repeated)
    run(f"{fixture}-repeat-source", *bundle, "--out", repeated / "source.zip")
    assert archives["host"] == archive_evidence(repeated / "claude-code.zip"), fixture
    assert archives["source"] == archive_evidence(repeated / "source.zip"), fixture

    expected = files(direct / "claude-code")
    assert expected, fixture
    if fixture == "plugin-collection":
        assert ".claude-plugin/marketplace.json" in expected
    modes = {}
    for mode, args in (
        ("file-host", (runtime, "host", host_zip, app)),
        ("file-source", (runtime, "source", source_zip, compiler, "claude-code", app, "--param", param)),
    ):
        output, metrics[f"{mode}_s"] = run(f"{fixture}-{mode}", *args)
        assert files(Path(output)) == expected, (fixture, mode, output)
        modes[mode] = "passed"

    embedded_target = pair / "embedded"
    compiler_copy = pair / compiler.name
    shutil.copy2(compiler, compiler_copy)
    embed_env = {
        **os.environ,
        "WEAFT_HOST_ZIP": str(host_zip),
        "WEAFT_SOURCE_ZIP": str(source_zip),
        "WEAFT_COMPILER": str(compiler_copy),
    }
    _, metrics["embedded_build_s"] = run(
        f"{fixture}-build-embedded", "cargo", "build", "--locked", "--release",
        "--manifest-path", runtime_manifest, "--features", "embedded",
        "--target-dir", embedded_target, env=embed_env,
    )
    embedded = embedded_target / "release" / f"weaft-zip-runtime{suffix}"
    shutil.rmtree(source)
    for resource in (host_zip, source_zip, compiler_copy):
        resource.unlink()
    for mode, args in (
        ("embedded-host", (embedded, "embedded-host", app)),
        ("embedded-source", (embedded, "embedded-source", "claude-code", app, "--param", param)),
    ):
        output, metrics[f"{mode}_s"] = run(f"{fixture}-{mode}", *args)
        assert files(Path(output)) == expected, (fixture, mode, output)
        modes[mode] = "passed"

    return {
        "archives": archives,
        "output_files": len(expected),
        "output_bytes": sum(file["bytes"] for file in expected.values()),
        "embedded_runtime_bytes": embedded.stat().st_size,
        "duration": metrics,
        "runtime_modes": modes,
    }


def main() -> None:
    report = {
        "commit": commit, "platform": platform.platform(), "fixtures": {},
        "pairs": {}, "windows_paths": "pending" if windows else "not applicable",
        "status": "pending",
    }
    try:
        assert sys.version_info >= (3, 11), "Python 3.11 or newer is required"
        assert run("checkout", "git", "rev-parse", "HEAD")[0] == commit
        run("toolchain", "rustc", "-Vv")
        compiler_target = scratch / "compiler"
        runtime_target = scratch / "runtime-file"
        run("build-compiler", "cargo", "build", "--locked", "--release",
            "-p", "weaft-cli", "--target-dir", compiler_target)
        compiler = compiler_target / "release" / f"weaft{suffix}"
        report["compiler_version"] = run("compiler-version", compiler, "--version")[0]
        run("runtime-tests", "cargo", "test", "--locked", "--release",
            "--manifest-path", runtime_manifest, "--target-dir", runtime_target)
        run("build-file-runtime", "cargo", "build", "--locked", "--release",
            "--manifest-path", runtime_manifest, "--target-dir", runtime_target)
        runtime = runtime_target / "release" / f"weaft-zip-runtime{suffix}"
        report["file_runtime_bytes"] = runtime.stat().st_size
        fixture_zip = scratch / "fixtures.zip"
        run("archive-fixtures", "git", "archive", "--format=zip", "--output", fixture_zip,
            commit, *(f"examples/{fixture}" for fixture in fixtures))
        with zipfile.ZipFile(fixture_zip) as archive:
            assert archive.testzip() is None
            archive.extractall(scratch / "fixtures")
        report["fixtures"] = files(scratch / "fixtures")
        for fixture, param in fixtures.items():
            report["pairs"][fixture] = qualify_fixture(fixture, param, compiler, runtime)
        if windows:
            for test in ("zip", "source_bundle"):
                run(f"compiler-tests-{test}", "cargo", "test", "--locked", "--release",
                    "-p", "weaft-cli", "--test", "integration", "--target-dir", compiler_target, test)
            report["windows_paths"] = "failed or blocked"
            run("windows-paths", "pwsh", "-NoLogo", "-NoProfile", "-File",
                Path(__file__).with_name("qualify-release-zip-windows.ps1"),
                "-Compiler", compiler, "-Scratch", scratch / "windows-paths",
                "-Fixture", scratch / "fixtures/examples/quickstart")
            report["windows_paths"] = "passed"
        report["status"] = "passed"
    except Exception as error:
        report["status"] = "failed or blocked"
        report["error"] = str(error)
        raise
    finally:
        (evidence / "summary.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
