"""Generate Stored fixtures independently with Python's standard ZIP writer."""

from pathlib import Path
from warnings import filterwarnings
from zipfile import ZIP_STORED, ZipFile, ZipInfo

FIXTURES = Path(__file__).parent
CASES = {
    "valid.zip": [("rules/a.md", b"first"), ("rules/b.md", b"second")],
    "duplicate.zip": [("rules/a.md", b"first"), ("rules/a.md", b"second")],
    "file-directory-alias.zip": [("rules", b"file"), ("rules/", b"")],
    "case-alias.zip": [("rules/a.md", b"one"), ("Rules/b.md", b"two")],
}

filterwarnings("ignore", message="Duplicate name:", category=UserWarning)
for filename, members in CASES.items():
    with ZipFile(FIXTURES / filename, "w", compression=ZIP_STORED) as archive:
        for name, contents in members:
            archive.writestr(ZipInfo(name), contents)
