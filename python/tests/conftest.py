import sys
from pathlib import Path

# The package is not installed for tests; import it and package_wheel from the checkout.
PROJECT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(PROJECT / "src"), str(PROJECT)]
