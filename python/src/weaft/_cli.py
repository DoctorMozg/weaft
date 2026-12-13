"""Entry points for the weaft CLIs installed by pip."""

import os
import subprocess
import sys

from ._binary import binary_path


def _run(name: str) -> int:
    """Forward command-line arguments and preserve the native exit status."""
    try:
        executable = str(binary_path(name))
        arguments = [executable, *sys.argv[1:]]
        if os.name != "nt":
            # The native executable should receive terminal signals directly.
            os.execv(executable, arguments)
        return subprocess.run(arguments, check=False).returncode
    except OSError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1


def weaft() -> int:
    return _run("weaft")


def weaft_lint() -> int:
    return _run("weaft-lint")
