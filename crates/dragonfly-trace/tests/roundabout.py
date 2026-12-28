#!/usr/bin/env python3
"""The numbers of docs/roundabout.md, computed a second time.

examples/roundabout.rs writes that page with the detector. This script reads the same stored answers of UN Comtrade, Eurostat
and the ECB, lets second.py judge them, and compares what comes out with every table of the page. It shares no code with the
detector, and needs nothing but Python 3.9.

    python3 crates/dragonfly-trace/tests/roundabout.py FOLDER [PAGE]

FOLDER is the one that the example has filled. PAGE is docs/roundabout.md if it is not named, and its list of answers lies
beside it. The script ends with an error if an answer or a number differs.
"""

import csv
import hashlib
import json
import re
import sqlite3
import sys
from collections import defaultdict
from pathlib import Path
from urllib.parse import parse_qsl, urlsplit

sys.dont_write_bytecode = True
import second  # noqa: E402

ROOT = Path(__file__).resolve().parents[3]
EU = set("AUT BEL BGR CYP CZE DEU DNK ESP EST FIN FRA GRC HRV HUN IRL ITA LTU LUX LVA MLT NLD POL PRT ROU SVK SVN SWE".split())
SELLERS = sorted(EU | {"GBR"})
# Goods cross the borders between these without a declaration.
UNION = {"ARM", "BLR", "KAZ", "KGZ", "RUS"}
CARS, SELLER, BUYER = "870324", "DEU", "RUS"
NEIGHBOURS = ["ARM", "KAZ", "KGZ"]
PARTS = {"870830": "brakes", "840999": "parts of diesel engines"}
# The paper leaves them out where it looks at the parts.
LEFT_OUT = {"AUT", "FRA", "MLT"}
# Consumer prices in the United States from May to December: BLS, CUUR0000SA0.
PRICES = {
    2017: [244.733, 244.955, 244.786, 245.519, 246.819, 246.663, 246.669, 246.524],
    2018: [251.588, 251.989, 252.006, 252.146, 252.439, 252.885, 252.038, 251.233],
    2019: [256.092, 256.143, 256.571, 256.558, 256.759, 257.346, 257.208, 256.974],
    2020: [256.394, 257.797, 259.101, 259.918, 260.28, 260.388, 260.229, 260.474],
    2021: [269.195, 271.696, 273.003, 273.567, 274.31, 276.589, 277.948, 278.802],
    2022: [292.296, 296.311, 296.276, 296.171, 296.808, 298.012, 297.711, 296.797],
}
BASELINE_OF_CARS, FIRST_AFTER, JUDGED_OF_CARS = "2021-03", "2022-04", ("2022-05", "2022-12")


def index(month):
    year, m = month.split("-")
    return int(year) * 12 + int(m) - 1


def months(first, last):
    return [f"{i // 12}-{i % 12 + 1:02}" for i in range(index(first), index(last) + 1)]


def plus(month, n):
    return months(month, month)[0] if n == 0 else f"{(index(month) + n) // 12}-{(index(month) + n) % 12 + 1:02}"


class Trade:
    """What the stored answers say, in dollars and kilograms. A month that a country has not published is None."""

    def __init__(self, folder, listed):
        self.folder, self.failures = Path(folder), []
        self.db = sqlite3.connect(f"file:{self.folder / 'state.sqlite'}?mode=ro", uri=True)
        with open(ROOT / "data/crosswalks/countries.csv", encoding="utf-8") as f:
            rows = list(csv.DictReader(f))
        self.name = {r["iso3"]: r["name"] for r in rows}
        self.iso2 = {r["iso2"]: r["iso3"] for r in rows} | {"XS": "SRB", "XM": "MNE", "XP": "PSE", "TP": "TLS"}
        self.number = {int(n): r["iso3"] for r in rows for n in (r["m49"], r["comtrade"]) if n not in ("", "0")}
        self.eurostat, self.un, self.asked, self.yearly, self.margins = {}, {}, defaultdict(list), {}, {}
        self.asked_for_all, self.shown, self.left = set(), set(), defaultdict(float)
        self.delivered, self.published, self.rate = set(), set(), {}
        answers = [(kind, sha, url, self.bytes(url)) for sha, kind, _, url in listed]
        for kind, sha, url, data in answers:
            if hashlib.sha256(records(data) if kind == "records" else data).hexdigest() != sha:
                self.failures.append(f"another hash than in the list: {url}")
        for wanted in (self.rates, self.releases, self.comtrade, self.comext):
            for _, _, url, data in answers:
                wanted(url, data)

    def bytes(self, url):
        row = self.db.execute("select sha256 from document where url = ? order by id desc limit 1", (url,)).fetchone()
        if not row:
            sys.exit(f"the folder has no answer to {url}")
        return (self.folder / "documents" / row[0][:2] / row[0][2:]).read_bytes()

    def rates(self, url, data):
        if "ecb.europa.eu" in url:
            for r in csv.DictReader(data.decode().splitlines()):
                self.rate[r["TIME_PERIOD"]] = float(r["OBS_VALUE"])

    def releases(self, url, data):
        if "/getDA/" in url:
            for r in json.loads(data)["data"]:
                self.published.add((self.number.get(r["reporterCode"]), f"{r['period'] // 100}-{r['period'] % 100:02}"))

    def comtrade(self, url, data):
        if "/preview/" not in url:
            return
        q, rows = dict(parse_qsl(urlsplit(url).query)), json.loads(data)["data"]
        if len(rows) >= 500:
            self.failures.append(f"an answer was cut: {url}")
        listed = lambda key: {int(n) for n in q[key].split(",")} if key in q else None
        when = q["period"] if len(q["period"]) == 4 else f"{q['period'][:4]}-{q['period'][4:]}"
        self.asked[q["cmdCode"], when].append((q["flowCode"].split(","), listed("reporterCode"), listed("partnerCode")))
        for r in rows:
            if (r["partner2Code"], r["customsCode"], r["motCode"]) != (0, "C00", 0) or r["cmdCode"] != q["cmdCode"]:
                continue
            reporter = self.number.get(r["reporterCode"])
            if r["partnerCode"] == 0:
                cif, fob = r["cifvalue"], r["fobvalue"]
                if r["flowCode"] == "M" and cif and fob and fob < cif:
                    self.margins.setdefault(q["cmdCode"], {})[reporter] = cif / fob - 1
                continue
            key = (q["cmdCode"], when, r["flowCode"], reporter, self.number.get(r["partnerCode"]))
            kg = None if r["isNetWgtEstimated"] else r["netWgt"]
            (self.yearly if len(when) == 4 else self.un)[key] = (r["primaryValue"], kg)

    def comext(self, url, data):
        if "DS-045409" not in url:
            return
        query = parse_qsl(urlsplit(url).query)
        goods = [value for name, value in query if name == "product"]
        good, asked = goods[0], dict(query)
        if "reporter" in asked and "partner" not in asked:
            self.asked_for_all.add((good, self.iso2[asked["reporter"]]))
        d, amounts = json.loads(data), defaultdict(dict)
        codes = []
        for dimension in d["id"]:
            at = d["dimension"][dimension]["category"]["index"]
            codes.append(sorted(at, key=at.get) if isinstance(at, dict) else at)
        for place, value in d["value"].items():
            place, here = int(place), {}
            for dimension, size, code in reversed(list(zip(d["id"], d["size"], codes))):
                place, i = divmod(place, size)
                here[dimension] = code[i]
            reporter, partner = self.iso2.get(here["reporter"]), here["partner"]
            if good == "TOTAL":
                self.delivered.add((reporter, partner[:3], here["time"]))
            elif len(goods) == 2:
                # What is left of a heading and of its chapter: goods that the member does not name.
                if len(partner) == 2:
                    self.left[good[:4], reporter, self.iso2.get(partner), here["time"]] += value
            else:
                self.shown.add((good, reporter, here["time"]))
                if reporter and partner in self.iso2:
                    amounts[good, here["time"], "X", reporter, self.iso2[partner]][here["indicators"]] = value
        for key, of in amounts.items():
            if key[1] in self.rate:
                weight = of.get("QUANTITY_IN_100KG")
                self.eurostat[key] = (of.get("VALUE_IN_EUROS", 0) * self.rate[key[1]], None if weight is None else weight * 100)

    def month(self, good, flow, reporter, partner, month, publisher="Eurostat"):
        """Dollars and kilograms, or None for what is not known. Only members of the EU report to Eurostat."""
        cells = self.eurostat if reporter in EU and publisher == "Eurostat" else self.un
        if cells is self.eurostat:
            there = (reporter, "INT" if partner in EU else "EXT", month) in self.delivered
            if (good, reporter) in self.asked_for_all and (good, reporter, month) not in self.shown:
                # Shown with nobody: it may be a secret, if anything went to this partner of which nobody says what it was.
                there = there and sum(self.left[good[:4], reporter, p, month] for p in (partner, None)) < 1000
        else:
            codes = lambda iso3: {n for n, c in self.number.items() if c == iso3}
            there = (reporter, month) in self.published and any(
                flow in flows and (r is None or r & codes(reporter)) and (p is None or p & codes(partner))
                for flows, r, p in self.asked[good, month]
            )
        return cells.get((good, month, flow, reporter, partner), (0, 0)) if there else (None, None)

    def usd(self, good, flow, reporter, partner, of, publisher="Eurostat"):
        return [self.month(good, flow, reporter, partner, m, publisher)[0] for m in of]

    def kg(self, good, flow, reporter, partner, of):
        return [self.month(good, flow, reporter, partner, m)[1] for m in of]

    def sum(self, good, flow, reporters, partners, of):
        each = [v for r in reporters for p in partners for v in self.usd(good, flow, r, p, of)]
        return None if None in each else sum(each)


def records(data):
    """The array under `data` as it was sent. Around it UN Comtrade writes how long it has looked."""
    text = data.decode()
    start = re.search(r'"data":\s*', text).end()
    return text[start : json.JSONDecoder().raw_decode(text, start)[1]].encode()


def mean(values):
    known = [v for v in values if v is not None]
    return sum(known) / len(known) if known else None


def search(t, first, last, good=CARS, seller=SELLER):
    """All third countries, judged from the first to the last month: what second.py has to say about each that stands out."""
    before, now = months(BASELINE_OF_CARS, plus(BASELINE_OF_CARS, 11)), months(first, last)
    of = lambda flow, a, b, what=t.usd, **more: [what(good, flow, a, b, when, **more) for when in (before, now)]
    partners = {p for g, m, f, r, p in t.eurostat if (g, f, r) == (good, "X", seller) and m in before + now}
    ways = {p: of("X", seller, p) for p in partners - {seller, BUYER}}
    ways = {p: w for p, w in ways.items() if any(w[0]) or any(w[1])}
    sums = [sum(mean(w[i]) for w in ways.values()) for i in (0, 1)]
    found = {}
    for country, way in ways.items():
        onward = of("X", country, BUYER, publisher="UN Comtrade")
        case = {
            "gap": index(first) - index(before[-1]) - 1,
            "direct": of("X", seller, BUYER),
            "first": way,
            "kg": of("X", seller, country, t.kg),
            "estimated": False,
            "second": onward,
            "others": [second.F(sums[i] - mean(way[i])) for i in (0, 1)],
        }
        says = second.surge(case)
        if not says:
            continue
        if {country, BUYER} <= UNION and says["checks"]["second_leg"] is False:
            says["checks"]["second_leg"] = None
            says["strength"] = "weak" if False in says["checks"].values() else "moderate"
        known = second.compare(*onward, second.after(len(now), case["gap"])) is not None
        found[country] = {**says, "way": way, "onward": onward if known else None}
    return ways, found


ORDER = ["weak", "moderate", "strong"]


def seen_since(t, country, strength):
    """Back from the last month as long as the country is found with at least this strength."""
    first, last = JUDGED_OF_CARS
    since = None
    for month in reversed(months(FIRST_AFTER, last)):
        start = max(FIRST_AFTER, plus(month, index(first) - index(last)))
        says = search(t, start, month)[1].get(country)
        if not says or ORDER.index(says["strength"]) < ORDER.index(strength):
            break
        since = month
    return since


def gaps(t, good, first, last):
    """Every pair that can be compared, and what second.py says about its gap."""
    now, before = months(first, last), months(plus(first, -12), plus(first, -1))
    out = {}
    for seller in SELLERS:
        for buyer in ("ARM", "KGZ"):
            margins = sorted(m for m in t.margins.get(good, {}).values() if m < 1)
            at = lambda share: margins[int((len(margins) - 1) * share + 0.5)]
            low, middle, high = (at(0.1), at(0.5), at(0.9)) if len(margins) >= 8 else (0, 0.06, 0.21)
            middle = t.margins.get(good, {}).get(buyer, middle)
            says = second.gap({
                "freight": [min(low, middle), middle, max(high, middle)],
                "sent": [t.usd(good, "X", seller, buyer, of) for of in (before, now)],
                "arrived": [t.usd(good, "M", buyer, seller, of) for of in (before, now)],
                "sent_kg": t.kg(good, "X", seller, buyer, now),
                "arrived_kg": t.kg(good, "M", buyer, seller, now),
            })
            if says:
                both = zip(t.usd(good, "X", seller, buyer, now), t.usd(good, "M", buyer, seller, now))
                out[seller, buyer] = {**says, "sent": float(sum(s for s, a in both if None not in (s, a)))}
    return out


def by_chance(name, **wanted):
    """The row of a table of false alarms."""
    with open(ROOT / f"crates/dragonfly-trace/src/{name}.csv", encoding="utf-8") as f:
        return next({k: float(v) for k, v in r.items()} for r in csv.DictReader(f) if all(int(r[k]) == v for k, v in wanted.items()))


def chance_of_search(ways):
    """How many countries stand out and how many pass the first leg where nothing has happened, in a search like this one."""
    first, last = map(index, JUDGED_OF_CARS)
    row = by_chance("chance", gap=first - index(BASELINE_OF_CARS) - 12, months=last - first + 1)
    old = sum(1 for w in ways.values() if any(w[0]))
    of = lambda what: old * row[what] / row["tested"] + (len(ways) - old) * row[f"new_{what}"] / row["new_tested"]
    return of("flagged"), of("passed")


class Page:
    """The tables and sentences of the page, and whether they say what comes out here."""

    def __init__(self, text, failures):
        self.text, self.compared, self.failures = text, 0, failures
        self.tables = []
        for block in re.findall(r"(?:^\|.*\n)+", text + "\n", re.M):
            lines = [[c.strip() for c in line.strip("|").split(" | ")] for line in block.strip().split("\n")]
            self.tables.append((lines[0], lines[2:]))

    def table(self, *head):
        return [rows for names, rows in self.tables if names[: len(head)] == list(head)]

    def same(self, what, text, value):
        """A rounded number of the page against an exact one."""
        self.compared += 1
        if isinstance(value, (str, int)) or value is None:
            good = text == ("not known" if value is None else str(value))
        else:
            m = re.fullmatch(r"(-?\d+(?:\.(\d+))?) ?(billion USD|million USD|thousand USD|USD|%|)", text)
            scale = {"billion USD": 1e9, "million USD": 1e6, "thousand USD": 1e3, "%": 0.01}.get(m[3], 1) if m else 0
            good = m and abs(float(m[1]) * scale - value) <= 0.500001 * 10 ** -len(m[2] or "") * scale
        if not good:
            self.failures.append(f"{what}: the page says {text}, and {value} comes out")

    def sentence(self, pattern, *values):
        found = re.search(pattern, self.text)
        if not found:
            self.compared += 1
            self.failures.append(f"the page does not say: {pattern}")
            return
        for text, value in zip(found.groups(), values):
            self.same(pattern, text, value)


def check_cars(t, page):
    ways, found = search(t, *JUDGED_OF_CARS)
    direct = search_direct(t)
    page.sentence(r"sold such cars for (.*?) a month to Russia\. From .*? it was (.*?) a month", *direct)
    passed = [t.name[c] for c, says in found.items() if says["strength"] != "weak"]
    page.sentence(r"\n(\d+) of (\d+) third countries got a strong or moderate alert", len(passed), len(ways))
    named = re.search(r"got a strong or moderate alert: (.*?)\. ", page.text)
    page.same("the countries of the first sentence", str(sorted(re.split(", | and ", named[1]))), str(sorted(passed)))
    old = [w for w in ways.values() if any(w[0])]
    page.sentence(r"\n(\d+) countries were put to the test, and (\d+) more", len(old), len(ways) - len(old))
    page.sentence(r"a search like this one flags (.*?) countries in the mean, and (.*?) of them pass", *chance_of_search(ways))
    rows = {row[0]: row for row in page.table("Country", "Alert")[0]}
    page.same("the countries that stand out", ", ".join(sorted(rows)), ", ".join(sorted(t.name[c] for c in found)))
    for country, says in found.items():
        row, name = rows.get(t.name[country]), t.name[country]
        if not row:
            continue
        page.same(name, row[1], says["strength"])
        for text, value in zip(row[2].split(" to "), says["way"]):
            page.same(f"{name}, first leg", text, mean(value))
        page.same(f"{name}, deviations", row[3], says["z"])
        if says["onward"] is None:
            page.same(f"{name}, second leg", row[4], None)
        else:
            for text, value in zip(row[4].split(" to "), says["onward"]):
                page.same(f"{name}, second leg", text, float(mean(value)))
        page.same(f"{name}, share", row[5], says["ratio"][1])
        page.same(f"{name}, since", row[6], seen_since(t, country, says["strength"]))
    of = lambda i, *strengths: min(1.0, sum(s["ratio"][i] for s in found.values() if s["strength"] in strengths))
    page.sentence(
        r"make up for (.*?) of what Germany no longer sold to Russia\. The range goes from (.*?), which .*? to (.*?), if",
        of(1, "strong", "moderate"), of(0, "strong"), of(2, *ORDER),
    )  # fmt: skip
    hidden = {c: 3 * second.root(second.statistics.variance(map(second.F, w[0]))) for c, w in ways.items() if c not in found}
    most = sorted(hidden, key=hidden.get, reverse=True)[:3]
    page.sentence(
        r"a rise is not seen: (.*?) up to (.*?), (.*?) up to (.*?) and (.*?) up to (.*?) a month\. The direct trade had lost (.*?)\.\n",
        *(x for c in most for x in (t.name[c], hidden[c])), direct[0] - direct[1],
    )  # fmt: skip


def search_direct(t):
    of = (months(BASELINE_OF_CARS, plus(BASELINE_OF_CARS, 11)), months(*JUDGED_OF_CARS))
    return [float(mean(t.usd(CARS, "X", SELLER, BUYER, m))) for m in of]


def before_and_now(t, good, sellers, buyers):
    """What was sold from May to December in the mean of 2017 to 2021, in dollars of 2022, and in 2022."""
    in_year = lambda year: t.sum(good, "X", sellers, buyers, months(f"{year}-05", f"{year}-12"))
    return sum(in_year(y) * sum(PRICES[2022]) / sum(PRICES[y]) for y in range(2017, 2022)) / 5, in_year(2022)


def check_beside(t, page):
    rows = [row[3] for row in page.table("", "Paper")[0]]
    (near, near_now), (russia, russia_now) = (before_and_now(t, CARS, SELLERS, to) for to in (NEIGHBOURS, [BUYER]))
    here = [near_now, near, russia - russia_now, (near_now - near) / (russia - russia_now)]
    compared = [s for s in SELLERS if s not in LEFT_OUT]
    for good in PARTS:
        for year in (2021, 2022):
            of = months(f"{year}-03", f"{year}-12")
            arrived = t.sum(good, "M", ["ARM", "KGZ"], compared, of)
            here.append(arrived / t.sum(good, "X", compared, ["ARM", "KGZ"], of))
    page.same("rows beside the paper", str(len(rows)), len(here))
    for i, (text, value) in enumerate(zip(rows, here)):
        page.same(f"beside the paper, row {i + 1}", text, value)


def check_parts(t, page):
    tables = page.table("From", "To", "Alert")
    for good, rows in zip(PARTS, tables):
        now, earlier = gaps(t, good, "2022-03", "2022-12"), gaps(t, good, "2021-03", "2021-12")
        of = lambda all_, least: [p for p, s in all_.items() if s["flagged"] and ORDER.index(s["strength"]) >= least]
        page.sentence(
            rf"\n{good} .*?: (\d+) pairs of countries could be compared\. In (\d+) of them .*? and (\d+) pass every check .*? "
            r"In the same months of the year before it was (\d+) of (\d+), and (\d+) passed",
            len(now), len(of(now, 0)), len(of(now, 1)), len(of(earlier, 0)), len(earlier), len(of(earlier, 1)),
        )  # fmt: skip
        chance = by_chance("chance_gaps", months=10)
        page.sentence(
            rf"\n{good} .*? at dates where nothing is known to have happened, it would be (.*?) and (.*?)\. In",
            *(chance[what] / chance["pairs"] * len(now) for what in ("flagged", "moderate")),
        )
        listed = {(row[0], row[1]): row for row in rows}
        passed = {(t.name[a], t.name[b]): now[a, b] for a, b in of(now, 1)}
        page.same(f"{good}, pairs", str(sorted(listed)), str(sorted(passed)))
        for pair in listed.keys() & passed.keys():
            row, says = listed[pair], passed[pair]
            page.same(f"{good} {pair}", row[2], says["strength"])
            low, middle, high = says["gap"]
            values = [says["sent"], middle, min(low, high), max(low, high)]
            for text, value in zip([row[3], row[4], *row[5].split(" to ")], values):
                page.same(f"{good} {pair}, gap", text, value)
            still = says["z"] is None and says["checks"]["unusual"]
            page.same(f"{good} {pair}, deviations", row[6], "the same all year before" if still else says["z"])


def check_further(t, page):
    """Six goods, of which only the first leg is judged, for the member of the EU whose sales to Russia fell the most."""
    rows, all_three, any_of_them, elsewhere, all_passed, chance = page.table("Good")[0], 0, 0, 0, 0, 0
    before, now = months(BASELINE_OF_CARS, plus(BASELINE_OF_CARS, 11)), months(*JUDGED_OF_CARS)
    for row in rows:
        good = row[0][:6]
        (near, near_now), (russia, russia_now) = (before_and_now(t, good, EU, to) for to in (NEIGHBOURS, [BUYER]))
        less = russia - russia_now
        page.same(f"{good}, share", row[2], (near_now - near) / less if less > 0 else None)
        sold = {s: [float(mean(t.usd(good, "X", s, BUYER, of))) for of in (before, now)] for s in EU}
        seller = min(sold, key=lambda s: sold[s][1] - sold[s][0])
        page.same(f"{good}, seller", row[3], t.name[seller])
        for text, value in zip(row[4].split(" to "), sold[seller]):
            page.same(f"{good}, sales to Russia", text, value)
        ways, found = search(t, *JUDGED_OF_CARS, good, seller)
        chance += chance_of_search(ways)[1]
        first_leg = lambda says: [passed for name, passed in says["checks"].items() if name != "second_leg"]
        passed = [c for c, says in found.items() if False not in first_leg(says)]
        passed.sort(key=lambda c: mean(found[c]["way"][0]) - mean(found[c]["way"][1]))
        named = [] if row[5] == "nobody" else re.split(", | and ", row[5])
        page.same(f"{good}, who passed", str(named), str([t.name[c] for c in passed]))
        rise_of = lambda s: sum(float(mean(t.usd(good, "X", s, n, now)) - mean(t.usd(good, "X", s, n, before))) for n in NEIGHBOURS)
        most = max(EU, key=rise_of)
        page.same(f"{good}, the largest rise", row[6], f"from {t.name[most]}")
        elsewhere += most != seller
        all_passed += len(passed)
        all_three += set(NEIGHBOURS) <= set(passed)
        any_of_them += bool(set(NEIGHBOURS) & set(passed))
    page.sentence(r"all three among them in (\d+) of (\d+) goods, and at least one of them in (\d+)", all_three, len(rows), any_of_them)
    page.sentence(
        r"In all these searches together (\d+) countries passed\. Where nothing has happened, it would be (.*?)\. The",
        all_passed, chance,
    )  # fmt: skip
    page.sentence(r"In (\d+) goods the largest rise to the three came from another one", elsewhere)


def check_years(t, page):
    rows, years = page.table("Sold these cars to Russia")[0], ("2021", "2022", "2023")
    for row in rows:
        iso3 = next(c for c, name in t.name.items() if name == row[0])
        for year, text in zip(years, row[1:]):
            value = t.yearly.get((CARS, year, "X", iso3, BUYER))
            page.same(f"{row[0]} in {year}", text, value and float(value[0]))
        judged = months(*JUDGED_OF_CARS)
        has = iso3 in EU or 2 * sum((iso3, m) in t.published for m in judged) >= len(judged)
        page.same(f"{row[0]} publishes months", row[4], "yes" if has else "no")
    sold = {k[3]: v[0] for k, v in t.yearly.items() if k[1] == "2023" and k[3]}
    listed = {row[0] for row in rows}
    left = max((v for c, v in sold.items() if t.name[c] not in listed), default=0)
    least = min(sold.get(c, 0) for c in sold if t.name[c] in listed)
    page.same("the largest sellers of the last year are listed", str(left <= least), "True")


def main():
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    path = Path(sys.argv[2]) if len(sys.argv) == 3 else ROOT / "docs/roundabout.md"
    with open(path.with_suffix(".csv"), encoding="utf-8") as f:
        listed = list(csv.reader(f))[1:]
    t = Trade(sys.argv[1], listed)
    page = Page(path.read_text(encoding="utf-8"), t.failures)
    page.sentence(r"\. (\d+) answers were used", len({url for *_, url in listed}))
    for check in (check_cars, check_beside, check_parts, check_further, check_years):
        check(t, page)
    for line in page.failures:
        print(line)
    print(f"{len(listed)} answers have the listed hash" if not page.failures else f"{len(page.failures)} failures")
    print(f"{page.compared} numbers compared, {len(page.failures)} differ")
    sys.exit(1 if page.failures else 0)


if __name__ == "__main__":
    main()
