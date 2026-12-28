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
| 1 | 23,632 | 1,408,123 | 4.07 | 0.08 | 3.1 | 0.06 | 0.62 | 0.01 |
| 3 | 22,983 | 1,388,212 | 3.53 | 0.24 | 2.3 | 0.20 | 0.49 | 0.06 |
| 6 | 21,583 | 1,306,206 | 3.86 | 0.12 | 2.4 | 0.09 | 0.47 | 0.03 |
| 12 | 19,915 | 1,205,483 | 4.48 | 0.09 | 2.8 | 0.07 | 0.49 | 0.03 |

"Ratio" is the `rerouting_absorption_ratio` that comes out although nothing is known to have happened.

**The rule of three deviations alone is of little use.** A search over half a year finds 2.4 countries with it where nothing has
happened, and would tell stage 2 that 47 % of the loss went around. Trade is lumpy: many countries buy a good a few times a year.
This is why every flagged country has to answer seven more questions, and why only strong and moderate alerts count in the ratio of
a search. With the questions 0.09 countries remain, and a ratio of 0.03.

Countries that got nothing in the baseline have no deviation, and are flagged if goods come in two of three judged months. Of 100 of
them 0.17 were flagged over half a year, and 0.05 passed the checks. They are in the columns for a search.

A search gives no ratio if a part of the good may only have become a secret, because what the seller did not break down in the same
chapter rose while the direct trade fell ([trade.md](trade.md)). By chance that was so in 5.4 of 100 searches with one judged month,
in 9.4 with three, in 10.2 with six and in 11.3 with twelve. They are counted above as if they had a ratio.

## False alarms on both legs

Members of the EU also report what they send on. So here the ways go through them, to eight countries outside: the United States,
China, Russia, Switzerland, Türkiye, Ukraine, Norway and the United Arab Emirates. An alert is strong if both legs move.

| Judged months | Searches | Countries tested | Strong alerts | Of 100 | Ratio |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 19,620 | 464,643 | 2 | 0.000 | 0.0000 |
| 3 | 18,085 | 428,388 | 25 | 0.006 | 0.0009 |
| 6 | 16,896 | 399,614 | 14 | 0.004 | 0.0006 |
| 12 | 15,572 | 367,374 | 20 | 0.005 | 0.0007 |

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

## If the origin publishes nothing

Then a search has to ask the importers. Is that as good? What Germany sold to the other members of the EU both sides report. So the
same ways through the members were judged twice, by what Germany says it has sent and by what the others say has arrived.

| Judged months | Reported by | Searches | Countries tested | Of 100 above three deviations | Of 100 passed the checks | Ratio of all above three deviations | Ratio of those that passed |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | the seller | 35,612 | 824,848 | 3.64 | 0.03 | 0.46 | 0.005 |
| 1 | the buyers | 35,306 | 805,162 | 3.99 | 0.06 | 0.50 | 0.006 |
| 3 | the seller | 33,494 | 776,758 | 2.53 | 0.21 | 0.33 | 0.035 |
| 3 | the buyers | 32,524 | 741,325 | 3.24 | 0.30 | 0.39 | 0.046 |
| 6 | the seller | 31,075 | 720,064 | 2.52 | 0.10 | 0.31 | 0.017 |
| 6 | the buyers | 30,228 | 688,293 | 3.66 | 0.14 | 0.40 | 0.024 |
| 12 | the seller | 28,706 | 664,529 | 2.91 | 0.09 | 0.33 | 0.016 |
| 12 | the buyers | 27,668 | 628,762 | 4.26 | 0.15 | 0.43 | 0.024 |

**It is not as good.** Over half a year the buyers' reports give 1.4 times as many false alarms. In all 156 combinations of months
there were more of them, between 1.1 and 1.7 times as many. So a search that relies on the buyers multiplies the rates of the
sections above by what came out here for its own months (`src/chance_sides.csv`).

Of a third country that publishes nothing either, only the second half of the way can be seen: what the destination buys there. How
often does that look as if something had gone through it (`half_seen` in [trade.md](trade.md))? Here Germany, Italy and Czechia are
the destinations. The six countries from which each of them bought the most take turns as the origin, and all others are taken to be
silent.

| Judged months | Searches | Countries tested | Of 100 above three deviations | Of 100 half seen | Half seen in a search | Of 100 searches the ratio would not be known |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 25,294 | 667,034 | 4.34 | 0.10 | 0.04 | 2.2 |
| 3 | 24,511 | 652,643 | 4.03 | 0.36 | 0.13 | 9.2 |
| 6 | 23,186 | 615,617 | 4.71 | 0.21 | 0.07 | 5.5 |
| 12 | 21,727 | 572,546 | 5.91 | 0.23 | 0.08 | 5.7 |

So even if nobody else published anything, chance alone would hide the ratio in only 5.5 of 100 searches over half a year. In a real
search only some countries are silent, and it says how many of them would be half seen by chance (`half_seen_by_chance`).

## What is found, and what is missed

The same trade once more, but from the first judged month on the direct trade falls to a tenth of what it was a year before. A part
of what is missing goes through one member of the EU, drawn by lot: half as much in the second month, all of it from the third on. A
month later it is sent on. In how many of 100 cases was this country above three deviations / did it pass the checks of the first
leg / did it get a strong alert? With one judged month all of it goes around at once, and nothing has been sent on yet.

| Goes through it | 1 month judged | 3 months | 6 months | 12 months |
| ---: | ---: | ---: | ---: | ---: |
| 5 % | 18 / 5 / 0 | 13 / 8 / 6 | 16 / 10 / 9 | 18 / 11 / 10 |
| 10 % | 23 / 7 / 0 | 17 / 11 / 8 | 21 / 13 / 12 | 23 / 15 / 13 |
| 20 % | 29 / 9 / 0 | 22 / 14 / 11 | 27 / 18 / 16 | 29 / 19 / 17 |
| 50 % | 39 / 13 / 0 | 31 / 21 / 17 | 38 / 26 / 24 | 41 / 28 / 26 |
| 100 % | 48 / 17 / 0 | 39 / 27 / 23 | 47 / 33 / 31 | 51 / 36 / 34 |

**No alert does not mean that nothing went around.** The members of the EU buy and sell so much of most goods that even a detour of
all that was lost is found in 31 of 100 cases after half a year. It drowns in the ups and downs, or falls short of one of the
checks. Through a country that hardly bought the good before, the same detour is plain to see: [roundabout.md](roundabout.md). A
search says for every country without an alert how much could have gone through it unseen (`unseen`).

## Two reports of the same trade

What Germany says it has sent to other members of the EU, against what they say has arrived, over all goods and dates. Months in
which Germany may have kept the good secret are not counted. No member reports what freight costs, so it was taken as 0 to 21 %.

| Judged months | Pairs | Of 100 with an alert | Of 100 at least moderate | Of 100 strong |
| ---: | ---: | ---: | ---: | ---: |
| 3 | 66,771 | 32.6 | 0.60 | 0.00 |
| 6 | 68,190 | 43.9 | 0.94 | 0.20 |
| 12 | 67,641 | 51.3 | 1.58 | 0.24 |

Between 33 and 51 of 100 pairs differ for three months in a row by more than freight explains, although nothing is known to have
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
- How much worse the buyers' reports are was measured inside the EU, where there is no customs border. Elsewhere it can be more or
  less. For ways through all countries it is an estimate: the rate of the seller's reports times what the EU gave.
- The searches are not independent of each other. Their baselines overlap, and one large order can be behind several alerts.
- Both legs could only be tested through the EU, and gaps only between its members, who have no customs border between them.

## Done twice, and to be done again

[tests/calibration.py](../crates/dragonfly-trace/tests/calibration.py) computes the same from the same answers of Eurostat, with
none of the code of the detector. 476 numbers were compared, and none differs.

```text
cargo run --release -p dragonfly-trace --example calibrate -- FOLDER
python3 crates/dragonfly-trace/tests/calibration.py FOLDER
cargo run --release -p dragonfly-trace --example freight -- FOLDER
```

The first command fetches some 1,110 answers from Eurostat into FOLDER, without a key, which takes about two hours. Then it writes
five tables there: `chance.csv`, `chance_gaps.csv`, `chance_sides.csv` and `chance_halves.csv`, with which the program is built, and
`chance_found.csv`, which stands here as [calibration-found.csv](calibration-found.csv). Eurostat corrects its data, so later runs
can differ a little. The third command asks UN Comtrade eighty questions for the table about freight, which takes half an hour.

Source of the trade data: Eurostat, Comext (DS-045409), (c) European Union, CC BY 4.0. Exchange rates: ECB statistics.
