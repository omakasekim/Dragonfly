# Trade: ways around a shock, and two reports of the same goods

Stage 3 asks what trade really did after a tariff, a ban or a sanction. It answers three questions:

- **Did the goods find a way around?** The direct trade falls, and a third country suddenly gets much more of the same goods.
- **Do two countries report the same trade differently?** One says it has sent the goods, the other does not see them arrive.
- **How much of the shock was routed around?** The answer goes back to stage 2, which dampens the loss with it.

Every number is computed by code from public statistics, and every alert holds what is needed to compute it again.

## Sources

None of them needs a key.

| Source | What it gives | Terms |
| --- | --- | --- |
| [UN Comtrade](https://comtradeplus.un.org/), public preview | What almost every country reports, by month, good and partner | "UN Comtrade data are provided for internal use only and may not be re-disseminated in any form without UNSD's permission." No permission is needed for "publication of limited amounts of UN Comtrade data in a few tables, graphs". Name it as "Source: UN Comtrade." ([policy](https://uncomtrade.org/docs/policy-on-comtrade-data-use/), [passing on](https://uncomtrade.org/docs/re-dissemination-of-data/)) |
| [Eurostat Comext](https://ec.europa.eu/eurostat/web/international-trade-in-goods), data set DS-045409 | What the 27 members of the EU report, by month, good and partner, in euros and kilograms | [CC BY 4.0](https://ec.europa.eu/eurostat/web/main/help/copyright-notice) |
| [ECB](https://data.ecb.europa.eu/), monthly mean of the reference rate | Dollars for a euro | ["Source: ECB statistics."](https://www.ecb.europa.eu/stats/ecb_statistics/governance_and_quality_framework/html/usage_policy.en.html), numbers unchanged |
| [CEPII BACI](https://www.cepii.fr/CEPII/en/bdd_modele/bdd_modele_item.asp?id=37) | One number for each pair of countries, good and year | Etalab Open Licence 2.0 |

For you this means: what Dragonfly stores from UN Comtrade is for you. Do not pass the documents on. A chart or a small table with
the source under it is fine.

**The preview of UN Comtrade is slow and short.** It takes about twenty seconds for an answer, and gives at most 500 records. When
there were more it does not say so. An answer with 500 records therefore counts as cut, and the question is asked again in halves.
Between two questions the program waits, and it stops after 500 questions in 24 hours: "users are expected to consider others by
avoiding excessive usage". What is stored is not asked for again. A search takes 18 to 48 questions for one good
between two countries, so six to sixteen minutes the first time. `dragonfly run` makes three such searches, unless `--watch` says
otherwise.

**If you have a key** of a free account at UN Comtrade, answers can be longer. Everything works without one.

**BACI is only used for scale.** Its authors have made one number of what seller and buyer report. So it cannot show a gap between
the two, and no gap is ever computed from it. The corridor tool gives the last whole year before the asked months from it, if
`dragonfly sync` has brought the file.

## Unknown is not zero

This is the easiest way to be wrong with trade data, so it comes first.

- **A month that a country has not published is unknown.** UN Comtrade has a list of what every country has published, and the
  program reads it. Zero means: the country has published the month, was asked for this partner, and shows no trade.
- The same for Eurostat: the totals of a member tell which months it has delivered. Trade inside the EU is published later than
  trade with everybody else.
- **An answer from before a month was published** says nothing about that month.
- **Another edition of the Harmonized System.** A code can mean other goods in the edition in which a country reports. Then the
  month is unknown, and the reason is given. Whether a code still means the same is looked up in Eurostat's tables of the European
  nomenclature, whose first six digits are the Harmonized System.
- **Goods that would count several times.** UN Comtrade also splits the same trade by customs procedure, means of transport and
  second partner, and has rows for the world and for groups such as the EU. Only the totals are read. If the partners of a country
  do not add up to its own total, the month is unknown. This can only be seen where a country was asked about all its partners, and
  not where all importers were asked about one origin.
- **Goods without a partner.** Trade whose partner is a secret and "areas, not elsewhere specified" stand under no country. If they
  are more than 1 % of what the reporter shows, the result says how much.
- **Goods that are kept secret.** A member of the EU hides a good if its numbers would tell about a single firm. "Cells protected by
  confidentiality are not flagged in the database" ([Eurostat's
  manual](https://ec.europa.eu/eurostat/documents/3859598/23178546/KS-01-26-012-EN-N.pdf/a502437f-c3d2-b1c8-df8b-95ed12e992a0?version=1.0),
  page 43). The row is simply missing. The value stands, with its partner, under a code for the rest of the heading or of the
  chapter, such as `2930XX` or `29XXXX`, among other goods that were not broken down. So with every question about a member goes a
  second one about these two codes. If the member shows the good with nobody in a month, and at least 1,000 euros with this partner
  in that rest, the month is unknown. An example is methionine (293040) from Germany. Until December 2021 there is no row at all,
  although the other members say that they bought it there for 1.4 billion euros in twelve years. From January 2022 on Germany shows
  it, 42 million euros in the first year. Counted as nothing, the years before would make everybody look like a new customer of
  2022.
- **Goods that become a secret in part.** Then the direct trade falls and the rest of the chapter rises, and nobody knows how much
  was lost. If the rest rose by more than its usual ups and downs, and by more than a tenth of the loss, the share that was routed
  around is unknown, and a note says from what to what the rest went.
- **UN Comtrade has no code for such a rest.** A country that was asked about all its partners and shows the good with nobody is
  unknown there.
- **Where only some partners were asked,** nobody can tell whether a country shows the good with others, and a missing row counts as
  zero. If there is an answer about all of its partners too, that one counts.
- **Weights** that UN Comtrade has estimated from the value are not used. They would only confirm the value.
- **Dollars and euros.** Eurostat's euros become dollars by the monthly mean of the ECB. UN Comtrade does the same: for cars from
  Germany to Russia both agreed to six digits in 20 of 28 months. In the other eight Germany has corrected its data since.
- **Two publishers of the same report.** What a member of the EU reports is taken from Eurostat. UN Comtrade gets the national
  figures, and "the most frequent discrepancy is the different treatment applied to quasi-transit in national data" (page 54 of the
  same manual): goods that only pass through a member on their way to another one. Imports can be far apart for such reasons. UN
  Comtrade has 1.5 million dollars of the same cars (870324) as German imports from Türkiye in 2024, Eurostat 6.6 million. Türkiye
  says that it sold 5.6 million to Germany. The corridor tool says so where a whole year differs by more than a tenth.

Every unknown month carries its reason. The corridor and the mirror tool also say in a sentence how many months of a report are
missing, and why.

Exports are free on board. Imports have freight and insurance in them, except for a few countries (Canada and Mexico among them).
Exports of UN Comtrade include re-exports.

## Who is silent

UN Comtrade gets nothing from some countries, and little from others. This is what its list of publications said in December 2026:

- 98 countries were publishing months. Half of them had come to September 2026.
- **China** had published no month after December 2024, and **Vietnam** none after December 2023. For a measure of 2025 or later
  nobody can see here what went from China to Vietnam. What the United States bought from either can be seen, because they report
  it.
- Russia had published nothing after December 2021, Belarus nothing after March 2022, and the United Arab Emirates no month after
  December 2019. Taiwan does not report to the United Nations.

If the origin itself is silent, the importers are asked instead. Of a third country that is silent too only **the second half of the
way** can be seen: what the destination says it buys there. A search names each of these countries under `not_known`, those that
sell the most first. A country stands under `half_seen` too if its sales rose by more than three deviations, and this lasts, is not
only the season or the price, and is at least 1 % of what the direct trade has lost. That is no alert, because there are two
explanations: it has sent on goods of the origin, or sold more of its own. It is not asked whether others sold more as well. After a
ban or a high tariff the destination buys more from everybody.

If more than a tenth of the loss can have come back through such countries, the share that was routed around is **not known**, and
the result says between which limits it lies. How often chance alone makes a country look like this was measured, and stands beside
it: over half a year 0.21 of 100 countries.

**An example: laptops (847130) from China to the United States**, September 2025 to February 2026 against the twelve months before
the first tariff of 2025, asked on 28 December 2026. The direct trade fell from 2.9 billion to 134 million dollars a month. Of the
88 countries that say what came from China 7 are flagged, where chance alone gives 6. All 7 alerts are weak, and none is about more
than 0.6 % of the loss. But Vietnam does not say what came from China, and the United States bought there for 2.4 instead of 1.2
billion a month, a rise as large as 44 % of the loss. Of the 48 countries that do not say it chance alone would let 0.3 look like
this. So the answer is "not known, between 0 and 57 %", and not "0 %". About others more is known. Thailand sells the United States
laptops for ten times as much as before and got only a fifth more from China. Mexico sells for almost four times as much and got
less. By these reports most of what they sell more did not come from China as finished laptops. (Source: UN Comtrade.)

## The search for ways around

It is given a good, an origin, a destination and the day of the measure.

- **Baseline:** the twelve months before the month of the measure.
- **Judged:** the last six published months, at most a year after the measure, or the months that you name. The month of the measure
  itself counts for neither side, unless the measure began on its first day.
- **Who is asked:** the origin, about what it sent to everybody. If it has not published these months, or fewer than nine of the
  twelve before, the importers are. They are asked too if the origin fell silent soon after the measure, so that they have at least
  three of the months and at least twice as many as the origin. Then only half of the way is known for countries that have not
  published them either, see above. And chance finds more in what the importers report, which the expected numbers take into
  account.

The rule of the specification flags a third country if the direct trade fell and the mean of its judged months lies more than
**three standard deviations** above the mean of its baseline. A country that got nothing in the baseline has no deviation. It is
flagged if it got the good in two of three judged months.

Trade is lumpy, and this rule alone finds something at most dates where nothing has happened: see [calibration.md](calibration.md).
So every flagged country is put to seven more questions:

| Check | Passed if |
| --- | --- |
| `direct_drop` | The direct trade fell by more than its own ups and downs explain (1.645 standard errors) |
| `lasting` | Two of three judged months lie above the highest month of the baseline |
| `season` | It is still above three deviations when compared with the same months of the year before |
| `weight` | The kilograms rose by more than three deviations too, so it is not only dearer |
| `size` | The rise is at least 1 % of what the direct trade has lost |
| `other_countries` | It is still above three deviations if the country had grown like all other third countries |
| `second_leg` | The third country sends more on to the destination: more than two deviations, and at least a tenth of the rise |

A check is passed, failed or unknown, and the alert says why.

- **strong:** every check that could be made is passed, and the goods can be seen on both legs of the way.
- **moderate:** every check that could be made is passed, but what the third country sent on is not known.
- **weak:** above the threshold, but at least one check has failed.

**Where nothing is declared at the border, silence is no evidence.** Inside the Eurasian Economic Union (Armenia, Belarus,
Kazakhstan, Kyrgyzstan, Russia) goods move "without the use of customs declarations and state control" (Article 25 of [its
treaty](https://www.un.org/en/ga/sixth/70/docs/treaty_on_eeu.pdf)). If one of these countries reports little that it sent on to
another one, the check counts as unknown, not as failed. What it does report counts as everywhere.

The second leg is what the third country reports to UN Comtrade, for members of the EU too, or what the destination reports if the
third country is silent. Importers go by the country of origin: goods that were only passed on may stand under the origin there.
Then the second leg looks smaller than it is.

Each search also says how many countries were tested, how many alerts of this kind chance alone would give, since which month the
alert could have been seen, who could not be tested and why, and through which countries much could pass without an alert, because
their trade goes up and down so much.

## The gap between two reports

What A says it has sent to B, against what B says has arrived from A. The two never agree. B counts freight and insurance, so B's
value is first brought back to the border of A:

`gap = sent - arrived / (1 + margin)`

**The margin is a range**, so the gap is one too. Some importers report both values. If eight of them do so for the good, the margin
goes from the one that a tenth of them stays under to the one that nine tenths stay under, with that of the importer itself in the
middle if it is among them. If fewer do, it goes from 0 to 21 % with 6 % in the middle. The 6 % are the mean of the OECD's estimates
that the [IMF uses](https://www.imf.org/en/publications/wp/issues/2018/01/24/new-estimates-for-direction-of-trade-statistics-45582).
The rest was measured for this program: of 80 goods drawn by lot, nine tenths of the importers stayed under 21 % in the middle good.

There is an alert only if the whole range lies on one side of zero for **three months in a row**, where a month that is not known
ends the row, and over all judged months by at least 1,000 dollars a month. Less than that the statistics themselves may leave out:
members of the EU need not count goods up to 1,000 euros that were declared orally (Annex V of [Regulation (EU)
2020/1197](https://eur-lex.europa.eu/eli/reg_impl/2020/1197)). Then five checks follow:

| Check | Passed if |
| --- | --- |
| `lasting` | Three months in a row lie outside of what freight explains |
| `travel_time` | It remains if the goods were on their way for none, one or two months |
| `size` | At least a tenth of the larger report is missing in the other |
| `weight` | The same holds for the kilograms, which have no prices, freight or exchange rate in them |
| `unusual` | It lies more than three deviations from the gap that these two always had |

A gap has many innocent reasons, and the numbers cannot tell them apart. The result names those that remain: the goods were sold on
while they travelled, or only passed through; the importer goes by the country of origin; the two put them under different codes,
keep some of it secret, or value them differently; the goods were still on their way.

## The share that was routed around

`rerouting_absorption_ratio = rise into the third country / fall of the direct trade`

It lies between 0 and 1. It is unknown if the direct trade did not fall clearly, and if more than a tenth of the loss can have come
back through countries of which only half of the way is known, or can have become a secret. A country cannot have passed on more
than it sent on. So where the second leg is known, the smaller of the two rises counts.

It has a range. The low end takes only what both legs show beyond their usual ups and downs, set against the largest fall that the
numbers allow. The high end takes all of the first leg against the smallest fall: a country may not report everything that it sends
on.

For a whole search the ratio adds up all strong and moderate alerts. The range goes from the strong ones alone to everything above
the threshold. For a whole shock the goods are weighted by what the direct trade has lost. If it is not known for goods with more
than a tenth of that loss, it is not known for the shock.

## What it cannot see

- Goods that cross a border under another code, or inside other goods.
- Goods that the third country has worked on. They have another origin afterwards, and mostly another code.
- Trade that nobody reports: smuggling, or what went from one silent country to another.
- A part of a good that always was a secret. Only what is shown is judged.
- A detour that begins at another seller. A search looks at one origin, but inside the EU the goods can go to another member first.
- What passes through a country that always trades much of the good, up to the rise that the result names under `unseen`.
- Yesterday. Most countries publish a month two to four months after its end, and some much later.
- Why. Something unusual in trade statistics is no proof that anybody broke a law: a new factory, a new price or a new free trade
  agreement look the same.

An example with real data and with published numbers beside it is in [roundabout.md](roundabout.md).

## How it was checked

Against things that the program did not make itself. Each of these can be run again:

- **The publishers' own totals.** Eurostat and UN Comtrade print the trade with the whole world beside that with each partner. In
  88,173 cases the partners were added up as the program had read them, and none differed
  ([totals.rs](../crates/dragonfly-trace/examples/totals.rs)).
- **Two publishers of the same trade.** What Germany sold to Russia is the same at Eurostat and at UN Comtrade, as said above.
- **The rules a second time.** [second.py](../crates/dragonfly-trace/tests/second.py) was written from this page, in Python and with
  exact fractions. It makes up 360 cases, and the tests of the program compare every number and every check.
- **The false alarms a second time.** [calibration.md](calibration.md): 476 numbers, computed again from the stored answers.
- **The example a second time.** Every number of [roundabout.md](roundabout.md) comes out of
  [roundabout.py](../crates/dragonfly-trace/tests/roundabout.py) too, which reads the same answers.
- **What must hold for any trade.** A month that nobody knows is left out, never counted as nothing, and named in the alert; twice
  the dollars change no deviation; and never more goes around than was lost or sent on
  ([properties.rs](../crates/dragonfly-trace/tests/properties.rs)).
