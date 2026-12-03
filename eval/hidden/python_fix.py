import sys
from pathlib import Path

run = Path(sys.argv[1])
sys.path.insert(0, str(run))
from calc import add  # noqa: E402

assert add(2, 3) == 5
assert add(-1, 1) == 0
assert add(0, 0) == 0
print("HIDDEN_PASS")
