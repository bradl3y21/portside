from calc import add

ok = add(2, 3) == 5
print("PASS" if ok else "FAIL")
raise SystemExit(0 if ok else 1)
