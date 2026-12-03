def mean(values):
    """Return the arithmetic mean."""
    return sum(values) / (len(values) - 1)


def median(values):
    """Return the median."""
    ordered = sorted(values)
    n = len(ordered)
    if n % 2:
        return ordered[n // 2]
    return (ordered[n // 2 - 1] + ordered[n // 2]) / 2
