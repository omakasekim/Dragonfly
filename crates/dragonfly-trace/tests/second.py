#!/usr/bin/env python3
"""Makes up trade, and works out by its own means what the detector has to say about it.

It was written from docs/trade.md and shares nothing with the program: exact fractions, the statistics module of Python, and
square roots only at the end. `python3 second.py` writes second.json, `python3 second.py --check` says whether it is still
what comes out. Python 3.9 or later, nothing else.
"""

import json
import pathlib
import random
import statistics
import sys
from fractions import Fraction as F

BEFORE = [(2023, m) for m in range(1, 13)]


def after(k, gap):
    return [(2024 + (gap + i) // 12, (gap + i) % 12 + 1) for i in range(k)]


def name(month):
    return "%d-%02d" % month


def root(x):
    return float(x) ** 0.5


def compare(b, j, months):
    """Two lists with None for a month that nobody knows. None if too little is known."""
    kb = [(m, F(v)) for m, v in zip(BEFORE, b) if v is not None]
    kj = [(m, F(v)) for m, v in zip(months, j) if v is not None]
    if len(kb) < 9 or not kj or 2 * len(kj) < len(j):
        return None
    vb, vj = [v for _, v in kb], [v for _, v in kj]
    same = [[v for m, v in kb if m[1] == month[1]] for month, _ in kj]
    return {
        "before": statistics.mean(vb),
        "after": statistics.mean(vj),
        "variance": statistics.variance(vb),
        "error2": statistics.variance(vb) / len(vb)
        + (statistics.variance(vj) if len(vj) > 1 else statistics.variance(vb)) / len(vj),
        "highest": max(vb),
        "season": statistics.mean([s[0] for s in same]) if all(same) else None,
        "judged": vj,
    }


def above(difference, variance, times):
    """Whether a difference is more than so many standard deviations; without any deviation, whether there is one."""
    return difference > 0 and difference * difference > times * times * variance


def surge(case):
    months = after(len(case["direct"][1]), case["gap"])
    direct, first, second = (compare(*case[k], months) for k in ("direct", "first", "second"))
    weight = None if case["estimated"] else compare(*case["kg"], months)
    drop, rise = direct["before"] - direct["after"], first["after"] - first["before"]
    some = [v for v in first["judged"] if v > 0]
    new = first["highest"] == 0 and 3 * len(some) >= 2 * len(first["judged"]) and rise >= drop / 100
    if drop <= 0 or not (new or (first["highest"] > 0 and above(rise, first["variance"], 3))):
        return None
    usual = F(1645, 1000)
    checks = {
        "direct_drop": above(drop, direct["error2"], usual),
        "lasting": 3 * len([v for v in first["judged"] if v > first["highest"]]) >= 2 * len(first["judged"])
        if len(first["judged"]) >= 3
        else None,
        "season": None if first["season"] is None else above(first["after"] - first["season"], first["variance"], 3),
        "weight": None if weight is None else above(weight["after"] - weight["before"], weight["variance"], 3),
        "size": rise >= drop / 100,
        "second_leg": None
        if second is None
        else above(second["after"] - second["before"], second["variance"], 2)
        and second["after"] - second["before"] >= rise / 10,
    }
    was, now = case["others"]
    grown = F(now, was) if was else None
    checks["other_countries"] = (
        None if grown is None else above(first["after"] - grown * first["before"], grown**2 * first["variance"], 3)
    )
    if False in checks.values():
        strength = "weak"
    else:
        strength = "moderate" if checks["second_leg"] is None else "strong"
    # What came back, over what was lost, never outside of 0 to 1.
    share = lambda part, whole: min(1.0, max(0.0, part / whole)) if whole > 0 else 1.0
    slack = lambda c: 1.645 * root(c["error2"])
    onward = None if second is None else max(F(0), second["after"] - second["before"])
    low = 0.0
    if second is not None:
        low = min(max(0.0, float(rise) - slack(first)), max(0.0, float(second["after"] - second["before"]) - slack(second)))
    central = share(float(rise if onward is None else min(rise, onward)), float(drop))
    low = share(low, float(drop) + slack(direct))
    high = share(float(rise) + slack(first), float(drop) - slack(direct))
    return {
        "z": None if first["variance"] == 0 else float(rise) / root(first["variance"]),
        "ratio": [min(low, central), central, max(high, central)],
        "checks": checks,
        "strength": strength,
    }


def gap(case):
    both = [
        (s, a, sk, ak)
        for s, a, sk, ak in zip(case["sent"][1], case["arrived"][1], case["sent_kg"], case["arrived_kg"])
    ]
    n = len(both)
    known = [i for i, (s, a, _, _) in enumerate(both) if s is not None and a is not None]
    margins = [F(m) for m in case["freight"]]
    difference = lambda s, a: [F(s) - F(a) / (1 + m) for m in margins]
    sent, arrived = sum(both[i][0] for i in known), sum(both[i][1] for i in known)
    if not known or sent + arrived == 0:
        return None
    whole = difference(sent, arrived)
    side = 1 if whole[1] >= 0 else -1
    outside = lambda s, a: all(d * side > 0 for d in difference(s, a))
    run = longest = 0
    for i in range(n):
        run = run + 1 if i in known and outside(both[i][0], both[i][1]) else 0
        longest = max(longest, run)
    lag = None
    if len(known) >= 5:
        lag = all(
            outside(sum(both[i][0] for i in known[: len(known) - l]), sum(both[i][1] for i in known[l:])) for l in (0, 1, 2)
        )
    part = lambda s, a: F(0) if max(s, a) == 0 else (F(s) - F(a)) / max(F(s), F(a))
    size = part(sent, F(arrived) / (1 + margins[1]))
    weight = None
    if all(both[i][2] is not None and both[i][3] is not None for i in known):
        weight = part(sum(both[i][2] for i in known), sum(both[i][3] for i in known))
    relative = lambda pairs: [
        (F(s) - F(a) / (1 + margins[1])) / (F(s) + F(a) / (1 + margins[1]))
        for s, a in pairs
        if s is not None and a is not None and s + a > 0
    ]
    before = relative(zip(case["sent"][0], case["arrived"][0]))
    now = relative((both[i][0], both[i][1]) for i in known)
    z = unusual = None
    if len(before) >= 6:
        moved, variance = statistics.mean(now) - statistics.mean(before), statistics.variance(before)
        z = float(moved) / root(variance) if variance > 0 else None
        unusual = above(moved * side, variance, 3)
    large = min(abs(d) for d in (whole[0], whole[2])) >= 1000 * len(known)
    flagged = longest >= 3 and outside(sent, arrived) and large
    checks = {
        "lasting": longest >= 3,
        "travel_time": lag,
        "size": size * side >= F(1, 10) and large,
        "weight": None if weight is None else weight * side >= F(1, 10),
        "unusual": unusual,
    }
    strength = "weak" if False in checks.values() else "moderate" if None in checks.values() else "strong"
    return {
        "gap": [float(d) for d in whole],
        "run": longest,
        "size": float(size),
        "weight": None if weight is None else float(weight),
        "z": z,
        "flagged": flagged,
        "checks": checks,
        "strength": strength,
    }


def made_up():
    r = random.Random(854231)
    # Values are whole numbers, as in customs, and lumpy.
    lumpy = lambda level, n, some=1.0: [int(level * r.lognormvariate(0, 0.4)) if r.random() < some else 0 for _ in range(n)]
    holes = lambda v, share: [None if r.random() < share else x for x in v]
    surges, gaps = [], []
    while len(surges) < 240:
        k, distance = r.choice([1, 2, 3, 4, 6, 6, 9, 12]), r.choice([0, 0, 0, 1, 5])
        level, there = 10 ** r.uniform(3, 7), 10 ** r.uniform(2, 6)
        moved = level * r.choice([0.002, 0.02, 0.1, 0.3, 0.8])
        often = r.choice([1.0, 1.0, 0.7, 0.3, 0.0])
        hole = r.choice([0, 0, 0, 0.1, 0.2])
        first = [lumpy(there, 12, often), [int(x + moved * r.uniform(0.6, 1.4)) for x in lumpy(there, k, often)]]
        if r.random() < 0.15:
            # A single large delivery.
            first[1] = lumpy(there, k, often)
            first[1][r.randrange(k)] += int(moved * k * 2)
        if r.random() < 0.15:
            # Every year at this time.
            for _, m in after(k, distance):
                first[0][m - 1] += int(moved * r.uniform(0.5, 1))
        price = r.uniform(1, 90)
        kg = [[int(x / price / r.uniform(0.9, 1.1)) for x in part] for part in first]
        if r.random() < 0.15:
            # Only dearer, not more.
            kg[1] = [int(r.choice(kg[0])) for _ in range(k)]
        second = [lumpy(there / 2, 12, often), [int(x + moved * r.uniform(0.5, 1.2)) for x in lumpy(there / 2, k, often)]]
        if r.random() < 0.05:
            first[0] = [first[0][0]] * 12
        if r.random() < 0.2:
            second[1] = lumpy(there / 2, k, often)
        if r.random() < 0.2:
            second = [[None] * 12, [None] * k]
        case = {
            "gap": distance,
            "direct": [holes(lumpy(level, 12), hole), holes(lumpy(level * r.choice([0.05, 0.4, 0.9]), k), hole)],
            "first": [holes(first[0], hole), holes(first[1], hole)],
            "kg": kg,
            "estimated": r.random() < 0.1,
            "second": second,
            "others": [int(level), int(level * r.uniform(0.5, 3))] if r.random() < 0.9 else [0, 5],
        }
        kg[0], kg[1] = ([None if v is None else w for v, w in zip(*p)] for p in ((case["first"][0], kg[0]), (case["first"][1], kg[1])))
        months = after(k, distance)
        if compare(*case["direct"], months) is None or compare(*case["first"], months) is None:
            continue
        surges.append({**case, "expected": surge(case)})
    while len(gaps) < 120:
        k, level, hole = r.choice([1, 3, 6, 6, 12]), 10 ** r.uniform(3, 7), r.choice([0, 0, 0.15])
        usual, now = r.choice([1.0, 1.05, 0.7]), r.choice([1.0, 1.05, 0.7, 0.3, 0.0, 1.6])
        sent = [lumpy(level, 12), lumpy(level, k)]
        noise = r.choice([0.05, 0.05, 0.05, 0])
        arrived = [[int(x * f * r.uniform(1 - noise, 1 + noise)) for x in part] for part, f in zip(sent, (usual, now))]
        case = {
            "freight": r.choice([["0", "3/50", "21/100"], ["1/100", "1/25", "2/25"]]),
            "sent": [holes(p, hole) for p in sent],
            "arrived": [holes(p, hole) for p in arrived],
            "sent_kg": [x // 20 for x in sent[1]],
            "arrived_kg": holes([x // 20 for x in arrived[1]], r.choice([0, 0, 0.1])),
        }
        gaps.append({**case, "expected": gap(case)})
    for case in surges:
        case["months"] = [name(m) for m in after(len(case["direct"][1]), case.pop("gap"))]
    return {"about": "Made up by second.py, with what has to come out.", "surges": surges, "gaps": gaps}


def main():
    file = pathlib.Path(__file__).with_name("second.json")
    text = json.dumps(made_up(), separators=(",", ":")).replace('},{"', '},\n{"') + "\n"
    if "--check" in sys.argv:
        sys.exit(0 if file.read_text() == text else "second.json is not what second.py writes")
    file.write_text(text)


if __name__ == "__main__":
    main()
