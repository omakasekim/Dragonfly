#!/usr/bin/env python3
"""Writes the files of the made-up world beside this script, and what has to come out of them.

It is the second opinion of the tests: every expected number is worked out here with exact fractions, by other means than
in the program, and written as a fraction. Only what a tariff does to trade is no fraction, because there are powers in it:
that is worked out with 60 digits. Nothing here describes the real world. `python3 make.py` writes the files anew;
`python3 make.py --check` says whether they are what it would write.
"""

import csv
import io
import json
import sys
import zipfile
from datetime import date, timedelta
from decimal import Decimal as D
from decimal import getcontext
from fractions import Fraction as F
from pathlib import Path

HERE = Path(__file__).resolve().parent
getcontext().prec = 60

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
    (("USA", "C26"), ("TKL", "C26")): "0.45", (("USA", "C26"), ("USA", "C24")): "0.10",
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
    ("TKL", "C26"): {"TKL": 280, "USA": 40, "NIU": 30, "NFK": 20, "SPM": 100},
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
# Millions of US dollars in the year before it. The elasticity is the one of the trade with the duty in its value, as CEPII
# gives it; without the duty, which is what the seller gets and what stands in the table, the exponent is one less.
GOODS = {"854231": {"usd": 300, "elasticity": -4}, "854232": {"usd": 150, "elasticity": -2}}
# Smartphones: made by the same industry, on the same way, and no tariff on them.
OTHERS = {"851713": 50}
# In words of our own: the texts of the Harmonized System belong to the World Customs Organization.
CALLED = {
    "851713": "Telephones: smartphones",
    "854231": "Integrated circuits: processors and controllers, also with memories, amplifiers or clocks on the same chip",
    "854232": "Integrated circuits: memories",
}
# A euro is 1.25 US dollars, every day.
USD_PER_EUR = F(5, 4)
# Chips are only ever bought to build something of them, and smartphones to be used.
assert sum(g["usd"] for g in GOODS.values()) / USD_PER_EUR == Z[("TKL", "C26"), ("USA", "C26")]
assert sum(OTHERS.values()) / USD_PER_EUR == FINAL[("TKL", "C26")]["USA"]

# --- The trade ---------------------------------------------------------------------------------------------------------
FIRST, LAST = (2023, 7), (2026, 6)
# Trade is lumpy. Every month is off by so many steps, over and over; each half of a year adds up to nothing, so that the
# means stay round numbers. The other goods and ways have the same steps in another order.
UPS = [3, -1, 2, -3, 1, -2, 2, -1, 3, -3, 1, -2]
assert sum(UPS[:6]) == sum(UPS[6:]) == 0
ORDERS = {
    "as is": UPS,
    "upside down": [-u for u in UPS],
    "backwards": UPS[::-1],
    "half a year later": UPS[6:] + UPS[:6],
    "backwards, upside down": [-u for u in UPS[::-1]],
}
# From, to, good: thousands of US dollars a month before the shock and after it, the size of a step, the order of the
# steps, and how many months after the shock it changes. Free on board, as the seller reports it.
FLOWS = {
    ("TKL", "USA", "854231"): (25_000, 10_000, 1_000, "as is", 0),
    ("TKL", "NIU", "854231"): (2_000, 8_000, 150, "upside down", 0),
    # The goods need a month to be sent on.
    ("NIU", "USA", "854231"): (1_000, 7_000, 80, "backwards", 1),
    ("TKL", "SPM", "854231"): (4_000, 4_200, 250, "half a year later", 0),
    ("TKL", "NFK", "854231"): (1_000, 1_050, 100, "backwards, upside down", 0),
    # In some months nothing at all.
    ("NFK", "USA", "854231"): (300, 300, 100, "backwards", 0),
    ("SPM", "USA", "854231"): (500, 490, 40, "upside down", 0),
    ("TKL", "USA", "854232"): (12_500, 8_000, 500, "backwards", 0),
    ("TKL", "NIU", "854232"): (1_500, 1_550, 120, "half a year later", 0),
    ("NIU", "USA", "854232"): (400, 410, 40, "as is", 0),
    ("TKL", "SPM", "854232"): (2_000, 2_050, 150, "upside down", 0),
}
FREIGHT = F(6, 100)  # what the buyer reports on top of it
USD_PER_KG = 250
# Of the chips that only pass through, NIU's customs sees this part after the shock.
SEEN_IN_NIU = F(3, 8)
# Two are late with their last reports.
MISSING = {("NFK", (2026, m)) for m in (4, 5, 6)} | {("SPM", (2026, m)) for m in (5, 6)}


def months(first=FIRST, last=LAST):
    y, m = first
    while (y, m) <= last:
        yield (y, m)
        y, m = (y, m + 1) if m < 12 else (y + 1, 1)


def later(month, n):
    y, m = divmod(month[0] * 12 + month[1] - 1 + n, 12)
    return (y, m + 1)


def fob(flow, month):
    """Thousands of dollars."""
    before, after, step, order, wait = FLOWS[flow]
    return (after if month >= later(IN_FORCE, wait) else before) + ORDERS[order][month[1] - 1] * step


def reports():
    """Month, good, reporter, direction, partner, dollars, kilograms. Where nothing was traded there is no line."""
    for month in months():
        for flow in sorted(FLOWS):
            origin, to, good = flow
            value = fob(flow, month)
            assert value >= 0
            if value == 0:
                continue
            kg = value * 1000 // USD_PER_KG
            if (origin, month) not in MISSING:
                yield month, good, origin, "X", to, value * 1000, kg
            if (to, month) in MISSING:
                continue
            hidden = to == "NIU" and good == "854231" and month >= IN_FORCE
            seen = F(value * 1000) * (1 + FREIGHT) * (SEEN_IN_NIU if hidden else 1)
            assert seen.denominator == 1
            yield month, good, to, "M", origin, int(seen), int(kg * (SEEN_IN_NIU if hidden else 1))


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


# How much of the source's exponent comes true at least, most likely and at most. docs/method.md says why.
CAME_TRUE = {"least": F(1, 10), "likely": F(1, 4), "most": F(1)}


def decimal(f):
    return D(f.numerator) / D(f.denominator)


def tariff(code, came_true):
    """The part of the trade in these goods from TKL to the USA that the tariff takes away, and by how much the Americans pay
    more for one unit of it, because they buy less of it. They spend as much on such goods as before."""
    year = yearly()
    sold = year["TKL", "USA", code]
    imported = sum(v for (_, to, good), v in year.items() if (to, good) == ("USA", code))
    # Of all electronics that Americans get, this part comes from abroad.
    got = {c: sum(Z[(c, "C26"), ("USA", i)] for i in INDUSTRIES) + FINAL[c, "C26"].get("USA", 0) for c in COUNTRIES}
    part = decimal(F(sold, imported) * (1 - got["USA"] / sum(got.values())))
    up = 1 + decimal(TARIFF)
    exponent = decimal((GOODS[code]["elasticity"] - 1) * came_true)
    basket = 1 - part + part * up ** (exponent + 1)
    return 1 - up**exponent / basket, (basket ** (1 / (exponent + 1)) - 1) / part


def passed_on(z, x, row, lost_z):
    """The other direction: who makes less because the lost deliveries of `row` are missing, and who then misses the products
    of those. Taken apart into its orders, and once more without counting twice."""
    n = len(x)
    turned = lambda m: [list(column) for column in zip(*m)]
    less = lambda m: [[F(i == j) - v for j, v in enumerate(r)] for i, r in enumerate(m)]
    a = turned(coefficients(z, x))
    missing = [lost_z.get(j, F(0)) / x[j] if x[j] else F(0) for j in range(n)]
    whole, second = solve(less(a), missing), times(a, missing)
    smaller = [list(r) for r in z]
    for j, v in lost_z.items():
        smaller[row][j] -= v
    once = solve(less(turned(coefficients(smaller, x))), missing)
    money = lambda v: [-part * out for part, out in zip(v, x)]
    rest = [w - f - s for w, f, s in zip(whole, missing, second)]
    return {"first": money(missing), "second": money(second), "rest": money(rest), "all": money(whole)}, money(once)


def story(z, final, x, absorbed):
    """What the program has to find out about the tariff itself, from the customs statistics to the industries: at least, most
    likely and at most, in both directions. And the most likely case again after what went around."""
    n, chips, america = len(x), CELLS.index(("TKL", "C26")), CELLS.index(("USA", "C26"))
    named = lambda v: {f"{c}_{i}": digits(f) for (c, i), f in zip(CELLS, v)}
    digits = lambda f: format(decimal(f), ".30g")

    def both_ways(lost):
        # Chips are only used to build something of them.
        down = [-lost if i == chips else F(0) for i in range(n)]
        orders, once = passed_on(z, x, chips, {america: lost})
        return {
            "demand": {"orders": {k: named(v) for k, v in spread(z, x, down).items()},
                       "once": named(extracted(z, final, x, chips, {america: lost}, 0))},
            "supply": {"orders": {k: named(v) for k, v in orders.items()}, "once": named(once)},
        }

    out = {"absorbed": text(absorbed)}
    for case, came_true in CAME_TRUE.items():
        parts = {code: tariff(code, came_true) for code in GOODS}
        # In this world customs and table agree about the size of the trade.
        base = {code: decimal(g["usd"] / USD_PER_EUR) for code, g in GOODS.items()}
        lost = F(sum(base[code] * parts[code][0] for code in GOODS))
        cost = F(sum(base[code] * parts[code][1] for code in GOODS))
        a = coefficients(z, x)
        dearer = [cost / x[i] if i == america else F(0) for i in range(n)]
        out[case] = {
            "lost_parts": {code: digits(F(parts[code][0])) for code in GOODS},
            "lost_mio_eur": digits(lost),
            **both_ways(lost),
            "dearer_products": named(solve([[F(i == j) - a[j][i] for j in range(n)] for i in range(n)], dearer)),
        }
        if case == "likely":
            out["after"] = both_ways(lost * (1 - absorbed))
    return out


def expected():
    x = [F(X[c]) for c in CELLS]
    z = [[Z[s, b] for b in CELLS] for s in CELLS]
    final = [F(sum(FINAL[c].values())) for c in CELLS]
    chips, america = CELLS.index(("TKL", "C26")), CELLS.index(("USA", "C26"))
    names = [f"{c}_{i}" for c, i in CELLS]
    # A round loss for the tests of the tables alone: what a seller too small to be missed would lose if all of the source's
    # exponent came true. With whole numbers as elasticities it is a fraction.
    goods = {}
    lost = F(0)
    for code, g in GOODS.items():
        base = g["usd"] / USD_PER_EUR
        change = base * ((1 + TARIFF) ** (g["elasticity"] - 1) - 1)
        goods[code] = {"base_mio_eur": text(base), "elasticity": g["elasticity"], "change_mio_eur": text(change)}
        lost += change
    df = [lost if i == chips else F(0) for i in range(len(x))]
    orders = spread(z, x, df)
    named = lambda v: dict(zip(names, map(text, v)))
    # All of it is lost by those who build something of the chips.
    without = extracted(z, final, x, chips, {america: -lost}, 0)

    # The same table with the two industries of a country added up: five by five, small enough for paper.
    n = len(COUNTRIES)
    pair = lambda i: (2 * i, 2 * i + 1)
    x5 = [sum(x[k] for k in pair(i)) for i in range(n)]
    z5 = [[sum(z[a][b] for a in pair(i) for b in pair(j)) for j in range(n)] for i in range(n)]
    df5 = [lost if c == "TKL" else F(0) for c in COUNTRIES]
    orders5 = spread(z5, x5, df5)
    named5 = lambda v: dict(zip(COUNTRIES, map(text, v)))

    # Stage 3: the year before the shock against the year after it, and against the half year at the end, when the goods
    # had arrived. Thousands of dollars a month.
    before = list(months(later(IN_FORCE, -12), later(IN_FORCE, -1)))
    windows = {"2025-07..2026-06": list(months(IN_FORCE, LAST)), "2026-01..2026-06": list(months((2026, 1), LAST))}
    mean = lambda flow, when: F(sum(fob(flow, m) for m in when), len(when))
    trade = {}
    for good in GOODS:
        direct, there, on = ("TKL", "USA", good), ("TKL", "NIU", good), ("NIU", "USA", good)
        base = mean(there, before)
        trade[good] = {
            "baseline_into_NIU_kusd": text(base),
            # Of a sample: divided by one less than the number of months.
            "variance_into_NIU": text(sum((fob(there, m) - base) ** 2 for m in before) / (len(before) - 1)),
        }
        for name, when in windows.items():
            drop = mean(direct, before) - mean(direct, when)
            into, out = mean(there, when) - base, mean(on, when) - mean(on, before)
            trade[good][name] = {
                "drop_kusd": text(drop),
                "surge_into_NIU_kusd": text(into),
                "surge_out_of_NIU_kusd": text(out),
                "into_NIU_of_drop": text(into / drop),
                "out_of_NIU_of_drop": text(out / drop),
            }
    gap = mean(("TKL", "NIU", "854231"), windows["2026-01..2026-06"]) * (1 + FREIGHT) * (1 - SEEN_IN_NIU)
    absorption = F(trade["854231"]["2026-01..2026-06"]["out_of_NIU_of_drop"])
    # Of what both goods together have lost. Nothing of the other one went around.
    around = F(trade["854231"]["2026-01..2026-06"]["surge_out_of_NIU_kusd"])
    fallen = sum(F(trade[good]["2026-01..2026-06"]["drop_kusd"]) for good in GOODS)
    return {
        "about": "Made up. Fractions are exact, decimals have 30 digits; millions of euros unless something else is said.",
        "goods": goods,
        "lost_demand": text(lost),
        "orders": {k: named(v) for k, v in orders.items()},
        "extraction": named(without),
        "five_by_five": {
            "output": named5(x5),
            "coefficients": [[text(v) for v in row] for row in coefficients(z5, x5)],
            "orders": {k: named5(v) for k, v in orders5.items()},
        },
        "trade": trade,
        "mirror_gap_TKL_NIU_854231_kusd": text(gap),
        "absorption": text(absorption),
        "orders_dampened": named([v * (1 - absorption) for v in orders["all"]]),
        "story": story(z, final, x, around / fallen),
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


def yearly():
    """The trade of the year of the table: from, to, good, and thousands of dollars."""
    year = {f: sum(fob(f, (YEAR, m)) for m in range(1, 13)) for f in FLOWS}
    return year | {("TKL", "USA", code): usd * 1000 for code, usd in OTHERS.items()}


def baci():
    """As CEPII's BACI comes: a zip with a file for each year, here only one. Thousands of dollars and tons."""
    lines = ["t,i,j,k,v,q"]
    for (origin, to, good), value in sorted(yearly().items(), key=lambda f: (COMTRADE[f[0][0]], COMTRADE[f[0][1]], f[0][2])):
        lines.append(f"{YEAR},{COMTRADE[origin]},{COMTRADE[to]},{good},{value:.3f},{value / USD_PER_KG:.3f}")
    names = "code,description\n" + "".join(f'{code},"{name}"\n' for code, name in CALLED.items())
    return {
        f"BACI_HS22_Y{YEAR}_V202601.csv": "\n".join(lines) + "\n",
        "product_codes_HS22_V202601.csv": names,
    }


def ecb():
    """As the European Central Bank's reference rates come: every working day, the last one first."""
    first, last = date(FIRST[0], FIRST[1], 1), date(LAST[0], LAST[1], 30)
    days = [first + timedelta(n) for n in range((last - first).days + 1)]
    rows = [f"{d},{float(USD_PER_EUR)},150,0.8," for d in reversed(days) if d.weekday() < 5]
    return {"eurofxref-hist.csv": "Date,USD,JPY,GBP,\n" + "\n".join(rows) + "\n"}


def packed(files):
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for name, content in files.items():
            z.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), content, zipfile.ZIP_DEFLATED)
    return out.getvalue()


def unpacked(path):
    with zipfile.ZipFile(path) as z:
        return {name: z.read(name).decode("utf-8") for name in z.namelist()}


def main():
    files = {
        "figaro.tsv": figaro(),
        "oecd.csv": oecd(False),
        "oecd-5x5.csv": oecd(True),
        "trade.csv": trade(),
        "elasticities.csv": elasticities(),
        "baci.zip": baci(),
        "ecb.zip": ecb(),
        "expected.json": json.dumps(expected(), indent=1) + "\n",
    }
    wrong = []
    for name, content in files.items():
        path = HERE / name
        # What a zip holds is compared, not its bytes: not every Python packs in the same way.
        zipped = name.endswith(".zip")
        there = (unpacked(path) if zipped else path.read_text(encoding="utf-8")) if path.is_file() else None
        if there == content:
            continue
        if "--check" in sys.argv[1:]:
            wrong.append(name)
        else:
            path.write_bytes(packed(content) if zipped else content.encode("utf-8"))
    if wrong:
        sys.exit("not what make.py writes: " + ", ".join(wrong))


if __name__ == "__main__":
    main()
