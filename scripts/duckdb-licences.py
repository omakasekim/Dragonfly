#!/usr/bin/env python3
"""Write licences/DuckDB.txt: the licences of DuckDB and of everything that its static library brings along.

  scripts/duckdb-licences.py

The library that scripts/duckdb.sh fetches comes without them. They are taken from the source of the same release on
github.com/duckdb, one file after the other. Run it once after a change of the version in scripts/duckdb.sh;
scripts/gen-notices.py then puts the text into THIRD-PARTY-NOTICES.txt.
"""

import json
import re
import sys
import time
import urllib.request
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
OUT = REPO / "licences" / "DuckDB.txt"
VERSION = re.search(r"^version=(\S+)", (REPO / "scripts" / "duckdb.sh").read_text(encoding="utf-8"), re.M)[1]
# Its own, those of the code that it has taken in, and those of two ways to compress numbers.
WANTED = re.compile(r"^(LICENSE|third_party/.*/(LICENSE|NOTICES)|src/include/duckdb/storage/compression/.*/LICENSE)$")
# Used by its tests, or by programs that are not in the library.
NOT_LINKED = re.compile(r"^third_party/(catch|imdb|httplib)/")


def get(url):
    request = urllib.request.Request(url, headers={"User-Agent": "dragonfly"})
    with urllib.request.urlopen(request, timeout=60) as answer:
        return answer.read()


def main():
    if len(sys.argv) != 1:
        sys.exit(__doc__)
    tree = json.loads(get(f"https://api.github.com/repos/duckdb/duckdb/git/trees/v{VERSION}?recursive=1"))
    if tree["truncated"]:
        sys.exit("GitHub has not listed all files")
    paths = sorted(f["path"] for f in tree["tree"] if WANTED.match(f["path"]) and not NOT_LINKED.match(f["path"]))
    folders = {f["path"].split("/")[1] for f in tree["tree"] if f["type"] == "tree" and f["path"].count("/") == 1
               and f["path"].startswith("third_party/")}
    without = folders - {p.split("/")[1] for p in paths if p.startswith("third_party/")} - {"catch", "imdb", "httplib"}
    if without:
        sys.exit(f"no licence file for: {', '.join(sorted(without))}")
    by_text = {}
    for path in paths:
        time.sleep(1)
        raw = get(f"https://raw.githubusercontent.com/duckdb/duckdb/v{VERSION}/{path}").decode("utf-8")
        text = "\n".join(line.rstrip() for line in raw.splitlines()).strip("\n")
        name = path.rsplit("/", 1)[0] if "/" in path else "DuckDB"
        by_text.setdefault(text, []).append(name.replace("third_party/", "").split("/algorithm")[0].split("/")[-1])
    rule = "-" * 78
    out = [f"DuckDB {VERSION} (https://duckdb.org), linked as the static library of the official release, and the code in it."]
    for text, names in sorted(by_text.items(), key=lambda x: (x[1][0] != "DuckDB", x[1][0].lower())):
        out += ["", rule, ", ".join(names), rule, "", text]
    OUT.parent.mkdir(exist_ok=True)
    OUT.write_text("\n".join(out) + "\n", encoding="utf-8")
    print(f"{OUT.relative_to(REPO)}: {len(paths)} files, {len(by_text)} texts")


if __name__ == "__main__":
    main()
