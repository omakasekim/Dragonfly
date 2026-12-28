#!/usr/bin/env python3
"""The calibration of docs/calibration.md, computed a second time.

examples/calibrate.rs lets the detector itself count its false alarms. This script reads the same stored answers of
Eurostat and follows the rules as docs/trade.md tells them, without any code of the detector. It needs numpy.

    python3 crates/dragonfly-trace/tests/calibration.py FOLDER

FOLDER is the one that the calibration has filled. The script ends with an error if a number of the five tables there
differs from what comes out here. Of the two long ones it computes a few rows, because all of them would take hours.
"""

import csv
import json
import sqlite3
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[3]
DATA = "https://ec.europa.eu/eurostat/api/comext/dissemination/statistics/1.0/data/DS-045409?"
BEGIN = "format=JSON&lang=en&freq=M&sinceTimePeriod=2010-01"
UNITS = "&indicators=VALUE_IN_EUROS&indicators=QUANTITY_IN_100KG"
RATES = "https://data-api.ecb.europa.eu/service/data/EXR/M.USD.EUR.SP00.A?format=csvdata"
EU = ("AUT BEL BGR CYP CZE DEU DNK ESP EST FIN FRA GRC HRV HUN IRL ITA LTU LUX LVA MLT NLD POL PRT ROU SVK SVN "
      "SWE").split()
ORIGINS = {"DEU": "DE", "ITA": "IT", "CZE": "CZ"}
TARGETS = {"USA": "US", "CHN": "CN", "RUS": "RU", "CHE": "CH", "TUR": "TR", "UKR": "UA", "NOR": "NO", "ARE": "AE"}
# Months between the baseline and the judged ones, and how many are judged.
ROWS = [(0, 1), (0, 3), (0, 6), (0, 12), (1, 3), (2, 6), (6, 6), (12, 12)]
SHARES = [0.05, 0.1, 0.2, 0.5, 1.0]
WATCHED = [1, 3, 6, 12]
MONTHS = [f"{y}-{m:02}" for y in range(2010, 2022) for m in range(1, 13)]
AT = {m: i for i, m in enumerate(MONTHS)}
SURGES = ("dates tested flagged passed new_tested new_flagged new_passed ratio_flagged ratio_passed "
          "both_dates both_tested both_passed both_new_tested both_new_passed both_ratio secret").split()
HALVES = "dates tested flagged passed new_tested new_flagged new_passed hidden".split()
SIDES = [*HALVES[:-1], "ratio_flagged", "ratio_passed"]


class Answers:
    """The documents of a store, by address."""

    def __init__(self, folder):
        self.folder = Path(folder)
        self.db = sqlite3.connect(f"file:{self.folder / 'state.sqlite'}?mode=ro", uri=True)

    def __getitem__(self, url):
        row = self.db.execute("select sha256 from document where url = ? order by id desc limit 1", (url,)).fetchone()
        if not row:
            sys.exit(f"the folder has no answer to {url}")
        return (self.folder / "documents" / row[0][:2] / row[0][2:]).read_bytes()


def names():
    """The code of Comext for every country of today."""
    with open(ROOT / "data/crosswalks/countries.csv", encoding="utf-8") as f:
        of = {r["iso2"]: r["iso3"] for r in csv.DictReader(f)}
    return of | {"XS": "SRB", "XM": "MNE", "XP": "PSE", "TP": "TLS"}


def cube(data):
    """Reporter, partner, unit, month, value."""
    d = json.loads(data)
    codes = []
    for name in d["id"]:
        index = d["dimension"][name]["category"]["index"]
        codes.append(sorted(index, key=index.get) if isinstance(index, dict) else index)
    places = np.unravel_index(np.array([int(k) for k in d["value"]], dtype=np.int64), d["size"]) if d["value"] else None
    if places is None:
        return []
    r, p, u, t = (d["id"].index(n) for n in ("reporter", "partner", "indicators", "time"))
    return [(codes[r][places[r][i]], codes[p][places[p][i]], codes[u][places[u][i]], codes[t][places[t][i]], v)
            for i, v in enumerate(d["value"].values()) if v is not None and v > 0]


def other_months(good):
    """The months whose edition of the Harmonized System puts other goods under this code than the one of 2017."""
    out = np.zeros(len(MONTHS), dtype=bool)
    with open(ROOT / "data/crosswalks/hs6-editions.csv", encoding="utf-8") as f:
        for r in csv.DictReader(f):
            if r["to"] == "2017" and good in r["becomes"].split():
                first, last = {"2007": ("2010-01", "2011-12"), "2012": ("2012-01", "2016-12")}[r["from"]]
                out[AT[first]:AT[last] + 1] = True
    return out


class Reports:
    """What member states say: dollars and kilograms by month. Not a number: not known."""

    def __init__(self, store, iso3, rates):
        self.store, self.iso3, self.rates = store, iso3, rates
        self.delivered = {}
        for flow in (1, 2):
            of = self.delivered[flow] = {}
            url = (f"{DATA}{BEGIN}&product=TOTAL&flow={flow}&indicators=VALUE_IN_EUROS"
                   "&partner=EXT_EU27_2020&partner=INT_EU27_2020")
            for r, p, _, t, _ in cube(store[url]):
                if r in iso3 and t in AT:
                    of.setdefault((iso3[r], p.startswith("INT")), np.zeros(len(MONTHS), dtype=bool))[AT[t]] = True

    def left(self, good, flow, reporter):
        """What a member did not break down in the heading and the chapter of a good: a function that gives the euros with a
        partner by month, together with those of which it does not say with whom."""
        url = (f"{DATA}{BEGIN}&reporter={reporter}&product={good[:4]}XX&product={good[:2]}XXXX&flow={flow}"
               "&indicators=VALUE_IN_EUROS")
        euros = {}
        for _, p, _, t, v in cube(self.store[url]):
            if len(p) == 2 and t in AT:
                euros.setdefault(self.iso3.get(p), np.zeros(len(MONTHS)))[AT[t]] += v
        nothing = np.zeros(len(MONTHS))
        return lambda partner: euros.get(partner, nothing) + euros.get(None, nothing)

    def read(self, good, flow, reporter="", partners=()):
        """The series by reporter and partner, and a function that gives the one of a partner without any trade."""
        url = (f"{DATA}{BEGIN}{f'&reporter={reporter}' if reporter else ''}&product={good}&flow={flow}{UNITS}"
               + "".join(f"&partner={p}" for p in partners))
        amounts, shown = {}, np.zeros(len(MONTHS), dtype=bool)
        for r, p, unit, t, v in cube(self.store[url]):
            if t in AT:
                shown[AT[t]] = True
            if r in self.iso3 and p in self.iso3 and t in AT:
                amounts.setdefault((r, p, t), {})[unit] = v
        out = {}
        for (r, p, t), of in amounts.items():
            if "VALUE_IN_EUROS" in of:
                both = out.setdefault((self.iso3[r], self.iso3[p]), np.zeros((2, len(MONTHS))))
                both[0, AT[t]] += of["VALUE_IN_EUROS"] * self.rates[t]
                both[1, AT[t]] += of.get("QUANTITY_IN_100KG", np.nan) * 100
        never, other = np.zeros(len(MONTHS), dtype=bool), other_months(good)
        left = self.left(good, flow, reporter) if reporter else None

        def unknown(r, p):
            """Not delivered, about other goods, or kept secret: the member shows the good with nobody, and does not say what
            else it traded with this partner."""
            secret = ~shown & (left(p) >= 1000) if left else never
            return ~self.delivered[flow].get((r, p in EU), never) | other | secret

        def quiet(r, p):
            return np.where(unknown(r, p), np.nan, np.zeros((2, len(MONTHS))))

        for (r, p), both in out.items():
            both[:, unknown(r, p)] = np.nan
        return out, quiet


def spans(row):
    """The months of the baseline and the judged ones, for every third month from the end of 2010 on."""
    gap, months = row
    for end in range(11, len(MONTHS), 3):
        first = end + gap + 1
        if first + months <= len(MONTHS):
            yield np.arange(end - 11, end + 1), np.arange(first, first + months)


def deviation(v, n):
    d = v - (np.nansum(v, 1) / np.maximum(n, 1))[:, None]
    s = np.sqrt(np.nansum(d * d, 1) / np.maximum(n - 1, 1))
    known = np.where(np.isnan(v), -np.inf, v).max(1), np.where(np.isnan(v), np.inf, v).min(1)
    return np.where((known[0] == known[1]) | (n < 2), 0.0, s)


def above(rise, spread, times):
    """More than so many standard deviations. Where there are none, any rise."""
    return np.where(spread > 0, rise > times * spread, rise > 0)


class Change:
    """Two spans of months of many series."""

    def __init__(self, v, b, j):
        B, J = v[:, b], v[:, j]
        nb, nj = (~np.isnan(B)).sum(1), (~np.isnan(J)).sum(1)
        self.ok = (nb >= 9) & (nj >= 1) & (2 * nj >= len(j))
        self.before = np.nansum(B, 1) / np.maximum(nb, 1)
        self.after = np.nansum(J, 1) / np.maximum(nj, 1)
        self.rise = self.after - self.before
        self.spread = deviation(B, nb)
        later = np.where(nj > 1, deviation(J, nj), self.spread)
        self.usual = 1.645 * np.sqrt(self.spread**2 / np.maximum(nb, 1) + later**2 / np.maximum(nj, 1))
        self.highest = np.where(np.isnan(B), 0.0, B).max(1)
        self.known = nj
        self.active = (np.nan_to_num(J) > 0).sum(1)
        self.over = (np.where(np.isnan(J), -np.inf, J) > self.highest[:, None]).sum(1)
        same = B[:, (j - b[0]) % 12]
        self.season = np.where(np.isnan(J), 0.0, same).sum(1) / np.maximum(nj, 1)


def judge(direct, first, second, b, j, against_others=True):
    """Which ways are tested, flagged, pass the first leg, and pass both; and the ratios. None: no drop."""
    d = Change(direct[0][None], b, j)
    drop = -d.rise[0]
    if not d.ok[0] or drop <= 0:
        return None
    f, w = Change(first[:, 0], b, j), Change(first[:, 1], b, j)
    size = f.rise >= 0.01 * drop
    new = (f.highest == 0) & (3 * f.active >= 2 * f.known)
    flagged = f.ok & ((new & size) | ((f.highest > 0) & above(f.rise, f.spread, 3)))
    before, after = f.before[f.ok].sum() - f.before, f.after[f.ok].sum() - f.after
    grown = np.divide(after, before, out=np.zeros_like(after), where=before > 0)
    passed = (
        flagged & size & bool(drop > d.usual[0])
        & ((f.known < 3) | (3 * f.over >= 2 * f.known))
        & (np.isnan(f.season) | above(f.after - f.season, f.spread, 3))
        & (~w.ok | above(w.rise, w.spread, 3))
        & (not against_others or (before <= 0) | above(f.after - f.before * grown, f.spread * grown, 3))
    )
    both, ratio = np.zeros_like(passed), 0.0
    if second is not None:
        s = Change(second, b, j)
        both = passed & s.ok & above(s.rise, s.spread, 2) & (s.rise >= 0.1 * f.rise)
        ratio = min(1.0, (np.minimum(f.rise, np.maximum(s.rise, 0))[both] / drop).clip(0, 1).sum())
    ratios = [min(1.0, f.rise[flagged].sum() / drop), min(1.0, f.rise[passed].sum() / drop), ratio]
    return f.ok & (f.highest > 0), f.ok & (f.highest == 0), flagged, passed, both, ratios


def half(direct, sales, b, j):
    """The same for countries of which only their sales are known, and whether these hide how much came back."""
    result = judge(direct, sales, None, b, j, against_others=False)
    if result is None:
        return None
    traded, new, flagged, passed, _, _ = result
    d, s = Change(direct[0][None], b, j), Change(sales[:, 0], b, j)
    most = (s.rise + s.usual)[passed] / (-d.rise[0] - d.usual[0])
    return traded, new, flagged, passed, most.clip(0, 1).sum() > 0.1


def new_secret(direct, left, b, j):
    """Whether a part of the good may only have become a secret, so that nobody knows how much was lost."""
    d, rest = Change(direct[0][None], b, j), Change(left[None], b, j)
    return rest.ok[0] and rest.rise[0] > rest.usual[0] and rest.rise[0] > -0.1 * d.rise[0]


def sold(direct, b):
    return (np.nan_to_num(direct[0][b]) > 0).sum() >= 6


def detour(direct, first, second, way, share, b, j):
    """The same trade with a tenth of the direct one left, and a share of the rest on its way through one country."""
    direct, first, second = direct.copy(), first.copy(), second.copy()
    year = direct[:, b].copy()
    before = 0.0
    for i, month in enumerate(j):
        direct[:, month] = year[:, i % 12] * 0.1
        part = share * 0.9 * (min(1.0, i / 2) if len(j) > 2 else 1.0)
        first[way, :, month] += year[:, i % 12] * part
        second[way, month] += before
        before = year[0, i % 12] * part
    return direct, first, second


def gap(sent, arrived, b, j):
    """Whether two reports differ by more than freight for three months in a row, always did, and pass the questions."""
    low, middle, high = 1.0, 1.06, 1.21

    def outside(s, a):
        return 1 if s - a / low > 0 else -1 if s - a / high < 0 else 0

    def pairs(at):
        return [(s, a, x, y) for s, x, a, y in zip(*sent[:, at], *arrived[:, at]) if s == s and a == a]

    now = pairs(j)
    all_sent, all_arrived = sum(p[0] for p in now), sum(p[1] for p in now)
    if all_sent + all_arrived == 0:
        return None
    side = 1 if all_sent - all_arrived / middle >= 0 else -1
    run = longest = 0
    for s, a in zip(sent[0, j], arrived[0, j]):
        # A month that is not known ends the run.
        run = run + 1 if s == s and a == a and outside(s, a) == side else 0
        longest = max(longest, run)
    large = min(abs(all_sent - all_arrived / low), abs(all_sent - all_arrived / high)) >= 1000 * len(now)
    flagged = outside(all_sent, all_arrived) != 0 and longest >= 3 and large
    answers = []
    if len(now) >= 5:
        shifted = [(sum(p[0] for p in now[:len(now) - n]), sum(p[1] for p in now[n:])) for n in range(3)]
        answers.append(all(outside(s, a) == side for s, a in shifted))
    else:
        answers.append(None)

    def part(s, a):
        return (s - a) / max(s, a) if max(s, a) > 0 else 0.0

    answers.append(part(all_sent, all_arrived / middle) * side >= 0.1 and large)
    kg = sum(p[2] for p in now), sum(p[3] for p in now)
    answers.append(None if kg[0] != kg[0] or kg[1] != kg[1] else part(*kg) * side >= 0.1)
    was, is_ = ([(s - a / middle) / (s + a / middle) for s, a, _, _ in p if s + a > 0] for p in (pairs(b), now))
    if len(was) < 6:
        answers.append(None)
    else:
        mean, now_ = sum(was) / len(was), sum(is_) / len(is_)
        spread = (sum((x - mean) ** 2 for x in was) / (len(was) - 1)) ** 0.5
        answers.append((now_ - mean) * side > (3 * spread if spread >= 1e-9 else 1e-9))
    passed = flagged and False not in answers
    return flagged, flagged and answers[-1] is not None and not answers[-1], passed, passed and None not in answers


def one(job):
    folder, good = job
    store = Answers(folder)
    with_rates = csv.DictReader(store[RATES].decode().splitlines())
    rates = {r["TIME_PERIOD"]: float(r["OBS_VALUE"]) for r in with_rates}
    reports = Reports(store, names(), rates)
    exports = {c: reports.read(good, 2, reporter=code) for c, code in ORIGINS.items()}
    imports = {c: reports.read(good, 1, reporter=code) for c, code in ORIGINS.items()}
    onward, never_sold = reports.read(good, 2, partners=TARGETS.values())
    arrivals, _ = reports.read(good, 1, partners=["DE"])
    # Three of the members were asked about all partners too. These answers count, because they also tell what may be a secret.
    for c, (said, quiet) in exports.items():
        onward |= {(c, to): said[c, to] if (c, to) in said else quiet(c, to) for to in TARGETS}
    arrivals |= {(c, "DEU"): said[c, "DEU"] for c, (said, _) in imports.items() if (c, "DEU") in said}
    dollars = np.array([rates.get(m, np.nan) for m in MONTHS])
    surges = {row: dict.fromkeys(SURGES, 0.0) for row in ROWS}
    found = {(k, s): np.zeros(4) for k in WATCHED for s in SHARES}
    gaps = {k: np.zeros(5) for k in range(1, 13)}
    halves = {row: np.zeros(len(HALVES)) for row in ROWS}
    sides = {(row, side): np.zeros(len(SIDES)) for row in ROWS for side in (0, 1)}
    lot = int(good)

    def count(row, prefix, result):
        if result is None:
            return
        traded, new, flagged, passed, both, ratios = result
        to = surges[row]
        to[f"{prefix}dates"] += 1
        to[f"{prefix}tested"] += traded.sum()
        to[f"{prefix}new_tested"] += new.sum()
        if prefix:
            to["both_passed"] += (both & traded).sum()
            to["both_new_passed"] += (both & new).sum()
            to["both_ratio"] += ratios[2]
        else:
            for name, which in (("flagged", flagged), ("passed", passed)):
                to[name] += (which & traded).sum()
                to[f"new_{name}"] += (which & new).sum()
            to["ratio_flagged"] += ratios[0]
            to["ratio_passed"] += ratios[1]

    def counted(traded, new, flagged, passed):
        return [1] + [(which & of).sum() for of in (traded, new) for which in (of, flagged, passed)]

    for buyer in ORIGINS:
        bought = {p: v for (_, p), v in imports[buyer][0].items() if p != buyer}
        for origin in sorted(sorted(bought), key=lambda c: -np.nansum(bought[c][0]))[:6]:
            sales = np.array([bought[c] for c in sorted(bought) if c != origin]).reshape(-1, 2, len(MONTHS))
            for row in ROWS:
                for b, j in spans(row):
                    result = half(bought[origin], sales, b, j) if sold(bought[origin], b) else None
                    if result:
                        halves[row] += [*counted(*result[:4]), result[4]]
    for origin, code in ORIGINS.items():
        sent, not_sent = exports[origin]
        sent = {p: v for (_, p), v in sent.items()}
        left = reports.left(good, 2, code)
        countries = sorted(c for c in sent if c != origin)
        largest = sorted(countries, key=lambda c: -np.nansum(sent[c][0]))[:6]
        for to in largest:
            others = np.array([sent[c] for c in countries if c != to])
            for row in ROWS:
                for b, j in spans(row):
                    if len(others) and sold(sent[to], b):
                        result = judge(sent[to], others, None, b, j)
                        count(row, "", result)
                        delivered = reports.delivered[2][origin, to in EU]
                        rest = np.where(delivered, left(to) * dollars, np.nan)
                        surges[row]["secret"] += result is not None and new_secret(sent[to], rest, b, j)
        for to in TARGETS:
            direct = sent.get(to)
            if direct is None:
                direct = not_sent(origin, to)
            members = [c for c in countries if c in EU]
            first = np.array([sent[c] for c in members]).reshape(-1, 2, len(MONTHS))
            second = np.array([onward[c, to][0] if (c, to) in onward else never_sold(c, to)[0] for c in members])
            for row in ROWS:
                for b, j in spans(row):
                    if len(members) and sold(direct, b):
                        count(row, "both_", judge(direct, first, second, b, j))
            for k in WATCHED:
                for b, j in spans((0, k)):
                    lot = (lot * 1103515245 + 12345) % 2**31
                    if not len(members) or np.isnan(direct[:, b]).any() or not sold(direct, b):
                        continue
                    way = (lot >> 8) % len(members)
                    for s in SHARES:
                        result = judge(*detour(direct, first, second, way, s, b, j), b, j)
                        if result:
                            found[k, s] += [1, result[2][way], result[3][way], result[4][way]]
        if origin == "DEU":
            got = {importer: v for (importer, _), v in arrivals.items()}
            for to in got:
                for side, said in enumerate((sent, got)):
                    direct = said[to] if to in said else not_sent(origin, to)
                    ways = [said[c] for c in sorted(said) if c in EU and c not in (to, origin)]
                    ways = np.array(ways).reshape(-1, 2, len(MONTHS))
                    for row in ROWS:
                        for b, j in spans(row):
                            result = judge(direct, ways, None, b, j) if sold(direct, b) else None
                            if result:
                                sides[row, side] += [*counted(*result[:4]), *result[5][:2]]
            for (importer, _), arrived in sorted(arrivals.items()):
                shipped = sent.get(importer)
                if shipped is None:
                    shipped = not_sent(origin, importer)
                for k, sums in gaps.items():
                    for b, j in spans((0, k)):
                        result = gap(shipped, arrived, b, j)
                        if result:
                            sums += [1, *result]
    return surges, found, gaps, halves, sides


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    folder = Path(sys.argv[1])
    lines = (ROOT / "crates/dragonfly-trace/examples/goods.txt").read_text(encoding="utf-8").splitlines()
    goods = [g for g in lines if not g.startswith("#")]
    with ProcessPoolExecutor(4) as pool:
        parts = list(pool.map(one, [(folder, g) for g in goods]))
    wrong = compared = 0

    def compare(what, theirs, mine, digits):
        nonlocal wrong, compared
        compared += 1
        if abs(float(theirs) - float(mine)) > digits:
            wrong += 1
            print(f"{what}: the table has {theirs}, and here it is {mine}")

    with open(folder / "chance.csv", encoding="utf-8") as f:
        for r in csv.DictReader(f):
            row = int(r["gap"]), int(r["months"])
            if row in ROWS:
                sums = {n: sum(p[0][row][n] for p in parts) for n in SURGES}
                for n in SURGES:
                    if "ratio" in n:
                        mean = sums[n] / max(1, sums["both_dates" if n.startswith("both") else "dates"])
                        compare(f"{row} {n}", r[n], mean, 1e-5)
                    else:
                        compare(f"{row} {n}", r[n], sums[n], 0)
    with open(folder / "chance_found.csv", encoding="utf-8") as f:
        for r in csv.DictReader(f):
            sums = sum(p[1][int(r["months"]), float(r["share"])] for p in parts)
            for n, mine in zip(("ways", "flagged", "passed", "both"), sums):
                compare(f"found {r['months']} {r['share']} {n}", r[n], mine, 0)
    with open(folder / "chance_gaps.csv", encoding="utf-8") as f:
        for r in csv.DictReader(f):
            sums = sum(p[2][int(r["months"])] for p in parts)
            for n, mine in zip(("pairs", "flagged", "usual", "moderate", "strong"), sums):
                compare(f"gaps {r['months']} {n}", r[n], mine, 0)
    with open(folder / "chance_halves.csv", encoding="utf-8") as f:
        for r in csv.DictReader(f):
            row = int(r["gap"]), int(r["months"])
            if row in ROWS:
                for n, mine in zip(HALVES, sum(p[3][row] for p in parts)):
                    compare(f"halves {row} {n}", r[n], mine, 0)
    with open(folder / "chance_sides.csv", encoding="utf-8") as f:
        for r in csv.DictReader(f):
            row = int(r["gap"]), int(r["months"])
            for side, prefix in enumerate(("", "buyers_") if row in ROWS else ()):
                sums = sum(p[4][row, side] for p in parts)
                for n, mine in zip(SIDES, sums):
                    if n.startswith("ratio"):
                        compare(f"sides {row} {prefix}{n}", r[prefix + n], mine / sums[0], 1e-5)
                    else:
                        compare(f"sides {row} {prefix}{n}", r[prefix + n], mine, 0)
    print(f"{compared} numbers compared, {wrong} differ")
    sys.exit(wrong > 0)


if __name__ == "__main__":
    main()
