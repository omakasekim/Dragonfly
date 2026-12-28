#!/usr/bin/env python3
"""A second implementation of the model, written from the formulas in docs/method.md.

The tables: with exact fractions. It makes up small ones by chance, cuts deliveries out of them and works out what has to come
out: slowly, by elimination, without inverting anything and without the shortcut that the program takes for the smaller table.
The markets: duties that come and go on several sellers of the same goods, with 60 digits.

The results stand in second.json beside it, and a test of the program compares. `python3 second.py` writes that file anew;
`python3 second.py --check` says whether it is what the script would write.
"""

import json
import random
import sys
from decimal import Decimal as D
from decimal import getcontext
from fractions import Fraction as F
from pathlib import Path

HERE = Path(__file__).resolve().parent
USES = ["consumption", "investment", "stocks"]
getcontext().prec = 60


class Dice:
    """The same throws with every version of Python: that is only promised for `random()` itself."""

    def __init__(self, seed):
        self.random = random.Random(seed).random

    def randrange(self, first, end):
        return first + int(self.random() * (end - first))

    def choice(self, some):
        return some[self.randrange(0, len(some))]

    def sample(self, some, n):
        some = list(some)
        return [some.pop(self.randrange(0, len(some))) for _ in range(n)]


def solve(m, right):
    """x with m x = right. `m` as rows."""
    n = len(m)
    rows = [list(r) + [b] for r, b in zip(m, right)]
    for i in range(n):
        p = next(r for r in range(i, n) if rows[r][i] != 0)
        rows[i], rows[p] = rows[p], rows[i]
        rows[i] = [v / rows[i][i] for v in rows[i]]
        for r in range(n):
            if r != i and rows[r][i] != 0:
                by = rows[r][i]
                rows[r] = [a - by * b for a, b in zip(rows[r], rows[i])]
    return [r[n] for r in rows]


def turned(m):
    return [list(c) for c in zip(*m)]


def less(m):
    """1 - m"""
    return [[F(i == j) - v for j, v in enumerate(row)] for i, row in enumerate(m)]


def times(m, v):
    return [sum((a * b for a, b in zip(row, v)), F(0)) for row in m]


def made_up(dice, economies, sectors, extremes):
    """A table of whole numbers that adds up. `extremes`: an industry without output, stocks that shrink, inputs that cost more
    than the output brings in."""
    n = economies * sectors
    while True:
        z = [[dice.choice([0, 0, 1, 1, 2, 5, 9, 20]) for _ in range(n)] for _ in range(n)]
        finals = [[dice.choice([0, 3, 8, 25, 60, 90]) for _ in range(economies * len(USES))] for _ in range(n)]
        if extremes:
            idle = dice.randrange(0, n)
            z[idle] = [0] * n
            finals[idle] = [0] * len(finals[idle])
            for row in z:
                row[idle] = 0
            for _ in range(n):
                i = dice.randrange(0, n)
                if i != idle:
                    finals[i][dice.randrange(0, economies) * len(USES) + 2] = -dice.randrange(1, 9)
        x = [sum(a) + sum(b) for a, b in zip(z, finals)]
        if extremes:
            # One industry pays more than it earns: it gets the largest inputs of all.
            poor = dice.choice([i for i in range(n) if x[i] > 0])
            need = x[poor] - sum(row[poor] for row in z)
            rich = max(range(n), key=lambda i: sum(finals[i]))
            if rich != poor and need > 0:
                z[rich][poor] += need + 3
                use = max(range(len(finals[rich])), key=lambda k: finals[rich][k])
                finals[rich][use] -= need + 3
            x = [sum(a) + sum(b) for a, b in zip(z, finals)]
        if any(v < 0 for v in x) or any(v == 0 and any(row[i] for row in z) for i, v in enumerate(x)):
            continue
        # Whether it is a possible economy at all: every need can be met.
        a = [[F(z[i][j], x[j]) if x[j] else F(0) for j in range(n)] for i in range(n)]
        try:
            inverse = turned([solve(less(a), [F(i == j) for i in range(n)]) for j in range(n)])
        except StopIteration:
            continue
        if min(min(row) for row in inverse) >= 0 and (not extremes or any(sum(c) > 1 for c in turned(a))):
            return z, finals, x


def cuts(dice, economies, sectors, how_many, grow):
    ways = [(e * sectors + s, to) for e in range(economies) for s in range(sectors) for to in range(economies) if to != e]
    share = lambda: F(dice.randrange(-8 if grow else 0, 11), 10)
    return [
        {"row": row, "to": to, "inputs": share(), "consumption": share(), "investment": share(), "stocks": share()}
        for row, to in dice.sample(ways, min(how_many, len(ways)))
    ]


def case(dice, economies, sectors, how_many, extremes=False, grow=False):
    n = economies * sectors
    z, finals, x = made_up(dice, economies, sectors, extremes)
    taken = cuts(dice, economies, sectors, how_many, grow)
    lost_z = [[F(0)] * n for _ in range(n)]
    lost_f = [F(0)] * n
    for c in taken:
        r, to = c["row"], c["to"]
        for j in range(to * sectors, (to + 1) * sectors):
            lost_z[r][j] = c["inputs"] * max(z[r][j], 0)
        for k, use in enumerate(USES):
            lost_f[r] += c[use] * max(finals[r][to * len(USES) + k], 0)

    # Leontief: x = A x + f, with A by the buyers.
    a = [[F(z[i][j], x[j]) if x[j] else F(0) for j in range(n)] for i in range(n)]
    f = [F(sum(row)) for row in finals]
    down = [-(sum(lz) + lf) for lz, lf in zip(lost_z, lost_f)]
    whole = solve(less(a), down)
    second = times(a, down)
    left = [[(z[i][j] - lost_z[i][j]) / x[j] if x[j] else F(0) for j in range(n)] for i in range(n)]
    after = solve(less(left), [b - lf for b, lf in zip(f, lost_f)])
    demand = {
        "first": down,
        "second": second,
        "later": [w - p - q for w, p, q in zip(whole, down, second)],
        "once": [b - o for b, o in zip(after, x)],
    }

    # Ghosh: x = B' x + v, with B by the sellers.
    b = [[F(z[i][j], x[i]) if x[i] else F(0) for j in range(n)] for i in range(n)]
    v = [F(x[j] - sum(row[j] for row in z)) for j in range(n)]
    down = [-sum(row[j] for row in lost_z) for j in range(n)]
    whole = solve(less(turned(b)), down)
    second = times(turned(b), down)
    left = [[(z[i][j] - lost_z[i][j]) / x[i] if x[i] else F(0) for j in range(n)] for i in range(n)]
    after = solve(less(turned(left)), v)
    supply = {
        "first": down,
        "second": second,
        "later": [w - p - q for w, p, q in zip(whole, down, second)],
        "once": [b - o for b, o in zip(after, x)],
    }

    # Prices: p = A' p + v, and whoever buys the cut goods pays a tenth more for them.
    dearer = [F(0)] * n
    for c in taken:
        for j in range(c["to"] * sectors, (c["to"] + 1) * sectors):
            dearer[j] += F(1, 10) * a[c["row"]][j]
    prices = solve(less(turned(a)), dearer)

    numbers = lambda row: [float(q) for q in row]
    return {
        "economies": economies,
        "sectors": sectors,
        "inputs": z,
        "finals": finals,
        "taken": [{k: v if isinstance(v, int) else float(v) for k, v in c.items()} for c in taken],
        "demand": {k: numbers(v) for k, v in demand.items()},
        "supply": {k: numbers(v) for k, v in supply.items()},
        "prices": numbers(prices),
    }


def market(dice, sellers, hundredths):
    """Buyers who spend the same amount on some goods, and sellers whose duties change. `hundredths` is the exponent."""
    exponent = D(hundredths) / 100
    exponents = {"trade": exponent, "price": exponent + 1}
    rest, names = 100, []
    for n in range(sellers):
        share = dice.randrange(0, 2 * rest // (sellers - n) + 1) if n + 1 < sellers else dice.randrange(0, rest + 1)
        share = min(share, rest)
        rest -= share
        duties = [dice.choice([25, 10, 7.5, 50, 145, 2, -25, -10, -60, -2]) for _ in range(dice.randrange(1, 4))]
        come, go = (sum((D(str(abs(d))) for d in duties if (d > 0) == up), D(0)) / 100 for up in (True, False))
        names.append({"share": D(share) / 100, "duties": duties, "times": (1 + come) / (1 + go)})

    to_the = lambda number, power: (number.ln() * power).exp()
    whole = 1 - sum(s["share"] for s in names) + sum(s["share"] * to_the(s["times"], exponents["price"]) for s in names)
    # How many times as dear all goods together are, and what each seller would add to that alone.
    if exponents["price"] == 0:
        together = sum(s["share"] * s["times"].ln() for s in names).exp()
        alone = [s["times"].ln() for s in names]
    else:
        together = to_the(whole, 1 / exponents["price"])
        alone = [(to_the(s["times"], exponents["price"]) - 1) / exponents["price"] for s in names]
    added = sum(s["share"] * a for s, a in zip(names, alone))
    # If nothing is added, because nobody on whom there is a duty sells anything yet, each stands alone.
    part = (together - 1) / added if added != 0 else D(1)
    return {
        "exponent": float(exponent),
        "sellers": [
            {
                "share": float(s["share"]),
                "duties": s["duties"],
                "left": float(to_the(s["times"], exponents["trade"]) / whole),
                "dearer": float(part * a),
            }
            for s, a in zip(names, alone)
        ],
    }


def text():
    dice = Dice(20261228)
    tables = [
        case(dice, 2, 1, 1),
        case(dice, 2, 2, 1),
        case(dice, 2, 2, 4),
        case(dice, 3, 2, 3),
        case(dice, 3, 3, 5),
        case(dice, 4, 2, 12),
        case(dice, 3, 3, 4, extremes=True),
        case(dice, 4, 3, 9, extremes=True),
        case(dice, 5, 2, 40, extremes=True),
        case(dice, 3, 2, 3, grow=True),
        case(dice, 4, 3, 8, extremes=True, grow=True),
    ]
    markets = [market(dice, 1 + n % 5, h) for n, h in enumerate([-5, -40, -99, -100, -101, -167, -200, -333, -500, -1267, -2950])]
    lines = lambda some: ",\n".join(json.dumps(c) for c in some)
    return f'{{"tables": [\n{lines(tables)}\n],\n"markets": [\n{lines(markets)}\n]}}\n'


def main():
    path = HERE / "second.json"
    if "--check" in sys.argv[1:]:
        if not path.is_file() or path.read_text(encoding="utf-8") != text():
            sys.exit("second.json is not what second.py writes")
    else:
        path.write_text(text(), encoding="utf-8")


if __name__ == "__main__":
    main()
