"""Computes the z-scores of zscores.csv a second time, in another language and in another way.

    python3 crates/dragonfly-sense/tests/zscores.py > crates/dragonfly-sense/tests/zscores.csv

The numbers of articles are made up. Everything is computed in fractions of whole numbers, without any rounding, and only the
root at the end is taken to 50 digits. Rust computes in floating point numbers and has to come to the same result.
"""

import random
from decimal import Decimal, getcontext
from fractions import Fraction

getcontext().prec = 50


def z(before, x):
    n = len(before)
    total, squares = sum(before), sum(v * v for v in before)
    # (n - 1) * n times the variance of a sample, without the mean.
    spread = n * squares - total * total
    if spread == 0:
        return "none"
    distance = n * x - total
    square = distance * distance * Fraction(n - 1, n) / spread
    root = (Decimal(square.numerator) / Decimal(square.denominator)).sqrt()
    return repr(float(root if distance >= 0 else -root))


def cases():
    dice = random.Random(2026)
    # Ordinary pairs, large and small, on days with more and with fewer articles.
    for size in (1, 5, 40, 300, 5000):
        for n in (20, 25, 30):
            before = []
            for _ in range(n):
                of = dice.randint(30_000, 110_000)
                before.append((min(of, int(dice.expovariate(1 / size))), of))
            of = dice.randint(30_000, 110_000)
            yield before, (dice.randint(0, 6 * size), of)
    alike = [(30, 90_000)] * 30
    yield alike, (30, 90_000)
    yield alike, (300, 90_000)
    yield [(0, 50_000 + i) for i in range(30)], (12, 50_000)
    # The same share each day although the numbers differ. The mean of 30 equal floating point numbers is not always that
    # number, and what is left would be taken for a deviation.
    yield [(3 * (i + 1), 1000 * (i + 1)) for i in range(30)], (9, 1000)
    yield [(1, 10)] * 30, (2, 10)
    yield [(i + 1, 3 * (i + 1)) for i in range(30)], (1, 3)
    # One article in all the days before.
    yield [(1 if i == 7 else 0, 80_000) for i in range(30)], (1, 80_000)
    # Twice as many articles as usual on a day on which GDELT reads twice as many: the number jumps, the share does not.
    usual = [(100 + i % 5, 50_000 + 300 * (i % 7)) for i in range(30)]
    yield usual, (204, 102_000)
    yield usual, (204, 51_000)
    yield usual, (0, 51_000)
    # A single spike among the days before hides the next one.
    yield usual[:29] + [(2000, 51_000)], (400, 51_000)


print("before,articles,of,z_count,z_share")
for before, (articles, of) in cases():
    days = " ".join(f"{a}/{b}" for a, b in before)
    by_count = z([Fraction(a) for a, _ in before], Fraction(articles))
    by_share = z([Fraction(a, b) for a, b in before], Fraction(articles, of))
    print(f"{days},{articles},{of},{by_count},{by_share}")
