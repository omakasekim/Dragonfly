# From a shock to its damage

This is stage 2, the crate `dragonfly-model`: a country puts a duty on something, forbids it or closes a way, and the question
is who sells less, who misses an input, and how much. Everything below is computed by code from stored documents. No language
model has a part in it.

1. [The table](#the-table): who delivers what to whom, for the whole world.
2. [From a measure to lost trade](#from-a-measure-to-lost-trade): what a duty, a ban or a closed strait does to the trade in
   each good.
3. [From lost trade into the table](#from-lost-trade-into-the-table).
4. [Through the table](#through-the-table): how the loss goes on from industry to industry.
5. [The report](#the-report), and what each of its numbers means.
6. [What it cannot do](#what-it-cannot-do).
7. [How it was checked](#how-it-was-checked), and how you can check it.
8. [Sources](#sources) and what you may do with them.

Every result is a range: at least, most likely, at most. What nobody knows is *unknown*, never 0.

## The table

An input-output table has a row and a column for every industry of every country. The cell `Z[i][j]` is what industry `i` sold
to industry `j` in a year, to be used up there. Beside it stand the final uses `F`: what households and governments consumed,
what was invested, and what went into stocks. Below it stand the primary inputs: wages, profits, taxes, transport margins. A
row added up is the output `x` of an industry.

### FIGARO, the default

Eurostat publishes the FIGARO tables industry by industry, for every year from 2010 on: 49 countries and the rest of the world
with 64 industries each, so 3,200 rows, in million euros. `dragonfly sync` loads the data set `naio_10_fcp_ii4` with the years
from 2022 on as one file of about 75 MB, after asking Eurostat with one small question whether it has changed since the last
time. The server does not continue a broken download, so that begins again.

Things that one has to know about these files, and that the reader takes care of:

- `EL` is Greece and `UK` is the United Kingdom. `WRL_REST` is the rest of the world, called `ROW` here. `DOM` stands beside
  the primary inputs, which have no country of origin.
- Stocks can be negative: more came out of the warehouses than went in. Such a cell is no delivery, and a shock leaves it
  alone.
- Some industries make nothing: 65 of the 3,200 in 2023, 50 of them the embassies and international organisations of each
  economy. They need nothing and lose nothing.
- Some pay more for their inputs than they earn (8 in 2023, such as research in Brazil). The checks name them.
- A cell without a value is not a 0. A file with a gap is refused.

### The OECD's tables, from your own file

The Inter-Country Input-Output tables of the OECD have more countries. Their page refuses automatic readers, and Dragonfly
respects that: you download the file yourself and give it to the program. **The reader is not tried on a real file.** It was
written from the OECD's description of the editions of 2025 and 2026 and from the reader of the open source project
[pymrio](https://github.com/IndEcol/pymrio), and tested with made-up files of that form. What it does not know it refuses, and
the checks below hold for these tables as well. The split parts of China and Mexico are put together again.

### Solving it

`A = Z / x` is what an industry buys for one unit of its output, and

```text
L = (1 - A)^-1 = 1 + A + A A + A A A + ...
```

is what has to be made anywhere so that one more unit can be delivered at the end. `L` is computed once for each table, by
elimination with pivots, and kept in a file of 170 MB with a checksum over all of it. Reading and solving a year takes 4
seconds on an Apple M4 and 1.2 GB of memory. The elimination is written so that it does the same sequence of plain additions
and multiplications on every computer, whatever its processor could do at once: the same table gives the same `L`, bit for
bit.

### A table that fails a check is refused

Every table is checked when it is solved, not only in tests:

| Check | Limit | FIGARO 2023 |
| --- | --- | --- |
| Every industry sells for as much as it pays | 1e-6 (OECD: 1e-3) of its output | 4.5e-13 |
| `(1 - A) L` is 1 on the diagonal and 0 elsewhere | 1e-9 | 3.2e-15 |
| `L f` gives back the output that was published | 1e-9 | 5.2e-13 |
| `v' L = 1`: with these wages and profits every price is 1 | as far as the published rows allow, and 1e-9 | 4.5e-13 |
| No number in `L` is negative: nobody needs less than nothing | -1e-12 | 0 |
| The sum `1 + A + A A + ...` gives the same `L` | 1e-7, within 1,000 rounds | 6.5e-11 after 49 |
| Condition: by how much an error in the table can grow in the result | 1,000,000 | 9.4 |

### Beside Eurostat's own results

Eurostat works out an indicator from the same tables: the value that each industry of a country adds to what other countries
finally use (`naio_10_fgdf`). The same sum with this `L` gives

| | here | Eurostat | difference |
| --- | --- | --- | --- |
| Germany 2023 | 1,042,572.7 million EUR | 1,042,364.0 | +0.020 % |
| France 2023 | 552,953.8 | 552,899.7 | +0.010 % |
| Poland 2023 | 248,367.9 | 248,361.9 | +0.002 % |
| Germany 2024 | 1,035,964.3 | 1,035,896.8 | +0.007 % |

The totals agree. The single cells, 3,136 for each country, agree less well: of those above 100 million EUR half are within
0.5 %, nine in ten within about 2 % for Germany and France and 13 % for Poland, and a few are far off, such as German business
services for Switzerland. The totals for an industry agree there, but not how they are split between the countries.

That is no fault of this program. A second one, which reads Eurostat's file itself and shares no code with it, comes to the same
totals and to the same odd cells. The largest: German advertising and market research (M73) adds 1,590.6 million EUR to what
Switzerland finally uses here, and 352.1 at Eurostat. Table and indicator are of the same edition, of 20 July 2026, and leaving
out the changes of inventories, or only the negative ones, makes it worse for every country. So the indicator is split between
the countries by something that the published table does not show, and we do not know by what.

## From a measure to lost trade

### The goods

A measure names goods by their codes in the Harmonized System, six digits. These codes change every five years, so they are
first turned into the edition of the trade data, by a table made from Eurostat's own
([crosswalks](../data/crosswalks/README.md)). If a code of the trade data also holds goods that the measure does not name,
only a part of its trade is hit, and nobody knows which: at least nothing, at most all, most likely the number of the named
codes among all of them. The report says for which codes that is so.

There is one large case. BACI puts all oil products of heading 2710 under the number 271000. Their parts in the exports of the
world in 2023 are known from UN Comtrade: light oils such as petrol 46 %, others such as diesel 53 %, with biodiesel 1 %,
waste next to nothing. Exporters whose first two had less than 90 % made 3 % of the trade. So whoever names the first two hits
between 90 and 100 %.

A measure that names only some of the national lines of eight or ten digits below a code is counted as if it hit all of them.

### The trade

How much of each good went from whom to whom comes from CEPII's BACI, in the year that is nearest to that of the table. BACI
has made one number out of the reports of the two countries. That is right for this purpose, and wrong for finding gaps
between the two reports, for which stage 3 has [its own sources](trade.md).

### A duty is not a change of demand

A duty of 25 % does not mean that a quarter less is bought. How much less depends on the good, on who else sells it, and on
time. The plain formula of a trade elasticity `e` is

```text
change = base flow x ((1 + t)^e - 1)
```

Three things are wrong with using it here as it stands:

1. The elasticity of ProTEE speaks of the value with the duty in it. The table has what the seller gets, without it. For that
   the exponent is `e - 1`. The number in the file is `1 - sigma`; the paper estimates `-sigma`.
2. It holds for a small seller, on whose goods nobody else depends. If half of a market has to pay, or all of it, the buyers
   have less to turn to, and each seller loses less.
3. It describes the long run. In reality far less was lost: see [the trial](trade-trial/README.md).

So a duty is worked out like this. The buyers of a kind of goods spend the same amount on it as before. What each country
sells is another variety to them. If the prices of some become `q` times as high, what is left of the trade of one of them,
without the duty, is

```text
             q^x
  ------------------------          q = (1 + duties that come) / (1 + duties that go)
  1 - W + sum of w q^(x+1)          W = sum of all w
```

`w` is the part of the market of each country whose duties change: its part in the imports of the good (BACI), times the part
of imports in all that the country gets from this industry (the table). For a small `w` this is the plain formula with `x`. If
all sellers have to pay, only the duty itself is lost to them, because the buyers have nobody else and spend the same.

All duties of all shocks that hit the same good in the same country are put on one market. A duty of the European Union is one
on each of its members' markets, and a duty on goods from the Union hits all members at once, each of which then loses less
than if it were alone. Several duties on the same goods add up, as they do at the customs: 25 % and 10 % are 35 %.

The exponent `x`:

| case | `x` | why |
| --- | --- | --- |
| least | `(e - 1) / 10` | the smallest losses that were seen in the first whole year |
| most likely | `(e - 1) / 4` | the years after the first, as it was with the duties of 2018 |
| most | `e - 1` | all of what the source says, after many years |

These parts do not come from a theory, but from what happened after the American duties on goods from China and the European
ones on American goods. For the American duties on steel and aluminium, which had no part in choosing them, the likely number
was right for 2020, but 2.1 to 2.7 times what was really lost in 2019 and 1.5 to 2.1 times in 2021. A study that follows what
happened to trade when many countries changed their ordinary duties (Boehm, Levchenko and Pandalai-Nayar 2023) finds an
exponent of -0.76 in the short run and about -2 after seven to ten years. A quarter of ProTEE is -2.1 for the good in the
middle.

The elasticity of a code is its own estimate in ProTEE. If there is none, it is the mean of the goods with the same four
digits, if at least two of them have one, else that of the same two digits, else of all, and the report says which. The least
and the most then are those beyond which only 5 % of that group lie. ProTEE's codes are those of 2007. A code that did not
exist then has the mean of those that its goods had. The paper gives standard errors, but the file does not have them, so the
range does not either.

What the goods cost their buyers follows from the same formula: the price of the whole basket rises to the `(x + 1)`-th root
of the lower part of the fraction, and that is dealt out to the sellers by what each would add alone.

The duty that was there before is not known and taken as 0. On top of an old duty of 10 % a new one of 25 % makes the goods 23
% dearer and not 25 %, so the loss is a little smaller than shown.

### Bans, quotas and closed ways

| Measure | What is lost: least, most likely, most | Why |
| --- | --- | --- |
| Ban on exports or imports, sanction that forbids | 70, 90, 100 % | What was left of the trade with Russia: of the goods of high priority 2.5 % in the first whole year and 0.6 % in the second, of coal, oil, steel, gold, wood, spirits and crustaceans between 3 and 32 % |
| Change of the quantity that the measure lays down, such as a quota | that number, three times | It is the measure itself |
| Strength not stated | all of it, as an *exposure* | Nobody said how much will stop. The report says who hangs on this trade, and calls nothing a loss |
| Closed strait or port | all of it, as an *exposure* | The ships cannot pass, but the goods may take another way |

An exposure and a loss cannot be added up. Two shocks of which one is an exposure have to be computed apart.

A second measure on the same trade finds only what the first one has left.

## From lost trade into the table

The table knows industries, the customs know goods. Which industry makes a good comes from Eurostat's tables of
correspondence. About 40 codes of an edition are made by more than one industry; their parts count codes and not trade.

For each industry and each buying country: which part of all goods of this industry that went this way is lost? The same part
of its deliveries in the table is lost. **Only this part goes from the customs to the table, never the dollars**, because the
two do not agree about the size of the same trade. Goods that only pass through a country are counted by one and not by the
other, and the table has prices without the margins of traders and carriers.

There is one exception. Many industries sell services too, and no customs office sees those. Publishers in the United States
delivered 2.9 billion EUR to Germany in 2023; the customs saw 0.1 billion of books and discs, and a duty on books does not
touch the software. So where the table has more deliveries than the customs saw, only as much as the customs saw can be lost.
For this the dollars of the trade data are turned into euros with the ECB's mean of the year. Where one source has more than
twice as much as the other, the report names the way. In 2023 that was so for about a tenth of the trade in goods between two
economies of the table.

The lost part is dealt out to the uses of the lost goods first: inputs of firms, investment, consumption, by Eurostat's
correspondence to the broad economic categories. Chips are inputs, so it is firms that miss them, as far as the table has that
many inputs on this way; the rest is dealt out to the other uses.

## Through the table

### Demand: who sells less

The default. The lost deliveries `df` are taken away from the seller, who then buys less from others, who buy less in turn:

```text
dx = L df

first step      df                    what is not delivered any more
second step     A df                  what the sellers do not buy for it
all later       L df - df - A df      and so on along the chain
```

The three steps add up to the whole, exactly.

### Why there are two numbers for everything

The formula counts some losses twice. A chip maker can no longer sell to a machine maker abroad. So it makes less and buys
fewer machines, the machine maker makes less and needs fewer chips, and the formula takes these chips off the chip maker's
sales a second time, although they are among those that were lost at the start.

The second number (`without_double_counting`) takes the deliveries out of the table and solves the smaller table anew. This is
known as a partial hypothetical extraction (Dietzenbacher and Lahr 2013). It needs no second inversion, because only a few
rows are different. The result is checked: the equation of the smaller table has to hold to a billionth.

Of a loss the second number is never the larger one. For a small shock the two are nearly the same, and for a large one it is
the second that you should use.

### Supply: who hangs on it

With `mode: supply` the question is the other way round: who misses the input, and who then misses *their* products? The
formula (Ghosh 1958) is the same with the parts of the sellers' output in place of the buyers' inputs. **It is no forecast.**
It takes for granted that nobody finds another supplier and that every buyer takes whatever is left, and industries do not
work like that. It says who hangs on the lost deliveries, and how much.

### Scarce and dear inputs

*Bottlenecks* are the industries that lose the largest part of an input, counted against all that they buy of it, from their
own country too. *Prices* say by how much the products of an industry would become dearer if everybody passed on the higher
cost in full and went on buying as much: `dp' = dc' L`, with the higher cost of the inputs `dc`.

## The report

**Who loses.** For each industry of each economy: the direct loss, the indirect loss and both together, in percent of its
output and in the money of the table, always as a range, and once more without counting twice. Then the same by economy, with
the value added that is lost: that is the part of the output that would have been earned there.

**What is hidden.** FIGARO names 49 countries and has all others in one group. The report says which part of the losses falls
on that group, and which countries in it trade these goods with either side.

**The watchlist** for stage 3: the goods with the largest direct trade that is lost, each with ten countries through which it
could go instead. The rule for these countries only needs the trade of the year before:

```text
the smaller of:  what the country bought from the origin,
                 what it sold to the destination        (all goods of the same chapter)
times            the part of all its exports that goes to the destination
```

A neighbour that already trades with both sides and lives on this one customer has the firms, the lorries and the banks for
it. Whoever is hit by the same measure is left out, such as the other members of the European Union. Of 16 simple rules this
one found the most of the new trade, in the mean of the goods, after three real shocks: [the
trial](trade-trial/README.md#ways-around).

**What is left after the ways around.** When stage 3 has measured which part `r` of the lost trade came back through other
countries, the losses are shown twice: as they were, and with `(1 - r)` of each loss. Trade that is won by a measure is not
made smaller by that. As long as nobody has measured `r`, the second number is *unknown*. It is not the first one.

**A look at the markets.** What did the exchange rate of the two currencies do around that day, and the price of the raw
material? The rates are those of the ECB, the prices the monthly ones of the World Bank. Prices of shares by industry have no
open source that may be used, so they only come from a file of your own. This stands beside the model. It does not go into it
and proves nothing: prices often move when a measure is announced and not when it takes effect.

**Notes.** What was taken for granted, what is not known and what was left out, in whole sentences. They belong to the result.

## What it cannot do

- **It knows no substitutes for the damage.** What other countries sell instead, and what the buyer makes at home instead, is
  not counted as a gain. For the world as a whole the loss is smaller than the sum of the numbers.
- **The table is two years old at best**, and industries change. For countries outside of Europe the newest years are
  estimates.
- **One industry is one kitchen.** `C26` is chips, telephones and medical scanners in one. A ban on one chip that is worth
  little and stops a whole car factory looks small here. That is why the watchlist and the bottlenecks exist.
- **A single good is not foretold well.** Only 47 to 70 % of the single goods were inside the range in the trial. For the
  American duties on goods from China nine of ten whole industries were, or two of three, depending on how one guesses what
  would have come without the duties.
- **Nothing happens over time.** The result is a year with the shock against the same year without it. How long it takes and
  what comes back later is not in it.
- **Services are not in the customs data**, so a measure against services cannot be computed.
- **Trade inside one economy of the table cannot be cut**, and neither can trade between two countries that are both in the
  rest of the world.
- **Confidence is not part of the numbers.** That a shock is likely to be real is a question for stage 1.

## How it was checked

- **A second implementation**, `crates/dragonfly-model/tests/second.py`, works out small made-up tables with exact fractions,
  by plain elimination and without any of the shortcuts of the program, and duties on markets with several sellers with 60
  digits. A test compares every number.
- **The example of the textbook**: the two industries of Miller and Blair, section 2.3, with the inverse and the new outputs
  that the book prints.
- **The made-up world** of the tests has numbers that a third program worked out with exact fractions.
- **Eurostat's own indicator**, as above: `the_table_gives_back_what_eurostat_works_out_from_it`.
- **Against numpy**: `L` of the real table of 2023 is equal to `numpy.linalg.inv` to 4e-14.
- **On real history**: [what duties, bans and ways around really did](trade-trial/README.md).
- **By trying to break it**: tables that cannot be solved or nearly not, numbers that are none, industries without output,
  negative value added, shocks larger than the trade, a country traded with itself, a member of the Union that is missing,
  duties of 10,000 %, packed files that never end.

The tests on real files are switched off as a rule. They need a folder with the files as `sync` or a browser loads them:

```text
DRAGONFLY_DATA=FOLDER cargo test --release -p dragonfly-model -- --ignored --nocapture
```

## Sources

| What | From whom | Licence |
| --- | --- | --- |
| Input-output table | Eurostat, FIGARO, `naio_10_fcp_ii1` to `ii4` | CC BY 4.0. **But not for commercial use as far as it is about countries outside the EU, EFTA and the candidates for the EU**: [Eurostat's notice](https://ec.europa.eu/eurostat/web/main/help/copyright-notice) asks to take these data out of the tables before that. A report about Germany and the United States is computed from both |
| Input-output table, instead | OECD, Inter-Country Input-Output Tables, your own download | [the OECD's terms](https://www.oecd.org/en/about/terms-conditions.html) |
| Trade | CEPII, BACI: Gaulier and Zignago (2010), *BACI: International Trade Database at the Product-Level*, CEPII Working Paper 2010-23 | Etalab Open Licence 2.0 |
| Elasticities | CEPII, ProTEE: Fontagné, Guimbard and Orefice (2022), *Tariff-based product-level trade elasticities*, Journal of International Economics 137, [103593](https://doi.org/10.1016/j.jinteco.2022.103593) | Etalab Open Licence 2.0 |
| Exchange rates | European Central Bank, euro foreign exchange reference rates | free if the source is named |
| Prices of raw materials | The World Bank: Commodity Price Data (The Pink Sheet) | CC BY 4.0 with [additional terms](https://www.worldbank.org/ext/en/legal/terms-conditions/datasets) |
| Goods, industries and uses | Eurostat, see [crosswalks](../data/crosswalks/README.md) | CC BY 4.0 |

Papers:

- Boehm, C. E., Levchenko, A. A. and Pandalai-Nayar, N. (2023), *The Long and Short (Run) of Trade Elasticities*, American
  Economic Review 113(4), 861-905, [doi:10.1257/aer.20210225](https://doi.org/10.1257/aer.20210225).
- Dietzenbacher, E. and Lahr, M. L. (2013), *Expanding extractions*, Economic Systems Research 25(3), 341-360.
- Ghosh, A. (1958), *Input-output approach in an allocation system*, Economica 25(97), 58-64.
- Miller, R. E. and Blair, P. D. (2022), *Input-Output Analysis: Foundations and Extensions*, 3rd edition, Cambridge
  University Press.
