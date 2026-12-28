#!/usr/bin/env python3
"""Write data/crosswalks/hs6.csv and hs6-editions.csv from Eurostat's files about the Combined Nomenclature.

  scripts/gen-hs-crosswalks.py FOLDER            write the two files
  scripts/gen-hs-crosswalks.py FOLDER --check    exit 1 when they are out of date

FOLDER holds CN.txt, CN8-PRED-SUCC.txt, CN8-CPA21.txt and CN8-BEC5.txt as they come from
https://ec.europa.eu/eurostat/api/dissemination/files/?dir=comext/COMEXT_METADATA/CLASSIFICATIONS_AND_RELATIONS

The first six digits of a code of the Combined Nomenclature are the code of the Harmonized System, and every code of the
Harmonized System is in it. So what these files say about the eight digits holds for the six: which codes an edition
has, what became of each, which industry makes the goods and who uses them. It fails if any code is left without one of
these answers.
"""

import sys
from collections import Counter, defaultdict
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "data" / "crosswalks"
# The first and the last day of each edition. The last one goes on, but from 2026 the industries are those of NACE Rev. 2.1,
# and the input-output tables have those of NACE Rev. 2.
EDITIONS = {
    2007: ((2007, 1, 1), (2011, 12, 31)),
    2012: ((2012, 1, 1), (2016, 12, 31)),
    2017: ((2017, 1, 1), (2021, 12, 31)),
    2022: ((2022, 1, 1), (2025, 12, 31)),
}
# How many subheadings the World Customs Organization counts in each: a check from outside of these files.
SUBHEADINGS = {2007: 5052, 2012: 5205, 2017: 5387, 2022: 5612}
# The third digit of BEC Rev. 5: intermediate use, investment, consumption. Some goods can be two of them, or it is not
# said ("X"): then they count for each in equal parts.
USES = {"1": "i", "2": "c", "3": "f", "4": "if", "5": "ic", "6": "cf", "X": "icf"}


def rows(folder, name):
    for line in (folder / name).read_text(encoding="utf-8", errors="replace").splitlines():
        yield [cell.strip().strip('"') for cell in line.split("\t")]


def day(text):
    d, m, y = text.split("/")
    return int(y), int(m), int(d)


def goods(code):
    """An ordinary good: eight digits, and not one of the chapters that every country fills by itself."""
    return len(code) == 8 and code.isdigit() and code[:2] not in ("00", "77", "98", "99")


class Nomenclature:
    def __init__(self, folder):
        self.valid = defaultdict(list)
        for code, start, end, *_ in rows(folder, "CN.txt"):
            if goods(code):
                self.valid[code].append((day(start), day(end)))
        self.next = defaultdict(set)
        for code, _, end, _, successor, start, _ in rows(folder, "CN8-PRED-SUCC.txt"):
            if goods(code) and goods(successor):
                self.next[code, day(end)].add((successor, day(start)))
        self.industry = self.links(folder, "CN8-CPA21.txt", lambda c: c if len(c) == 2 else None)
        self.use = self.links(folder, "CN8-BEC5.txt", lambda c: USES[c[2]] if len(c) == 6 else None)

    def links(self, folder, name, what):
        found = defaultdict(list)
        for code, other, start, end in rows(folder, name):
            if goods(code) and what(other):
                found[code].append((what(other), day(start), day(end)))
        return found

    def codes(self, edition):
        """All codes of eight digits that were in force at some time of the edition."""
        first, last = EDITIONS[edition]
        return sorted(c for c, spans in self.valid.items() if any(a <= last and first <= b for a, b in spans))

    def become(self, code, start, to):
        """The codes in force on the day `to` that hold what `code`, in force on the day `start`, held."""
        span = next((s for s in self.valid[code] if s[0] <= start <= s[1]), None)
        if span is None:
            sys.exit(f"{code} is not in force on {start}")
        if span[1] >= to:
            return {code}
        successors = self.next.get((code, span[1]))
        if not successors:
            sys.exit(f"{code} ends on {span[1]}, and nothing says what became of it")
        return set().union(*(self.become(c, first, to) for c, first in successors))

    def moves(self, a, b):
        """{code of edition a: codes of edition b}, in six digits."""
        start, to = EDITIONS[a][0], EDITIONS[b][0]
        found = defaultdict(set)
        for code in self.codes(a):
            if any(s <= start <= e for s, e in self.valid[code]):
                found[code[:6]] |= {c[:6] for c in self.become(code, start, to)}
        return found

    def count(self, links, codes, edition, name):
        """How many codes of eight digits stand for each answer. A code with several answers counts for each in part."""
        first, last = EDITIONS[edition]
        total = Counter()
        for code in codes:
            answers = {w for w, s, e in links.get(code, []) if s <= last and first <= e}
            if not answers:
                return None
            for answer in answers:
                parts = [answer] if name == "industry" else list(answer)
                for part in parts:
                    total[part] += 1 / len(answers) / len(parts)
        return total


def number(x):
    return f"{x:.4f}".rstrip("0").rstrip(".")


def shares(count, keys):
    return " ".join(f"{k}:{number(count[k])}" for k in keys if count[k]) if len(count) > 1 else next(iter(count))


def lists(cn):
    """hs6.csv: one line for a code and the editions in which the answers are the same."""
    lines = defaultdict(list)
    for edition in EDITIONS:
        by_six = defaultdict(list)
        for code in cn.codes(edition):
            by_six[code[:6]].append(code)
        if len(by_six) != SUBHEADINGS[edition]:
            sys.exit(f"HS{edition}: {len(by_six)} codes and not {SUBHEADINGS[edition]}")
        for six, eights in by_six.items():
            industry = cn.count(cn.industry, eights, edition, "industry")
            use = cn.count(cn.use, eights, edition, "use")
            if industry is None:
                sys.exit(f"HS{edition}: {six} has no industry")
            lines[six].append((edition, shares(industry, sorted(industry)), shares(use, "icf") if use else ""))
    out = ["hs6,first,last,industry,use"]
    without_use = Counter()
    for six in sorted(lines):
        # What an edition does not say about the use, the next one that has the same code says.
        filled, later = [], ""
        for edition, industry, use in reversed(lines[six]):
            later = use or later
            filled.insert(0, (edition, industry, later))
            without_use[edition] += not later
        start = 0
        for i in range(1, len(filled) + 1):
            years = list(EDITIONS)
            goes_on = (
                i < len(filled)
                and filled[i][1:] == filled[start][1:]
                and years.index(filled[i][0]) == years.index(filled[i - 1][0]) + 1
            )
            if not goes_on:
                out.append(f"{six},{filled[start][0]},{filled[i - 1][0]},{filled[start][1]},{filled[start][2]}")
                start = i
    return out, without_use


def editions(cn):
    """hs6-editions.csv: every code that does not hold exactly the same goods in both editions."""
    out = ["from,code,to,becomes"]
    said = []
    years = list(EDITIONS)
    for i, a in enumerate(years):
        for b in years[i + 1 :]:
            moves = cn.moves(a, b)
            back = defaultdict(set)
            for code, new in moves.items():
                for c in new:
                    back[c].add(code)
            if len(moves) != SUBHEADINGS[a] or len(back) != SUBHEADINGS[b]:
                sys.exit(f"HS{a} to HS{b}: {len(moves)} codes lead to {len(back)}")
            changed = [c for c in sorted(moves) if moves[c] != {c} or back[c] != {c}]
            out += [f"{a},{c},{b},{' '.join(sorted(moves[c]))}" for c in changed]
            said.append(f"HS{a} to HS{b}: {len(moves) - len(changed)} of {len(moves)} codes are the same")
    return out, said


def main():
    args = [a for a in sys.argv[1:] if a != "--check"]
    if len(args) != 1:
        sys.exit(__doc__)
    cn = Nomenclature(Path(args[0]))
    hs6, without_use = lists(cn)
    moved, said = editions(cn)
    stale = False
    for name, lines in (("hs6.csv", hs6), ("hs6-editions.csv", moved)):
        text = "\n".join(lines) + "\n"
        path = OUT / name
        if "--check" in sys.argv:
            same = path.is_file() and path.read_text() == text
            stale |= not same
            print(f"{name}: {'up to date' if same else 'out of date'}")
        else:
            path.write_text(text)
            print(f"{name}: {len(lines) - 1} lines, {len(text)} bytes")
    print("\n".join(said))
    print("codes for which nothing says who uses them:", dict(without_use))
    sys.exit(1 if stale else 0)


if __name__ == "__main__":
    main()
