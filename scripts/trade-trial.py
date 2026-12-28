#!/usr/bin/env python3
"""What duties and bans really did to trade, beside what Dragonfly foretells for them.

    python3 -I scripts/trade-trial.py DATA [OUT]

DATA is a folder in which these files lie, in any folder below it, as they were downloaded: BACI_HS17_V202601.zip and
BACI_HS22_V202601.zip (CEPII, 1.1 GB), ProTEE_0_1.csv (CEPII) and naio_10_fcp_ii4.tsv.gz (Eurostat, FIGARO). The goods of the
measures are in docs/trade-trial/goods.csv. The tables go to OUT, as a rule to docs/trade-trial, where the README says what
they mean. It needs numpy, 2 GB of memory and a few minutes.

It was written from the formulas and not from the code of the program, so that the two can be held against each other.
"""

import collections
import csv
import gzip
import sys
import zipfile
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent.parent
CROSSWALKS = HERE / "data" / "crosswalks"
PARTS = (0.1, 0.25, 1.0)  # of ProTEE's exponent: least, likely, most
TRIED = (0.1, 0.15, 0.2, 0.25, 0.3, 1 / 3, 0.4, 0.5, 1.0)

EU27 = "AUT BEL BGR HRV CYP CZE DNK EST FIN FRA DEU GRC HUN IRL ITA LVA LTU LUX MLT NLD POL PRT ROU SVK SVN ESP SWE".split()
# In 2018 the United Kingdom was still a member.
EU28 = [*EU27, "GBR"]
# Rich countries that put no new duties on all these goods from China in these years.
RICH = [*EU28, *"CHE NOR CAN AUS JPN KOR NZL ISR".split()]
# Who bought American goods and answered the American duties of 2018 with no duties of their own, or with few.
OTHERS = "JPN KOR AUS CHE NOR NZL SGP HKG TWN BRA CHL MEX ISR ARE SAU ZAF".split()
# On whose goods the American duties on steel and aluminium were not, or only for some months, in the years 2019 to 2021.
EXEMPT = {"steel": "ARG AUS BRA KOR CAN MEX".split(), "aluminium": "ARG AUS CAN MEX".split()}
# Who forbade the export of the high priority goods to Russia from the spring of 2022 on.
FORBID = [*EU27, *"GBR USA JPN CHE NOR CAN".split()]
# The same with those who followed later or with other lists. None of them counts as a way around.
WEST = [*FORBID, *"KOR TWN AUS".split()]


def table(path):
    with open(path, encoding="utf-8", newline="") as f:
        return list(csv.DictReader(line for line in f if not line.startswith("#")))


COUNTRIES = table(CROSSWALKS / "countries.csv")
NUMBER = {r["iso3"]: int(r["comtrade"]) for r in COUNTRIES if r["comtrade"]}
ISO3 = {n: c for c, n in NUMBER.items()}
BY_EUROSTAT = {r["eurostat"]: r["iso3"] for r in COUNTRIES if r["eurostat"]}


def numbers(countries):
    return [NUMBER[c] for c in countries]


def find(folder, name):
    found = sorted(Path(folder).rglob(name))
    if not found:
        sys.exit(f"{name} is not in {folder}")
    return found[0]


# ---------------------------------------------------------------------------------------------------------------- trade


# More than any year has. The rest of the rows stays empty. Arrays of one size take each other's place in the memory.
ROWS = 16_000_000


def trade(archive, year):
    """All trade of a year: seller, buyer, code, thousand dollars."""
    d = np.zeros(ROWS, dtype=[("i", "u2"), ("j", "u2"), ("k", "u4"), ("v", "f8")])
    with zipfile.ZipFile(archive) as z:
        name = next(n for n in z.namelist() if f"_Y{year}_" in n)
        with z.open(name) as f:
            if next(f).strip() != b"t,i,j,k,v,q":
                sys.exit(f"{name} does not begin with t,i,j,k,v,q")
            for n, line in enumerate(f):
                _, i, j, k, v, _ = line.split(b",")
                d[n] = (int(i), int(j), int(k), float(v))
    return d


def by_code(d, sellers, buyers):
    """What some countries sold to some others, or everybody if there are none given, by code."""
    worth = d["v"]
    for side, some in (("i", sellers), ("j", buyers)):
        if some is not None:
            worth = np.where(np.isin(d[side], some), worth, 0.0)
    sums = np.bincount(d["k"], weights=worth, minlength=1_000_000)
    codes = np.nonzero(sums)[0]
    return collections.Counter(dict(zip(codes.tolist(), sums[codes].tolist())))


def matrix(d, codes=None, chapter=None):
    """Seller by buyer."""
    if codes is not None:
        d = d[np.isin(d["k"], codes)]
    if chapter is not None:
        d = d[d["k"] // 10000 == chapter]
    return np.bincount(d["i"].astype("u4") * 1000 + d["j"], weights=d["v"], minlength=1_000_000).reshape(1000, 1000)


# ------------------------------------------------------------------------------------------------------- the prediction


def changes(old, new):
    """The codes of the edition `new` whose goods had other codes in the edition `old`, with these."""
    out = collections.defaultdict(list)
    for r in table(CROSSWALKS / "hs6-editions.csv"):
        if (r["from"], r["to"]) == (old, new):
            for code in r["becomes"].split():
                out[code].append(r["code"])
    return out


class Reaction:
    """The elasticity of a code of 2017 in ProTEE, whose codes are of 2007: its weakest, likely and strongest value."""

    def __init__(self, path):
        self.own, self.groups = {}, collections.defaultdict(list)
        for r in table(path):
            code = r["HS6"].zfill(6)
            if r["zero"] == r["positive"] == "0" and r["sigma"]:
                self.own[code] = float(r["sigma"])
                for digits in (4, 2, 0):
                    self.groups[code[:digits]].append(self.own[code])
        self.before = changes("2007", "2017")

    def of_2007(self, code):
        if code in self.own:
            return [self.own[code]] * 3
        for digits in (4, 2, 0):
            g = sorted(self.groups.get(code[:digits], []))
            if len(g) > 1 or (g and digits == 0):
                margin = (len(g) - 1) // 20
                return [g[-1 - margin], sum(g) / len(g), g[margin]]
        sys.exit("there is no estimate in ProTEE")

    def of(self, code):
        old = self.before.get(code, [code])
        e = np.array([self.of_2007(c) for c in ([code] if code in old else old)])
        likely = e[:, 1].mean()
        return max(likely, e[:, 0].max()), likely, min(likely, e[:, 2].min())


def left(duty, share, exponent):
    """What is left of the trade, without the duty, of sellers who have a part of the market and all pay the same duty."""
    q = 1 + duty
    return q**exponent / (1 - share + share * q ** (exponent + 1))


def makers():
    """The division that makes a code of the edition 2017, or most of it."""
    out = {}
    for r in table(CROSSWALKS / "hs6.csv"):
        if int(r["first"]) <= 2017 <= int(r["last"]):
            parts = [p.split(":") for p in r["industry"].split()]
            out[r["hs6"]] = int(max((float(p[1]) if len(p) > 1 else 1.0, p[0]) for p in parts)[1])
    return out


def covers(name):
    """The divisions of an industry of FIGARO that makes goods, such as `C10-C12` or `B`."""
    if name == "B":
        return range(5, 10)
    ends = [int(p.lstrip("ABCDEFGHIJKLMNOPQRSTU") or 0) for p in name.replace("_", "-").split("-")]
    return range(ends[0], ends[-1] + 1)


def from_abroad(path, countries):
    """Which part of what a country gets from an industry comes from other countries, in the first year of the file."""
    sums = collections.defaultdict(float)
    with gzip.open(path, "rt", encoding="utf-8") as f:
        if next(f).split("\t")[0].strip() != "freq,ind_use,ind_ava,c_dest,unit,c_orig\\TIME_PERIOD":
            sys.exit(f"{path} has another first line than expected")
        for line in f:
            key, value, _ = line.split("\t", 2)
            _, _, industry, to, _, origin = key.split(",")
            number = value.split()[0] if value.strip() else ":"
            if origin != "DOM" and number != ":" and BY_EUROSTAT.get(to) in countries:
                sums[BY_EUROSTAT[to], industry, origin == to] += max(float(number), 0.0)
    out = {}
    for country, industry in {k[:2] for k in sums}:
        home, abroad = sums[country, industry, True], sums[country, industry, False]
        for division in covers(industry) if home + abroad > 0 else []:
            out[country, division] = abroad / (home + abroad)
    return out


# --------------------------------------------------------------------------------------------------------------- duties


def duty_rows(goods, before, now, calm, make, control):
    """One line for each good: its trade before, what would have come without the duty, what came, and what is foretold.

    What would have come without the duty nobody knows. `others`: it would have grown like the sales of the same good by the
    same country to others. `untouched`: like the sales of the goods without a duty. `both`: like the first, times how much
    better or worse the goods without a duty went on this way than to the others."""
    grown_calm, grown_others = (sum(now[w][c] for c in calm) / sum(before[w][c] for c in calm) for w in ("way", "others"))
    rows = []
    for code, duty in goods.items():
        base = before["way"][code]
        if base <= 0 or duty < 0.05:
            continue
        # One buyer more or less can make a small trade many times as large.
        grown = grown_others
        if before["others"][code] > 0:
            grown = min(5.0, max(0.2, now["others"][code] / before["others"][code]))
        without = {"others": grown, "untouched": grown_calm, "both": grown * grown_calm / grown_others}[control]
        industry, share, exponents = make(code)
        rows.append((industry, base, base * without, now["way"][code], duty, share, *exponents))
    names = "industry base without came duty share weakest likely strongest".split()
    return np.array(rows, dtype=[(n, "f8") for n in names])


def lost(r, what_is_left):
    return 1 - (r["without"] * what_is_left).sum() / r["without"].sum()


def judge(r):
    """What came true, of all goods together, by industry and by single good."""
    came = r["came"] / r["without"]
    cases = [left(r["duty"], r["share"], (r[e] - 1) * p) for e, p in zip(("weakest", "likely", "strongest"), PARTS)]
    grid = np.arange(0.02, 1.501, 0.02)
    by_part = [left(r["duty"], r["share"], (r["likely"] - 1) * p) for p in grid]
    whole = left(r["duty"], r["share"], r["likely"] - 1)

    industries = [r["industry"] == i for i in np.unique(r["industry"])]
    industries = [g for g in industries if r["base"][g].sum() > 2e5]
    size = np.array([r["base"][g].sum() for g in industries])
    each = lambda what: np.array([lost(r[g], what[g]) for g in industries])
    real, (least, likely, most) = each(came), (each(c) for c in cases)
    miss = lambda what: float(np.average(abs(each(what) - real), weights=size))
    large = r["base"] > 1e3
    out = {
        "base_bn_usd": r["base"].sum() / 1e6,
        "lost": lost(r, came),
        "least": lost(r, cases[0]),
        "likely": lost(r, cases[1]),
        "most": lost(r, cases[2]),
        "plain_formula": lost(r, (1 + r["duty"]) ** (r["likely"] - 1)),
        "best_part_for_the_total": float(grid[np.argmin([abs(lost(r, b) - lost(r, came)) for b in by_part])]),
        "best_part_by_industry": float(grid[np.argmin([miss(b) for b in by_part])]),
        "miss_by_industry": miss(cases[1]),
        "miss_with_the_whole_exponent": miss(whole),
        "industries": len(industries),
        "industries_inside": int(((real >= least) & (real <= most)).sum()),
        "goods_inside": ((came <= cases[0]) & (came >= cases[2]) & large).sum() / large.sum(),
    }
    columns = zip(industries, size, real, least, likely, most)
    by_industry = [(int(r["industry"][g][0]), s / 1e6, x, a, b, c) for g, s, x, a, b, c in columns]
    return out, by_industry, [(p, lost(r, b), miss(b)) for p in TRIED for b in [left(r["duty"], r["share"], (r["likely"] - 1) * p)]]


def american(year):
    """How many percent the American duties on goods from China were in the mean of a year, by list.

    List 1 since 6 July 2018, list 2 since 23 August 2018, both 25 %. List 3 with 10 % since 24 September 2018 and 25 % since 10
    May 2019. List 4A with 15 % since 1 September 2019 and 7.5 % since 14 February 2020."""
    of = {"1": 25.0, "2": 25.0, "3": 25.0, "4A": 7.5}
    if year == 2019:
        of |= {"3": (129 * 10 + 236 * 25) / 365, "4A": 122 * 15 / 365}
    if year == 2020:
        of |= {"4A": (44 * 15 + 322 * 7.5) / 366}
    return of


# ----------------------------------------------------------------------------------------------------------- ways around


def rules(code, chapter, total, sellers, buyer):
    """By country between the two: rules that only need the trade of the year before."""
    world = total.sum(1)
    tie = np.divide(total[:, buyer], world, out=np.zeros(1000), where=world > 0)
    first = {n: m[sellers].sum(0) for n, m in (("good", code), ("chapter", chapter), ("all goods", total))}
    second = {n: m[:, buyer] for n, m in (("good", code), ("chapter", chapter), ("all goods", total))}
    smaller = {n: np.minimum(first[n], second[n]) for n in first}
    crossed = np.minimum(first["chapter"], second["all goods"])
    out = {f"smaller leg ({n})": b for n, b in smaller.items()}
    out |= {f"smaller leg ({n}) x tie": smaller[n] * tie for n in ("chapter", "all goods")}
    out |= {f"smaller leg ({n}) x root of tie": smaller[n] * np.sqrt(tie) for n in ("chapter", "all goods")}
    out |= {f"first leg ({n}) x tie": first[n] * tie for n in ("chapter", "all goods")}
    out |= {f"second leg ({n})": second[n] for n in second}
    out |= {"smaller of first leg (chapter) and second leg (all goods)": crossed}
    out |= {"smaller of first leg (chapter) and second leg (all goods) x root of tie": crossed * np.sqrt(tie)}
    out |= {"root of first leg (chapter) x second leg (all goods)": np.sqrt(first["chapter"] * second["all goods"])}
    out |= {"tie alone": tie * (total[:, buyer] > 1e3)}
    return out


def ways_around(before, after, sellers, buyer, codes, most=10):
    """Which part of the new trade over third countries went through the first ten of each rule: weighted by the trade, and in
    the mean of the goods. New trade is the smaller growth of the two legs."""
    total, chapters = matrix(before), {}
    free = np.array([n in ISO3 and n not in sellers and n != buyer for n in range(1000)])
    found = collections.defaultdict(list)
    for code in codes:
        a, b = matrix(before, codes=[code]), matrix(after, codes=[code])
        new = np.minimum((b - a)[sellers].sum(0), (b - a)[:, buyer]).clip(0) * free
        if new.sum() <= 0:
            continue
        chapter = code // 10000
        if chapter not in chapters:
            chapters[chapter] = matrix(before, chapter=chapter)
        scores = rules(a, chapters[chapter], total, sellers, buyer) | {"the best that ten countries could do": new}
        for name, score in scores.items():
            first = [n for n in np.argsort(-score * free, kind="stable")[:most] if score[n] * free[n] > 0]
            found[name].append((new[first].sum() / new.sum(), new.sum()))
    size = sum(w for _, w in found["tie alone"])
    return size / 1e6, [(n, sum(x * w for x, w in f) / size, sum(x for x, _ in f) / len(f)) for n, f in found.items()]


# ---------------------------------------------------------------------------------------------------------------- all


def write(out, name, head, rows):
    with open(out / name, "w", newline="", encoding="utf-8") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(head)
        w.writerows([[f"{v:.4g}" if isinstance(v, float) else v for v in row] for row in rows])
    print(f"{name}: {len(rows)} lines", flush=True)


def main(data, out):
    old, new = find(data, "BACI_HS17_V202601.zip"), find(data, "BACI_HS22_V202601.zip")
    reaction, maker = Reaction(find(data, "ProTEE_0_1.csv")), makers()
    lists = collections.defaultdict(dict)
    for r in table(HERE / "docs" / "trade-trial" / "goods.csv"):
        lists[r["measure"]].setdefault(r["group"], []).append((int(r["hs6"]), float(r["duty"] or 0)))
    codes = lambda measure, group: [c for c, _ in lists[measure][group]]
    changed = {int(c) for c in changes("2017", "2022")}  # other goods than before under a code of 2022
    abroad = from_abroad(find(data, "naio_10_fcp_ii4.tsv.gz"), {"USA", *EU28})
    print(f"from abroad: {len(abroad)} numbers", flush=True)

    usa, china, russia = numbers(["USA"]), numbers(["CHN"]), numbers(["RUS"])
    # Whose sales are followed in the case of the metals: of all who paid only China is left out, which had other duties as well.
    payers = {m: [n for n, c in ISO3.items() if c not in (*free, "USA", "CHN")] for m, free in EXEMPT.items()}
    elsewhere = [n for n, c in ISO3.items() if c != "USA"]
    us, eu, metals, kept, members = {}, {}, {}, {}, {}
    for year in range(2017, 2025):
        d = trade(old, year)
        us[year] = {"way": by_code(d, china, usa), "others": by_code(d, china, numbers(RICH))}
        eu[year] = {"way": by_code(d, usa, numbers(EU28)), "others": by_code(d, usa, numbers(OTHERS))}
        metals[year] = {"way": by_code(d, payers["steel"], usa), "others": by_code(d, payers["steel"], elsewhere)}
        for way, buyers in (("way", usa), ("others", elsewhere)):
            of = by_code(d, payers["aluminium"], buyers)
            for c in codes("usa-metals", "aluminium"):
                metals[year][way][c] = of[c]
        if year == 2017:
            all_to_usa = by_code(d, None, usa)
            members = {c: (by_code(d, usa, numbers([c])), by_code(d, None, numbers([c]))) for c in EU28}
        if year in (2017, 2021):
            kept[year] = d
        print(f"{year}: {d['v'].sum() / 1e9:.2f} trillion dollars", flush=True)
        d = None  # before the next one comes

    # The American duties on goods from China. A code belongs to a list if no line of it stands in another.
    hit = {c for group in lists["us-china"] if group != "4B" for c in codes("us-china", group)}
    calm = [c for c in us[2017]["way"] if c not in hit]
    rows = []
    for group in ("1", "2", "3", "4A", "4B", "none"):
        planned = set(codes("us-china", "4B"))
        its = codes("us-china", group) if group != "none" else [c for c in calm if c not in planned]
        base = {w: sum(us[2017][w][c] for c in its) for w in ("way", "others")}
        for y in range(2018, 2025):
            grown = [100 * (sum(us[y][w][c] for c in its) / base[w] - 1) for w in ("way", "others")]
            rows.append((group, len(its), y, base["way"] / 1e6, *grown))
    write(out, "us-china-lists.csv", ["list", "goods", "year", "bn_usd_2017", "to_usa_pct", "to_others_pct"], rows)

    def american_good(code):
        c = f"{code:06d}"
        share = us[2017]["way"][code] / all_to_usa[code] * abroad.get(("USA", maker[c]), 1.0)
        return maker[c], share, reaction.of(c)

    def european_good(code):
        """The program works out each member's market. Here the American part of them is their mean, by what they bought."""
        c = f"{code:06d}"
        ways = [(way[code], every[code], m) for m, (way, every) in members.items() if way[code] > 0]
        share = sum(w * w / a * abroad.get((m, maker[c]), 1.0) for w, a, m in ways) / sum(w for w, _, _ in ways)
        return maker[c], share, reaction.of(c)

    summary, industries, parts = [], [], []
    for year in range(2019, 2025):
        duty = american(year)
        goods = {c: duty[g] / 100 for g in ("1", "2", "3", "4A") for c in codes("us-china", g) if f"{c:06d}" in maker}
        for control in ("others", "untouched", "both"):
            j, by_industry, tried = judge(duty_rows(goods, us[2017], us[year], calm, american_good, control))
            summary.append({"measure": "USA on CHN", "year": year, "without_the_duty": control, **j})
            parts += [("USA on CHN", year, control, j["lost"], *line) for line in tried]
            industries += [(year, *line) for line in by_industry if control == "others"]
    # The European duties on goods from the United States, in force from 22 June 2018 to the end of 2021.
    goods = {c: duty / 100 for c, duty in lists["eu-usa"]["2018"] if f"{c:06d}" in maker}
    calm = [c for c in eu[2017]["way"] if c not in goods]
    for year in range(2019, 2022):
        for control in ("others", "untouched", "both"):
            j, _, tried = judge(duty_rows(goods, eu[2017], eu[year], calm, european_good, control))
            summary.append({"measure": "EU on USA", "year": year, "without_the_duty": control, **j})
            parts += [("EU on USA", year, control, j["lost"], *line) for line in tried]
    # The American duties on steel and aluminium from most countries, since the spring of 2018. All who pay share one market, and
    # China pays too. For the European Union, Japan and the United Kingdom quotas took their place from 2022 on.
    def metal(code):
        c = f"{code:06d}"
        share = (metals[2017]["way"][code] + us[2017]["way"][code]) / all_to_usa[code] * abroad.get(("USA", maker[c]), 1.0)
        return maker[c], share, reaction.of(c)

    goods = {c: duty / 100 for kind in EXEMPT for c, duty in lists["usa-metals"][kind] if f"{c:06d}" in maker}
    calm = [c for c in metals[2017]["way"] if c not in goods]
    for year in range(2019, 2022):
        for control in ("others", "untouched", "both"):
            j, _, tried = judge(duty_rows(goods, metals[2017], metals[year], calm, metal, control))
            summary.append({"measure": "USA on metals", "year": year, "without_the_duty": control, **j})
            parts += [("USA on metals", year, control, j["lost"], *line) for line in tried]
    write(out, "duties.csv", list(summary[0]), [[float(v) if isinstance(v, np.floating) else v for v in s.values()] for s in summary])
    head = ["measure", "year", "without_the_duty", "lost", "part_of_the_exponent", "foretold", "miss_by_industry"]
    write(out, "parts.csv", head, parts)
    head = ["year", "division", "bn_usd_2017", "lost", "least", "likely", "most"]
    write(out, "us-china-industries.csv", head, industries)

    # The bans on trade with Russia: what the same goods were worth in 2021 and afterwards.
    priority = [c for c in codes("to-russia", "high priority") if c not in changed and f"{c:06d}" in maker]
    cars = [c for c in codes("to-russia", "cars") if c not in changed and f"{c:06d}" in maker]
    headings = {"coal": 2701, "crude oil": 2709, "gold": 7108, "spirits": 2208, "crustaceans": 306}
    kinds = {n: (lambda k, h=h: k // 100 == h) for n, h in headings.items()}
    kinds |= {"steel": lambda k: k // 10000 == 72, "wood": lambda k: k // 10000 == 44}
    ways = [("to Russia", f"{len(priority)} high priority goods", numbers(FORBID), russia, lambda k: k in priority)]
    ways += [("to Russia", "all goods", numbers(FORBID), russia, lambda k: True)]
    ways += [("from Russia", n, russia, numbers(FORBID), fits) for n, fits in kinds.items()]
    worth = lambda d, sellers, buyers, fits: sum(v for k, v in by_code(d, sellers, buyers).items() if fits(k))
    before, after, rows = [worth(kept[2021], *w[2:]) for w in ways], None, []
    for year in (2022, 2023, 2024):
        d = trade(new, year)
        if year == 2023:
            after = d
        rows += [(*w[:2], year, b / 1e6, worth(d, *w[2:]) / b) for w, b in zip(ways, before)]
        print(f"{year}, edition of 2022: {d['v'].sum() / 1e9:.2f} trillion dollars", flush=True)
        d = None
    write(out, "russia.csv", ["way", "goods", "year", "bn_usd_2021", "left"], rows)

    top = sorted((c for g in ("1", "2", "3", "4A") for c in codes("us-china", g)), key=lambda c: -us[2017]["way"][c])[:300]
    rows = []
    for case, args in {
        "high priority goods to Russia 2021-2023": (kept[2021], after, numbers(WEST), russia[0], priority),
        "cars to Russia 2021-2023": (kept[2021], after, numbers(WEST), russia[0], cars),
        "300 goods from China to the USA 2017-2021": (kept[2017], kept[2021], china, usa[0], top),
    }.items():
        size, found = ways_around(*args)
        rows += [(case, float(size), rule, float(weighted), float(mean)) for rule, weighted, mean in found]
    write(out, "ways-around.csv", ["case", "new_trade_bn_usd", "rule", "found_of_the_trade", "found_in_the_mean_of_goods"], rows)


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    main(Path(sys.argv[1]), Path(sys.argv[2]) if len(sys.argv) == 3 else HERE / "docs" / "trade-trial")
