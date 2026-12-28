# Crosswalks

One name for the same thing, whatever a source calls it. These tables are compiled into the program.

## countries.csv

One line for each of the 249 countries and territories of ISO 3166-1, and Kosovo.

| Column | What it is | Where it comes from |
|---|---|---|
| `iso3`, `iso2` | The codes of ISO 3166-1. `XKX` and `XK` for Kosovo are not part of the standard, but usual | ISO 3166-1 |
| `m49` | The number in the list M49 of the United Nations. For Taiwan, which M49 does not have, the number of ISO 3166-1 | UN Statistics Division |
| `comtrade` | The number with which UN Comtrade publishes the country as a reporter. Not always the one of M49 | the reference list `Reporters.json` of UN Comtrade |
| `cameo` | The code in the events of GDELT. Empty: there is none | the CAMEO country codes |
| `eurostat` | The code of Eurostat | Eurostat |
| `figaro` | 1 if Eurostat's FIGARO tables have it as a country of its own | the data set `naio_10_fcp_ii4` |
| `icio` | 1 if the OECD's inter-country tables have it as a country of its own | the edition of 2025 |
| `name` | A short English name | |

Taiwan is not in the statistics of the United Nations under its name: UN Comtrade publishes it as 490, "Other Asia, nes".

## comtrade-areas.csv

The numbers of UN Comtrade that are no country of today: the world, groups, areas "not elsewhere specified", bunkers, and
countries that have ended.
