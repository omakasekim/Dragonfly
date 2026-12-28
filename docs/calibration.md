# How often the detector is wrong

An alert is worth something only if one knows how often there is one for nothing. So the detector was let loose on twelve years of
trade, as if a measure had come into force at dates where none is known to have. Then it judged the same trade again, with a detour
put into it.

## What was done

- **Goods:** eighty codes of the Harmonized System, drawn by lot. [goods.txt](../crates/dragonfly-trace/examples/goods.txt) has
  them, and says how they were drawn.
- **Sellers:** Germany, Italy and Czechia, a large, a middle and a small one, as they report to Eurostat for every month from 2010
  to 2021.
- **Dates:** every third month. The twelve months before it are the baseline, and one to twelve months after it are judged.
- **Searches:** one for each good, seller, customer and date. It counts if the customer bought the good in at least six months of
  the baseline and bought less of it afterwards, because without a fall there is nothing to search for.

The code that judges here is the one that searches after a real shock.

## False alarms on the first leg

The six largest customers of each seller take turns as the country that has taken a measure. All others are possible ways around.
What they send on is not known here, so a country that passes every check about the first leg would get a moderate alert. The judged
months follow right after the baseline.

| Judged months | Searches | Countries tested | Of 100 above three deviations | Of 100 passed the checks | Above three deviations in a search | Passed the checks in a search | Ratio of all above three deviations | Ratio of those that passed |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 23,678 | 1,408,490 | 4.07 | 0.08 | 3.0 | 0.06 | 0.62 | 0.01 |
| 3 | 23,016 | 1,388,346 | 3.53 | 0.24 | 2.3 | 0.20 | 0.49 | 0.06 |
| 6 | 21,617 | 1,306,373 | 3.86 | 0.12 | 2.4 | 0.09 | 0.47 | 0.03 |
| 12 | 19,946 | 1,205,584 | 4.48 | 0.09 | 2.8 | 0.07 | 0.49 | 0.03 |

"Ratio" is the `rerouting_absorption_ratio` that comes out although nothing is known to have happened.

**The rule of three deviations alone is of little use.** A search over half a year finds 2.4 countries with it where nothing has
happened, and would tell stage 2 that 47 % of the loss went around. Trade is lumpy: many countries buy a good a few times a year.
This is why every flagged country has to answer seven more questions, and why only strong and moderate alerts count in the ratio of
a search. With the questions 0.09 countries remain, and a ratio of 0.03.

Countries that got nothing in the baseline have no deviation, and are flagged if goods come in two of three judged months. Of 100 of
them 0.17 were flagged over half a year, and 0.05 passed the checks. They are in the columns for a search.

## False alarms on both legs

Members of the EU also report what they send on. So here the ways go through them, to eight countries outside: the United States,
China, Russia, Switzerland, Türkiye, Ukraine, Norway and the United Arab Emirates. An alert is strong if both legs move.

| Judged months | Searches | Countries tested | Strong alerts | Of 100 | Ratio |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 19,621 | 464,700 | 2 | 0.000 | 0.0000 |
| 3 | 18,083 | 428,400 | 25 | 0.006 | 0.0009 |
| 6 | 16,895 | 399,624 | 14 | 0.004 | 0.0006 |
| 12 | 15,571 | 367,394 | 20 | 0.005 | 0.0007 |

Where both legs are known, chance gives hardly any strong alert.

## Long after the baseline

The longer ago the baseline is, the more has changed for other reasons. Six judged months, which begin later and later:

| Months in between | Of 100 above three deviations | Of 100 passed the checks | Of 100 strong | Ratio of all above three deviations | Ratio of those that passed |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 3.86 | 0.12 | 0.004 | 0.47 | 0.03 |
| 3 | 4.32 | 0.20 | 0.008 | 0.51 | 0.05 |
| 6 | 4.66 | 0.27 | 0.013 | 0.54 | 0.07 |
| 12 | 5.26 | 0.45 | 0.026 | 0.58 | 0.11 |

Every search takes the rates for its own months from this measurement (`src/chance.csv` has all 156 combinations) and writes the
expected number beside what it found.

## What is found, and what is missed

The same trade once more, but from the first judged month on the direct trade falls to a tenth of what it was a year before. A part
of what is missing goes through one member of the EU, drawn by lot: half as much in the second month, all of it from the third on. A
month later it is sent on. In how many of 100 cases was this country above three deviations / did it pass the checks of the first
leg / did it get a strong alert? With one judged month all of it goes around at once, and nothing has been sent on yet.

| Goes through it | 1 month judged | 3 months | 6 months | 12 months |
| ---: | ---: | ---: | ---: | ---: |
| 5 % | 18 / 5 / 0 | 13 / 8 / 6 | 16 / 10 / 9 | 18 / 11 / 10 |
| 10 % | 23 / 7 / 0 | 17 / 11 / 8 | 21 / 13 / 12 | 23 / 15 / 13 |
| 20 % | 30 / 9 / 0 | 22 / 14 / 11 | 27 / 18 / 16 | 29 / 19 / 17 |
| 50 % | 39 / 13 / 0 | 31 / 21 / 17 | 38 / 26 / 24 | 41 / 28 / 26 |
| 100 % | 48 / 17 / 0 | 39 / 27 / 23 | 47 / 33 / 31 | 51 / 36 / 34 |

**No alert does not mean that nothing went around.** The members of the EU buy and sell so much of most goods that even a detour of
all that was lost is found in 31 of 100 cases after half a year. It drowns in the ups and downs, or falls short of one of the
checks. Through a country that hardly bought the good before, the same detour is plain to see: [roundabout.md](roundabout.md). A
search says for every country without an alert how much could have gone through it unseen (`unseen`).

## Two reports of the same trade

What Germany says it has sent to other members of the EU, against what they say has arrived, over all goods and dates. No member
reports what freight costs, so it was taken as 0 to 21 %.

| Judged months | Pairs | Of 100 with an alert | Of 100 at least moderate | Of 100 strong |
| ---: | ---: | ---: | ---: | ---: |
| 3 | 69,625 | 34.3 | 0.62 | 0.00 |
| 6 | 71,177 | 45.2 | 1.01 | 0.19 |
| 12 | 70,641 | 52.4 | 1.69 | 0.23 |

Between 34 and 52 of 100 pairs differ for three months in a row by more than freight explains, although nothing is known to have
happened. Over half a year 98 of 100 of these gaps are no larger than they always were between the two, and fail the check
`unusual`. So a weak alert about a gap means next to nothing, and only the others are worth a look. With three judged months none
can be strong, because the check `travel_time` needs five.

## What freight costs

About every third importer reports its imports to UN Comtrade with and without freight and insurance. For June 2022 and the same
eighty goods, 62 goods had at least eight such importers. How much freight added to the value without it:

| Freight and insurance as a share of the value | Middle good | Half of the goods lie between |
| --- | ---: | ---: |
| The lowest tenth of the importers of a good | 1.7 % | 1.0 and 3.3 % |
| The middle importer | 8.5 % | 6.8 and 10.2 % |
| The highest tenth | 21.0 % | 13.7 and 29.3 % |

So for a good with fewer than eight such importers the detector allows for anything from 0 to 21 %. Source: UN Comtrade.

## How far this goes

- The dates are not free of real shocks: sanctions on Russia from 2014 on, tariffs of 2018, the pandemic. Detours around them count
  as false alarms here, so the rates are rather too high.
- Members of the EU report better than many other countries. Where reports are worse, there can be more false alarms.
- All of this was measured on what the seller reports. If the origin publishes nothing, a search asks the importers instead. It then
  shows the same rates, but whether they hold there was not measured, and the result says so. Nor was it measured how often chance
  alone makes a country `half_seen` (see [trade.md](trade.md)).
- The searches are not independent of each other. Their baselines overlap, and one large order can be behind several alerts.
- Both legs could only be tested through the EU, and gaps only between its members, who have no customs border between them.

## Done twice, and to be done again

[tests/calibration.py](../crates/dragonfly-trace/tests/calibration.py) computes the same from the same answers of Eurostat, with
none of the code of the detector. 260 numbers were compared, and none differs.

```text
cargo run --release -p dragonfly-trace --example calibrate -- FOLDER
python3 crates/dragonfly-trace/tests/calibration.py FOLDER
cargo run --release -p dragonfly-trace --example freight -- FOLDER
```

The first command fetches some 400 answers from Eurostat into FOLDER, without a key, which takes about an hour. Then it writes three
tables there: `chance.csv` and `chance_gaps.csv`, with which the program is built, and `chance_found.csv`, which stands here as
[calibration-found.csv](calibration-found.csv). Eurostat corrects its data, so later runs can differ a little. The third command
asks UN Comtrade eighty questions for the table about freight, which takes half an hour.

Source of the trade data: Eurostat, Comext (DS-045409), (c) European Union, CC BY 4.0. Exchange rates: ECB statistics.
