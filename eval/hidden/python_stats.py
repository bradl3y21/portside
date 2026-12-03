import sys
from pathlib import Path

run = Path(sys.argv[1])
sys.path.insert(0, str(run))
from stats import mean, median  # noqa: E402

assert mean([1, 2, 3]) == 2
assert mean([2, 4]) == 3
assert median([3, 1, 2]) == 2
assert median([1, 2, 3, 4]) == 2.5
print("HIDDEN_PASS")
