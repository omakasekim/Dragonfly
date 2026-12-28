# Crosswalks

One name for the same thing, whatever a source calls it. All but `comtrade-areas.csv` are compiled into the program.

They hold codes, and nothing of the data that go by them. The first two are made of numbers and letters that everybody needs to
read a source at all; the names and descriptions in them are ours. The two about goods are derived from files of Eurostat, whose
licence allows that if the source is named.

## countries.csv

One line for each of the 249 countries and territories of ISO 3166-1, and Kosovo.

| Column | What it is | Where it comes from |
|---|---|---|
| `iso3`, `iso2` | The codes of ISO 3166-1. `XKX` and `XK` for Kosovo are not part of the standard, but usual | ISO 3166-1 |
| `m49` | The number in the list M49 of the United Nations. For Taiwan, which M49 does not have, the number of ISO 3166-1 | UN Statistics Division |
| `comtrade` | The number with which UN Comtrade publishes the country as a reporter. Not always the one of M49 | the reference list `Reporters.json` of UN Comtrade |
| `cameo` | The code in the events of GDELT. Empty: there is none | the CAMEO manual 1.1b3; `SSD`, which is younger, stands in the files of GDELT |
| `eurostat` | The code of Eurostat | Eurostat |
| `figaro` | 1 if Eurostat's FIGARO tables have it as a country of its own | the data set `naio_10_fcp_ii4` |
| `icio` | 1 if the OECD's inter-country tables have it as a country of its own: 83 in the edition of 2026. The one of 2025 did not have `KEN`, `MUS` and `ZMB` | the OECD's description of the TiVA database 2026, which is made from these tables |
| `name` | A short English name | |

The CAMEO codes were compared with 4.5 million events of GDELT 2 (days of 2018 and 2025). Every code that occurs and is not in
the table is a group of countries: `EUR`, `AFR`, `WST`, `SEA`, `NMR`, `SAS`, `WAF`, `MEA`, `SAF`, `ASA`, `PGS`, `CRB`, `EAF`,
`CAS`, `SCN`, `LAM`, `SAM`. Romania never occurs with its code `ROM`: GDELT leaves the country code of its actors empty, and
their actor code begins with `ROU`. Bosnia and Herzegovina, Montenegro and Slovenia do not occur as actors at all.

`scripts/check-countries.py` compares the table with the lists of all these sources: every code of every list is in it, or is
named as one that is no country.

Taiwan is not in the statistics of the United Nations under its name: UN Comtrade publishes it as 490, "Other Asia, nes".

## comtrade-areas.csv

The numbers of UN Comtrade that are no country of today: the world, groups, places that a reporter does not name, supplies for
ships, countries that have ended, and second numbers of countries that have another one in `countries.csv`. The program does not
need them; `scripts/check-countries.py` does, to find a number that nobody knows. The descriptions are in our own words, because
[the terms](https://uncomtrade.org/docs/policy-on-comtrade-data-use/) of UN Comtrade do not clearly allow passing on more than
the numbers.

## hs6.csv

The goods of the Harmonized System in the editions of 2007, 2012, 2017 and 2022: every code of each of them, 5052, 5205,
5387 and 5612. A line holds for all editions from `first` to `last`.

| Column | What it is |
|---|---|
| `hs6` | The code of six digits |
| `first`, `last` | The first and the last edition in which it exists and the rest of the line holds |
| `industry` | The division that makes the goods, in the two digits that ISIC Rev. 4, NACE Rev. 2 and CPA 2.1 have in common. Where there are several, the number of codes of eight digits for each: `28:3 29:5` |
| `use` | Who uses the goods: `i` firms that use them up, `c` investment, `f` households; with the same kind of numbers. Empty for some codes that ended before 2012 |

About 40 codes of an edition are made by more than one industry of the input-output tables. Their parts count codes, not
trade: nothing in the source says how much of a code goes where.

## hs6-editions.csv

What became of a code. A line says that the goods of `code` in the edition `from` have the codes `becomes` in the edition
`to`. A code that is in the edition and has no line holds the same goods in both.

Both files are made by `scripts/gen-hs-crosswalks.py` from `CN.txt`, `CN8-PRED-SUCC.txt`, `CN8-CPA21.txt` and
`CN8-BEC5.txt`, which Eurostat publishes about the Combined Nomenclature, the European customs nomenclature of eight
digits whose first six are the Harmonized System
([folder](https://ec.europa.eu/eurostat/api/dissemination/files/?dir=comext/COMEXT_METADATA/CLASSIFICATIONS_AND_RELATIONS),
the files of 1 December 2026 and 20 November 2025). Source: Eurostat, © European Union,
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Its notice says: "Reuse of statistical data, metadata,
publications, and other dissemination tools published on this website for commercial or non-commercial purposes is
authorised provided the source is acknowledged." The two files are derived from Eurostat's, shortened to six digits;
Eurostat is not responsible for them.
