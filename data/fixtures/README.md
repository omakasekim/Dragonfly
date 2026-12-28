# Made-up data

Everything in this folder is invented. The places exist, the trade and the measures do not: Tokelau makes no chips. They were
chosen because nobody can take the numbers for real ones, and because the statistics have a code for each of them.

## `world/`: the whole story once

Five economies with two industries, `C24` (metals) and `C26` (electronics):

| | | |
|---|---|---|
| `TKL` | Tokelau | makes chips |
| `USA` | United States | puts a tariff of 25 percent on them |
| `NIU` | Niue | the way around |
| `NFK` | Norfolk Island | digs and melts the metal for all; the last three months of its trade are not reported yet |
| `SPM` | Saint Pierre and Miquelon | looks on; the last two months are not reported yet |

What happens, and where it can be seen:

1. **The measure.** From 2025-07-01 the United States take a duty of 25 percent on the chips 854231 and 854232 from Tokelau.
   The notice is in `sense/`. The events are written by the program itself, `made_up.rs` in `dragonfly-sense`.
2. **What the tables say.** In the year before, the two goods were worth 360 million euros. With elasticities of -4 and -2 the
   duty takes away 75 million of that most likely, 52 million at least and 179 million at most. With Tokelau loses whoever
   delivers to it, Norfolk Island most of all. And whoever builds something of the chips pays more or has fewer.
3. **What the trade shows.** 854231 falls from 25 to 10 million dollars a month. Niue buys 6 million more in Tokelau and, from
   the month after, sells 6 million more to the United States: 2/5 of the drop goes around. Its customs reports only 3/8 of
   what Tokelau says it has sent there. Of 854232 nothing goes around, and there must be no alarm. All of it is lumpy, as
   trade is, and in some months Norfolk Island sells nothing at all.
4. **Back to the tables.** Both goods together have lost 19.5 million dollars a month, and 6 million came back: 4/13 is absorbed,
   and 9/13 of the predicted loss is left.

| File | Form |
|---|---|
| `figaro.tsv` | as Eurostat gives out FIGARO, `naio_10_fcp_ii4` |
| `oecd.csv`, `oecd-5x5.csv` | as the OECD gives out its inter-country tables; the second with one industry for each country |
| `elasticities.csv` | as CEPII gives out ProTEE |
| `baci.zip` | as CEPII gives out BACI: the trade of 2024, with a third good on which there is no tariff |
| `ecb.zip` | as the European Central Bank gives out its reference rates: a euro is always 1.25 dollars |
| `trade.csv` | what each side reports, month by month, July 2023 to June 2026 |
| `expected.json` | what has to come out: exact fractions, and 30 digits where powers are in it |

In `expected.json` the part `story` is this whole story, from the customs statistics to the industries, in three cases and both
directions. The parts before it (`goods`, `orders`, `extraction`, `five_by_five`) take a round loss of 219.9168 million euros
instead, for the tests of the tables alone.

`make.py` writes all of them and works out `expected.json` with fractions, by means that have nothing in common with the
program. `python3 make.py --check` says whether the files are still what it writes. In the program, `dragonfly_core::world`
answers from these files as the real servers would.

## `sense/`: lists and a notice

They have the form of the real files, and a handful of entries that nobody can take for real ones: a chip works on an atoll, a
keeper of a lighthouse called Madeupov, a ship called Paper Canoe.

| File | Form |
|---|---|
| `sdn.csv`, `alt.csv`, `add.csv`, `sdn_comments.csv` | the American list as CSV: entries, other names, addresses, and the ends of remarks that are too long for a row |
| `sdn.xml`, `consolidated.xml` | the American lists as XML |
| `eu.xml` | the list of the European Union, with a name in Cyrillic letters |
| `uk.xml` | the list of the United Kingdom |
| `notice.xml`, `notice.json` | the measure on the chips from Tokelau, as the Federal Register gives out its texts, and what it says about them |
