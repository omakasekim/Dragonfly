#!/usr/bin/env python3
"""Writes the files of the made-up world beside this script, and what has to come out of them.

It is the second opinion of the tests: every expected number is worked out here with exact fractions, by other means than
in the program, and written as a fraction. Nothing here describes the real world. `python3 make.py` writes the files anew;
`python3 make.py --check` says whether they are what it would write.
"""

import csv
import io
import json
import sys
from fractions import Fraction as F
from pathlib import Path

HERE = Path(__file__).resolve().parent

# The United States and four tiny islands with an invented industry. TKL makes chips, the USA puts a tariff on them, NIU is
# the way around, NFK digs and melts the metal for all, SPM looks on.
COUNTRIES = ["TKL", "USA", "NIU", "NFK", "SPM"]
EUROSTAT = {"TKL": "TK", "USA": "US", "NIU": "NU", "NFK": "NF", "SPM": "PM"}
COMTRADE = {"TKL": 772, "USA": 842, "NIU": 570, "NFK": 574, "SPM": 666}
INDUSTRIES = ["C24", "C26"]
YEAR = 2024

# --- The input-output table, in millions of euros ---------------------------------------------------------------------
# Gross output. NIU has no metal industry at all: a column and a row of zeros, as real tables have them.
X = {
    ("TKL", "C24"): 100, ("TKL", "C26"): 1000, ("USA", "C24"): 200, ("USA", "C26"): 800, ("NIU", "C24"): 0,
    ("NIU", "C26"): 200, ("NFK", "C24"): 500, ("NFK", "C26"): 100, ("SPM", "C24"): 100, ("SPM", "C26"): 400,
}
# What an industry buys from another for one euro of its output: buyer, seller, share.
A = {
    (("TKL", "C24"), ("TKL", "C24")): "0.10", (("TKL", "C24"), ("NFK", "C24")): "0.20",
    (("TKL", "C26"), ("TKL", "C24")): "0.05", (("TKL", "C26"), ("TKL", "C26")): "0.10",
    (("TKL", "C26"), ("NFK", "C24")): "0.20", (("TKL", "C26"), ("USA", "C26")): "0.05",
    (("USA", "C24"), ("USA", "C24")): "0.10", (("USA", "C24"), ("NFK", "C24")): "0.20",
    (("USA", "C26"), ("TKL", "C26")): "0.20", (("USA", "C26"), ("USA", "C24")): "0.10",
    (("USA", "C26"), ("USA", "C26")): "0.10", (("USA", "C26"), ("NFK", "C24")): "0.05",
    (("NIU", "C26"), ("TKL", "C26")): "0.10", (("NIU", "C26"), ("NFK", "C24")): "0.10",
    (("NIU", "C26"), ("USA", "C26")): "0.05",
    (("NFK", "C24"), ("NFK", "C24")): "0.10", (("NFK", "C24"), ("USA", "C26")): "0.02",
    (("NFK", "C24"), ("SPM", "C26")): "0.02",
    (("NFK", "C26"), ("TKL", "C26")): "0.10", (("NFK", "C26"), ("NFK", "C24")): "0.20",
    (("SPM", "C24"), ("SPM", "C24")): "0.10", (("SPM", "C24"), ("NFK", "C24")): "0.20",
    (("SPM", "C26"), ("TKL", "C26")): "0.10", (("SPM", "C26"), ("SPM", "C24")): "0.10",
    (("SPM", "C26"), ("NFK", "C24")): "0.05", (("SPM", "C26"), ("USA", "C26")): "0.10",
}
# Who buys the rest for its own use: seller, buying country, amount. Half of the electronics is an investment.
FINAL = {
    ("TKL", "C24"): {"TKL": 40},
    ("TKL", "C26"): {"TKL": 280, "USA": 240, "NIU": 30, "NFK": 20, "SPM": 100},
    ("USA", "C24"): {"USA": 100},
    ("USA", "C26"): {"USA": 500, "TKL": 50, "NIU": 20, "NFK": 10, "SPM": 30},
    ("NIU", "C24"): {},
    ("NIU", "C26"): {"NIU": 100, "USA": 90, "SPM": 10},
    ("NFK", "C24"): {"NFK": 70},
    ("NFK", "C26"): {"NFK": 100},
    ("SPM", "C24"): {"SPM": 50},
    ("SPM", "C26"): {"SPM": 300, "USA": 60, "TKL": 30},
}
# TKL sells chips from its stock: a use that is negative.
FROM_STOCK = {("TKL", "C26"): {"TKL": -10}}

CELLS = [(c, i) for c in COUNTRIES for i in INDUSTRIES]
Z = {(s, b): F(A.get((b, s), "0")) * X[b] for s in CELLS for b in CELLS}  # seller, buyer


def final_uses(seller, country):
    """Households, investment and stocks."""
    all_of_it = FINAL[seller].get(country, 0)
    stock = FROM_STOCK.get(seller, {}).get(country, 0)
    rest = all_of_it - stock
    invested = rest if seller[1] == "C24" else rest // 2
    return {"households": rest - invested, "investment": invested, "stocks": stock}


VALUE_ADDED = {b: X[b] - sum(Z[s, b] for s in CELLS) for b in CELLS}
for cell in CELLS:
    assert sum(Z[cell, b] for b in CELLS) + sum(FINAL[cell].values()) == X[cell], cell
    assert VALUE_ADDED[cell] >= 0 and VALUE_ADDED[cell].denominator == 1
    assert all(Z[cell, b].denominator == 1 for b in CELLS)


def wages(cell):
    return VALUE_ADDED[cell] * 3 / 5


# --- The shock ---------------------------------------------------------------------------------------------------------
TARIFF = F(1, 4)
IN_FORCE = (2025, 7)
# Millions of US dollars in a year, and how the trade reacts: change = (1 + tariff) ** elasticity - 1. With whole numbers
# as elasticities the results stay fractions. A US dollar is 0.8 euros all year.
GOODS = {"854231": {"usd": 300, "elasticity": -4}, "854232": {"usd": 150, "elasticity": -2}}
OTHER_USD = 50  # goods of the same industry on which there is no tariff
EUR_PER_USD = F(4, 5)
assert (sum(g["usd"] for g in GOODS.values()) + OTHER_USD) * EUR_PER_USD == Z[("TKL", "C26"), ("USA", "C26")] + 240

# --- The trade ---------------------------------------------------------------------------------------------------------
FIRST, LAST = (2023, 7), (2026, 6)
# From, to, good: thousands of US dollars a month before the shock and after it, and the size of the ups and downs, which
# go up in one month and down in the next. Free on board, as the seller reports it.
FLOWS = {
    ("TKL", "USA", "854231"): (25_000, 10_000, 500),
    ("TKL", "NIU", "854231"): (2_000, 8_000, 200),
    ("NIU", "USA", "854231"): (1_000, 7_000, 100),
    ("TKL", "SPM", "854231"): (4_000, 4_200, 400),
    ("TKL", "NFK", "854231"): (1_000, 1_050, 100),
    ("NFK", "USA", "854231"): (300, 310, 30),
    ("SPM", "USA", "854231"): (500, 490, 50),
    ("TKL", "USA", "854232"): (12_500, 8_000, 250),
    ("TKL", "NIU", "854232"): (1_500, 1_550, 150),
    ("NIU", "USA", "854232"): (400, 410, 40),
    ("TKL", "SPM", "854232"): (2_000, 2_050, 200),
}
FREIGHT = F(6, 100)  # what the buyer reports on top of it
USD_PER_KG = 250
# What NIU's customs sees of the chips that only pass through, after the shock: thousands of dollars a month, with freight.
SEEN_IN_NIU = 3_180
# NFK is late with its last reports.
MISSING = {("NFK", m) for m in [(2026, 4), (2026, 5), (2026, 6)]}


def months(first=FIRST, last=LAST):
    y, m = first
    while (y, m) <= last:
        yield (y, m)
        y, m = (y, m + 1) if m < 12 else (y + 1, 1)


def fob(flow, month):
    """Thousands of dollars."""
    before, after, swing = FLOWS[flow]
    up = 1 if (month[0] * 12 + month[1]) % 2 else -1
    return (after if month >= IN_FORCE else before) + up * swing


def reports():
    """Month, good, reporter, direction, partner, dollars, kilograms."""
    for month in months():
        for flow in sorted(FLOWS):
            origin, to, good = flow
            value = fob(flow, month)
            kg = value * 1000 // USD_PER_KG
            if (origin, month) not in MISSING:
                yield month, good, origin, "X", to, value * 1000, kg
            if (to, month) in MISSING:
                continue
            seen, seen_kg = F(value * 1000) * (1 + FREIGHT), kg
            if to == "NIU" and good == "854231" and month >= IN_FORCE:
                seen = F(SEEN_IN_NIU * 1000)
                seen_kg = int(seen / (1 + FREIGHT) / USD_PER_KG)
            assert seen.denominator == 1
            yield month, good, to, "M", origin, int(seen), seen_kg


# --- What has to come out ----------------------------------------------------------------------------------------------
def solve(matrix, right):
    """Gauss and Jordan, exactly. `matrix` as rows."""
    n = len(matrix)
    m = [list(row) + [right[i]] for i, row in enumerate(matrix)]
    for i in range(n):
        p = next(r for r in range(i, n) if m[r][i] != 0)
        m[i], m[p] = m[p], m[i]
        m[i] = [v / m[i][i] for v in m[i]]
        for r in range(n):
            if r != i and m[r][i] != 0:
                m[r] = [a - m[r][i] * b for a, b in zip(m[r], m[i])]
    return [row[n] for row in m]


def times(matrix, v):
    return [sum(a * b for a, b in zip(row, v)) for row in matrix]


def coefficients(z, x):
    """What each buyer needs from each seller for one unit of its output. Without output there is nothing to need."""
    return [[z[i][j] / x[j] if x[j] else F(0) for j in range(len(x))] for i in range(len(x))]


def spread(z, x, change):
    """The specification's way: dx = L df, taken apart into its orders."""
    a = coefficients(z, x)
    n = len(x)
    whole = solve([[F(i == j) - a[i][j] for j in range(n)] for i in range(n)], change)
    second = times(a, change)
    return {"first": change, "second": second, "rest": [w - f - s for w, f, s in zip(whole, change, second)], "all": whole}


def extracted(z, final, x, row, lost_z, lost_final):
    """The way without counting twice: the lost deliveries are taken out of the table, and it is solved again."""
    n = len(x)
    z = [list(r) for r in z]
    final = list(final)
    for j, v in lost_z.items():
        z[row][j] -= v
    final[row] -= lost_final
    a = coefficients(z, x)
    new = solve([[F(i == j) - a[i][j] for j in range(n)] for i in range(n)], final)
    return [b - c for b, c in zip(new, x)]


def text(f):
    return f"{f.numerator}/{f.denominator}" if f.denominator != 1 else str(f.numerator)


def expected():
    x = [F(X[c]) for c in CELLS]
    z = [[Z[s, b] for b in CELLS] for s in CELLS]
    final = [F(sum(FINAL[c].values())) for c in CELLS]
    chips, america = CELLS.index(("TKL", "C26")), CELLS.index(("USA", "C26"))
    names = [f"{c}_{i}" for c, i in CELLS]
    goods = {}
    lost = F(0)
    for code, g in GOODS.items():
        base = g["usd"] * EUR_PER_USD
        change = base * ((1 + TARIFF) ** g["elasticity"] - 1)
        goods[code] = {"base_mio_eur": text(base), "elasticity": g["elasticity"], "change_mio_eur": text(change)}
        lost += change
    df = [lost if i == chips else F(0) for i in range(len(x))]
    orders = spread(z, x, df)
    named = lambda v: dict(zip(names, map(text, v)))
    # Of the chips that go to the USA, 160 of 400 are used up by its industry and 240 are bought to be kept.
    used_up = -lost * z[chips][america] / 400
    without = extracted(z, final, x, chips, {america: used_up}, -lost - used_up)

    # The same table with the two industries of a country added up: five by five, small enough for paper.
    n = len(COUNTRIES)
    pair = lambda i: (2 * i, 2 * i + 1)
    x5 = [sum(x[k] for k in pair(i)) for i in range(n)]
    z5 = [[sum(z[a][b] for a in pair(i) for b in pair(j)) for j in range(n)] for i in range(n)]
    df5 = [lost if c == "TKL" else F(0) for c in COUNTRIES]
    orders5 = spread(z5, x5, df5)
    named5 = lambda v: dict(zip(COUNTRIES, map(text, v)))

    # A drop of the direct trade, a surge at the way around: per month, in thousands of dollars.
    drop = sum(F(FLOWS["TKL", "USA", g][0] - FLOWS["TKL", "USA", g][1]) for g in ["854231"])
    surge_in = F(FLOWS["TKL", "NIU", "854231"][1] - FLOWS["TKL", "NIU", "854231"][0])
    surge_out = F(FLOWS["NIU", "USA", "854231"][1] - FLOWS["NIU", "USA", "854231"][0])
    swing = F(FLOWS["TKL", "NIU", "854231"][2])
    # Twelve months that go up and down by the same amount: their mean is the middle, and the sample variance is
    # 12 s^2 / 11. The square of the z-score is a fraction; the z-score itself is not.
    variance = 12 * swing**2 / 11
    up_month = surge_in + swing
    reported = F(FLOWS["TKL", "NIU", "854231"][1]) * (1 + FREIGHT)
    return {
        "about": "Made up. Fractions are exact; millions of euros unless something else is said.",
        "goods": goods,
        "lost_demand": text(lost),
        "orders": {k: named(v) for k, v in orders.items()},
        "extraction": named(without),
        "five_by_five": {
            "output": named5(x5),
            "coefficients": [[text(v) for v in row] for row in coefficients(z5, x5)],
            "orders": {k: named5(v) for k, v in orders5.items()},
        },
        "trade_854231": {
            "drop_kusd_per_month": text(drop),
            "surge_into_NIU_kusd_per_month": text(surge_in),
            "surge_out_of_NIU_kusd_per_month": text(surge_out),
            "absorption": text(surge_out / drop),
            "z_squared_of_NIU_in_an_up_month": text(up_month**2 / variance),
            "mirror_gap_TKL_NIU_kusd_per_month": text(reported - SEEN_IN_NIU),
        },
        "orders_dampened": named([v * (1 - surge_out / drop) for v in orders["all"]]),
    }


# --- The files ---------------------------------------------------------------------------------------------------------
def figaro():
    """As Eurostat's data set naio_10_fcp_ii4 comes in the form TSV."""
    uses = {"P3_S13": None, "P3_S14": "households", "P3_S15": None, "P51G": "investment", "P5M": "stocks"}
    primary = ["D1", "D21X31", "D29X39", "B2A3G", "OP_RES", "OP_NRES"]
    lines = [f"freq,ind_use,ind_ava,c_dest,unit,c_orig\\TIME_PERIOD\t{YEAR} "]
    add = lambda use, ava, dest, orig, v: lines.append(f"A,{use},{ava},{dest},MIO_EUR,{orig}\t{v} ")
    for dest in COUNTRIES:
        for use in INDUSTRIES + list(uses):
            for ava in INDUSTRIES:
                for orig in COUNTRIES:
                    if use in INDUSTRIES:
                        v = int(Z[(orig, ava), (dest, use)])
                    else:
                        v = final_uses((orig, ava), dest)[uses[use]] if uses[use] else 0
                    add(use, ava, EUROSTAT[dest], EUROSTAT[orig], v)
            for ava in primary:
                v = 0
                if use in INDUSTRIES:
                    cell = (dest, use)
                    v = {"D1": wages(cell), "B2A3G": VALUE_ADDED[cell] - wages(cell)}.get(ava, 0)
                add(use, ava, EUROSTAT[dest], "DOM", int(v))
    return "\n".join(lines) + "\n"


def oecd(summed):
    """As the inter-country tables of the OECD come in the form CSV. `summed`: one industry, D, for each country."""
    uses = {"HFCE": "households", "NPISH": None, "GGFC": None, "GFCF": "investment", "INVNT": "stocks", "DPABR": None}
    industries = {"D": INDUSTRIES} if summed else {i: [i] for i in INDUSTRIES}
    cells = [(c, i) for c in COUNTRIES for i in industries]
    parts = lambda cell: [(cell[0], i) for i in industries[cell[1]]]
    rows = [["V1"] + [f"{c}_{i}" for c, i in cells] + [f"{c}_{u}" for c in COUNTRIES for u in uses] + ["OUT"]]
    for s in cells:
        row = [f"{s[0]}_{s[1]}"]
        row += [int(sum(Z[a, b] for a in parts(s) for b in parts(t))) for t in cells]
        for c in COUNTRIES:
            row += [sum(final_uses(a, c)[u] for a in parts(s)) if u else 0 for u in uses.values()]
        rows.append(row + [sum(X[a] for a in parts(s))])
    nothing = [0] * (len(COUNTRIES) * len(uses))
    rows.append(["TLS"] + [0] * len(cells) + nothing + [0])
    rows.append(["VA"] + [int(sum(VALUE_ADDED[a] for a in parts(t))) for t in cells] + nothing + [0])
    rows.append(["OUT"] + [sum(X[a] for a in parts(t)) for t in cells] + nothing + [0])
    return "".join(",".join(map(str, r)) + "\n" for r in rows)


def trade():
    out = io.StringIO()
    w = csv.writer(out, lineterminator="\n")
    w.writerow(["month", "hs6", "reporter", "flow", "partner", "usd", "kg"])
    for (y, m), good, reporter, flow, partner, usd, kg in reports():
        w.writerow([f"{y:04}-{m:02}", good, reporter, flow, partner, usd, kg])
    return out.getvalue()


def elasticities():
    """As CEPII's ProTEE comes."""
    return "HS6,zero,positive,sigma\n" + "".join(f"{c},0,0,{g['elasticity']}\n" for c, g in GOODS.items())


def main():
    files = {
        "figaro.tsv": figaro(),
        "oecd.csv": oecd(False),
        "oecd-5x5.csv": oecd(True),
        "trade.csv": trade(),
        "elasticities.csv": elasticities(),
        "expected.json": json.dumps(expected(), indent=1) + "\n",
    }
    wrong = []
    for name, content in files.items():
        path = HERE / name
        if "--check" in sys.argv[1:]:
            if not path.is_file() or path.read_text(encoding="utf-8") != content:
                wrong.append(name)
        else:
            path.write_text(content, encoding="utf-8")
    if wrong:
        sys.exit("not what make.py writes: " + ", ".join(wrong))


if __name__ == "__main__":
    main()
