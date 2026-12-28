#!/usr/bin/env python3
"""Compare data/crosswalks/countries.csv and comtrade-areas.csv with the lists of the sources themselves.

  scripts/check-countries.py FOLDER

FOLDER holds, as they come from their publishers (whatever is missing is not checked, and that is said):

  m49.html                 https://unstats.un.org/unsd/methodology/m49/
  comtrade-reporters.json  https://comtradeapi.un.org/files/v1/app/reference/Reporters.json
  comtrade-partners.json   https://comtradeapi.un.org/files/v1/app/reference/partnerAreas.json
  tiva.xlsx                https://webfs-sti.oecd.org/files/STI-PIE/TIVA/2026/TiVA_2026_structure_coverage.xlsx
  cameo.pdf                https://parusanalytics.com/eventdata/cameo.dir/CAMEO.Manual.1.1b3.pdf
  figaro.tsv.gz            https://ec.europa.eu/eurostat/api/dissemination/sdmx/2.1/data/NAIO_10_FCP_II4/?format=TSV&compressed=true

Every code of every one of these lists has to be in the tables, or named here as one that is no country. Exit 1 if not.
"""

import csv
import gzip
import html
import json
import re
import sys
import zipfile
import zlib
from pathlib import Path

TABLES = Path(__file__).resolve().parent.parent / "data" / "crosswalks"
# UN Comtrade gives these countries more than one number. Under the one that is not in the table nothing is reported today:
# Switzerland, France, Norway and the United States report together with a neighbour or their overseas areas.
AGAIN = {"CHE": 756, "FRA": 250, "NOR": 578, "USA": 840, "TWN": 158}
# Codes of the CAMEO manual that are three capital letters and no country: peoples, religions, groups, and states that ended.
NOT_A_COUNTRY = set(
    "ABN ANT ARB ATH BAH BED BUD CHR CKM CON CRO FRY GYP HAU HIN HUT IBO IJW JAN JEW JUD KRH KUR MAN MOS OGO PAG PAL REL "
    "SCG SER SIK SNL TAM TAO TRG TRK TUT UIG YRB ZRO GOV MIL OPP REB".split()
)
# In the files of GDELT, though not in the manual, which is older than the country.
ONLY_IN_GDELT = {"SSD"}

rows = list(csv.DictReader((TABLES / "countries.csv").open(encoding="utf-8")))
areas = {int(r["comtrade"]): r for r in csv.DictReader((TABLES / "comtrade-areas.csv").open(encoding="utf-8"))}
by = {r["iso3"]: r for r in rows}
problems = []


def same(what, have, want):
    for code in sorted(want - have, key=str):
        problems.append(f"{what}: {code} is in the source and not in the table")
    for code in sorted(have - want, key=str):
        problems.append(f"{what}: {code} is in the table and not in the source")


def m49(path):
    page = path.read_text(encoding="utf-8")
    cells = re.findall(r"<td>([^<]*)</td>\s*<td[^>]*>(\d{3})</td>\s*<td[^>]*>([A-Z]{3})</td>", page)
    same("M49", {(r["iso3"], r["m49"]) for r in rows} - {("TWN", "158"), ("XKX", "")}, {(a, n) for _, n, a in cells})


def comtrade(*paths):
    seen = {}
    for path in paths:
        for x in json.loads(path.read_text(encoding="utf-8-sig"))["results"]:
            low = {k.lower(): v for k, v in x.items()}
            code = low.get("reportercode", low.get("partnercode"))
            iso2 = (low.get("reportercodeisoalpha2") or low.get("partnercodeisoalpha2") or "").strip()
            iso3 = (low.get("reportercodeisoalpha3") or low.get("partnercodeisoalpha3") or "").strip()
            seen[code] = (iso2, iso3, bool(low.get("entryexpireddate")), bool(low.get("isgroup")))
    table = {int(r["comtrade"]) for r in rows if r["comtrade"]}
    same("UN Comtrade", table | set(areas), set(seen))
    for code in table & set(areas):
        problems.append(f"UN Comtrade: {code} is in both tables")
    for code, (iso2, iso3, ended, group) in seen.items():
        if ended or group or iso3 not in by or code == AGAIN.get(iso3):
            continue
        if by[iso3]["comtrade"] != str(code) or by[iso3]["iso2"] != iso2:
            problems.append(f"UN Comtrade: {code} is {iso3} {iso2}, the table has {by[iso3]['comtrade']} {by[iso3]['iso2']}")


def oecd(path):
    with zipfile.ZipFile(path) as z:
        texts = [
            html.unescape("".join(re.findall(r"<t[^>]*>(.*?)</t>", s, re.S)))
            for s in re.findall(r"<si>(.*?)</si>", z.read("xl/sharedStrings.xml").decode(), re.S)
        ]
        names = re.findall(r'<sheet [^>]*name="([^"]+)"', z.read("xl/workbook.xml").decode())
        sheet = z.read(f"xl/worksheets/sheet{names.index('Areas-Zones') + 1}.xml").decode()
    # The code stands beside its running number, in two pairs of columns.
    codes = set()
    for row in re.findall(r"<row [^>]*>(.*?)</row>", sheet, re.S):
        cells = {}
        for column, kind, inner in re.findall(r'<c r="([A-Z]+)\d+"([^>]*?)(?:/>|>(.*?)</c>)', row, re.S):
            value = re.search(r"<v>(.*?)</v>", inner or "", re.S)
            if value:
                cells[column] = texts[int(value.group(1))] if 't="s"' in kind else value.group(1)
        found = list(cells.values())
        codes |= {b for a, b in zip(found, found[1:]) if a.isdigit() and re.fullmatch(r"[A-Z]{3}", b)}
    # The rest of the world comes in thirteen regions: WXD, and twelve with an underscore, such as S8_O.
    same("OECD", {r["iso3"] for r in rows if r["icio"] == "1"} | {"WXD"}, codes)


def cameo(path):
    pieces = []
    for m in re.finditer(rb"stream\r?\n(.*?)endstream", path.read_bytes(), re.S):
        try:
            page = zlib.decompress(m.group(1))
        except zlib.error:
            continue
        for shown in re.finditer(rb"\[(.*?)\]\s*TJ|\((.*?)\)\s*Tj", page, re.S):
            if shown.group(1) is None:
                pieces.append(shown.group(2))
            else:
                parts = re.finditer(rb"\(((?:\\.|[^\\)])*)\)", shown.group(1))
                pieces.append(b"".join(p.group(1) for p in parts))
    words = [p.decode("latin1").strip() for p in pieces if p.strip()]
    # In its lists a code stands after or before a name.
    codes = {w for w in words if re.fullmatch(r"[A-Z]{3}", w)}
    table = {r["cameo"] for r in rows if r["cameo"]}
    same("CAMEO", table - ONLY_IN_GDELT, {c for c in codes - NOT_A_COUNTRY if c in table or c in by})


def figaro(path):
    here, there = set(), set()
    with gzip.open(path, "rt", encoding="utf-8") as f:
        next(f)
        for line in f:
            cells = line.split("\t", 1)[0].split(",")
            here.add(cells[3])
            there.add(cells[5])
    same("FIGARO, buyers", {r["eurostat"] for r in rows if r["figaro"] == "1"}, here - {"WRL_REST"})
    same("FIGARO, sellers", {r["eurostat"] for r in rows if r["figaro"] == "1"}, there - {"WRL_REST", "DOM"})


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    folder = Path(sys.argv[1])
    checks = [
        (m49, ["m49.html"]),
        (comtrade, ["comtrade-reporters.json", "comtrade-partners.json"]),
        (oecd, ["tiva.xlsx"]),
        (cameo, ["cameo.pdf"]),
        (figaro, ["figaro.tsv.gz"]),
    ]
    for check, names in checks:
        paths = [folder / n for n in names]
        if all(p.is_file() for p in paths):
            before = len(problems)
            check(*paths)
            print(f"{check.__name__}: {'as in the source' if len(problems) == before else 'differs'}")
        else:
            print(f"{check.__name__}: not checked, {' or '.join(names)} is missing")
    for p in problems:
        print(p)
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
