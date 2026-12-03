from stats import mean, median

ok = True
if mean([1, 2, 3]) != 2:
    print("FAIL mean")
    ok = False
if median([3, 1, 2]) != 2:
    print("FAIL median odd")
    ok = False
if median([1, 2, 3, 4]) != 2.5:
    print("FAIL median even")
    ok = False
if ok:
    print("PASS")
