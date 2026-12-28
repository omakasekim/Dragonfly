# What duties and bans really did to trade

Dragonfly says how much trade a duty, a ban or a closed way takes out, and through which countries the goods will go instead.
This is a trial of these rules on what happened after 2018. It is written down here which cases were used to choose the rules,
and which were not, because a rule always fits the cases it was made from.

`python3 -I scripts/trade-trial.py DATA` computes everything again. It says itself which files it needs. The goods of each
case are in [goods.csv](goods.csv).

## The cases

1. **American duties on goods from China**, 2018 to 2024. The four lists of the USTR: 25 % on the first two since July and
   August 2018, 10 % and since May 2019 25 % on the third, 15 % and since February 2020 7.5 % on list 4A. List 4B was
   announced and never came. The rule for duties was made from this case: the middle was a third of the exponent then.
2. **European duties on American goods**, 2018 to 2021: whiskey, motorcycles, jeans, orange juice, steel, mostly 25 %. This
   case had no part in choosing the third. It showed that a third is too much, and so the middle became a quarter.
3. **American duties on steel (25 %) and aluminium (10 %)** from most countries, 2018 to 2021. This is another kind of case:
   nearly all foreign sellers have to pay, so none of them loses much to another. *When the rules below were fixed and
   committed, nobody had computed this case.*
4. **Bans on trade with Russia**, since 2022: what the same goods were worth in 2021 and afterwards. The range for bans was
   made from it.
5. **Ways around**: for high priority goods and cars to Russia, and for 300 goods from China to the United States, the ten
   countries that a rule names from the trade of the year before, against the countries through which the new trade really
   went. The rule was chosen from 16 on these three cases.

## The rules

**A duty** of `t` on goods whose sellers have the part `w` of the market leaves of their trade, counted without the duty

```text
(1 + t)^x / (1 - w + w (1 + t)^(x + 1))        x = (e - 1) / 10, (e - 1) / 4, (e - 1)
```

at most, most likely and at least. `e` is the elasticity of the good in CEPII's ProTEE. `w` is the part of the sellers in the
imports of the good, times the part of imports in all that the country gets from this industry (FIGARO, 2022).

**What would have come without the duty** nobody knows, so there are three guesses, and all of them are shown:

- *others*: the sales of each good would have grown like the sales of the same good by the same sellers to other countries.
  But what is no longer sold in one country goes to others, so this makes the loss too large.
- *untouched*: they would have grown like the sales of the goods without a duty on the same way. But these are other goods.
- *both*: like the first, times how much better or worse the goods without a duty did on this way than to the others.

A result is *inside* if it lies between the least and the most.

## What came out

Computed on the 28th of December 2026. The tables: [duties.csv](duties.csv) has every case, year and guess,
[parts.csv](parts.csv) what other parts of the exponent would have foretold,
[us-china-industries.csv](us-china-industries.csv) the industries, [us-china-lists.csv](us-china-lists.csv) the plain growth
of the lists, [russia.csv](russia.csv) the bans, and [ways-around.csv](ways-around.csv) all 16 rules.

### Duties

Lost trade in percent of what would have come without the duty, for the three guesses *others*, *untouched* and *both*. The
other columns are what was foretold: the mean for the three guesses, which differ a little because not every good has all of
them. The last one is the plain formula `(1 + t)^(e - 1) - 1`, without any market around it and with all of the exponent.

| case | year | really lost | least | likely | most | plain formula |
| --- | --- | --- | --- | --- | --- | --- |
| USA on China, 213 bn USD | 2019 | 23, 13, 16 | 11 | 24 | 61 | 61 |
| | 2020 | 30, 29, 27 | 13 | 28 | 68 | 69 |
| | 2021 | 35, 31, 34 | 13 | 28 | 68 | 68 |
| | 2022 | 33, 29, 33 | 13 | 29 | 68 | 68 |
| | 2023 | 40, 25, 28 | 13 | 29 | 68 | 69 |
| | 2024 | 40, 22, 30 | 13 | 29 | 68 | 69 |
| EU on USA, 4.1 bn USD | 2019 | 16, 26, 17 | 15 | 33 | 75 | 75 |
| | 2020 | 30, 37, 31 | 15 | 33 | 75 | 75 |
| | 2021 | 29, 39, 32 | 15 | 32 | 74 | 74 |
| USA on steel and aluminium, 22.9 bn USD | 2019 | 16, 20, 17 | 19 | 43 | 86 | 87 |
| | 2020 | 41, 46, 44 | 19 | 43 | 86 | 87 |
| | 2021 | 27, 20, 29 | 20 | 44 | 87 | 87 |

- **The plain formula is far too strong.** It foretold 1.7 to 5.4 times the loss that came, and 2.4 times in the middle. The
  elasticities of ProTEE describe how much less two countries trade that have had different duties for a long time, not what a
  new duty does within some years.
- **The range holds for whole measures**: 34 of these 36 results are inside. The two outside are steel and aluminium in 2019,
  where less was lost than the least.
- **The middle is the right order of size, and no more.** It was too high in 21 and too low in 15 of the 36. In 2019, the
  first whole year, it was one to two times the loss in the first two cases. From 2020 on it was 0.7 to 1.3 times the loss
  there. The third case, which nobody had computed before, is worse: 2.1 to 2.7 times the loss in 2019, right for 2020 (0.9 to
  1.1) and 1.5 to 2.1 times the loss in 2021. Why is not known. Many firms were allowed to go on without the duty when nobody
  in the country made the same steel, and prices in 2021 were like in no other year.
- **It takes time.** In the first whole year, 2019, less was lost than in the years after, with hardly an exception.

Over all three cases a fifth of the exponent would have done as well as a quarter; a third or a tenth would have been worse.
Each case counts the same here, though the first one has twice as many years:

| part of the exponent | mean miss, in points of a percent | of it too high (+) or too low (-) |
| --- | --- | --- |
| 1/10 | 12.5 | -11.5 |
| 15/100 | 9.8 | -5.1 |
| 1/5 | 8.5 | +0.6 |
| **1/4** | **8.6** | **+5.8** |
| 3/10 | 11.1 | +10.4 |
| 1/3 | 13.6 | +13.3 |
| all of it | 45.7 | +45.7 |

It stays with a quarter, because from 2020 on that was closer (5.6 points off, and 7.3 with a fifth). Now all three cases have
been looked at: there is none left that could judge the rule.

**By industry** (China, *others*, industries that sold for more than 0.2 bn USD): 17 to 20 of 21 are inside, and the likely
number is off by 8 to 18 points. With *untouched* 10 to 18 are inside. Much more than the likely number was lost in metals
(division 24, by 35 points in the mean of the years), electronics (26, by 23), furniture (31, by 16) and wood (16, by 12),
less in other vehicles such as bicycles (30, by 17) and chemicals (20, by 11). Of films and recordings (59, 0.3 bn USD) even
more was sold than without the duty, in every year.

**By single good** only about half of them are inside (47 to 70 %). A single good is sold more or less for many reasons.
Nobody should take the number for one code of six digits for more than a hint.

**Elasticities from neighbours.** Where ProTEE has no estimate of its own, its file gives the mean of the goods with the same
four digits, even if that is a single one. All chips have the number of parts of chips, -28. From 2019 to 2022 the mean of the
chapter foretold such goods better in every year, so Dragonfly takes the mean of a heading only if at least two of its goods
have an estimate. This was tried before this script was written and is not part of it.

### Bans on trade with Russia

What was left of the trade of 2021, in percent. To Russia: what the EU, the United Kingdom, the United States, Japan,
Switzerland, Norway and Canada sold. From Russia: what the same countries bought.

| goods | bn USD in 2021 | 2022 | 2023 | 2024 |
| --- | --- | --- | --- | --- |
| to Russia, 42 high priority goods | 3.8 | 24.8 | 2.5 | 0.6 |
| to Russia, all goods | 126.4 | 52 | 37 | 31 |
| from Russia, coal | 6.9 | 170 | 16 | 4 |
| from Russia, crude oil | 60.8 | 97 | 17 | 11 |
| from Russia, gold | 17.1 | 39 | 23 | 5 |
| from Russia, spirits | 0.1 | 51 | 5 | 3 |
| from Russia, crustaceans | 2.1 | 61 | 16 | 18 |
| from Russia, steel | 11.3 | 69 | 32 | 25 |
| from Russia, wood | 5.3 | 53 | 6 | 6 |

So a ban takes away between 70 and 100 %, most likely 90 %. This only describes bans that many countries took together and
with some months to end old contracts. Not all of these goods were forbidden as a whole, or in every country. And Russia has
published no customs data since 2022, so BACI knows this trade only from the other side.

The 42 goods are those of the list of common high priority items that have the same code in the editions of 2017 and 2022 of
the Harmonized System.

### Ways around

New trade is the smaller of the growth on the two legs, from the origin to a third country and from there to the destination.
How much of it went through the ten countries that a rule names from the trade of the year before:

| case | new trade | rule of Dragonfly | mean of the goods | best of the other 15, mean | ten best countries |
| --- | --- | --- | --- | --- | --- |
| high priority goods to Russia, 2021 to 2023 | 1.5 bn USD | 76 % | 88 % | 84 % | 100 % |
| cars to Russia, 2021 to 2023 | 1.2 bn USD | 96 % | 87 % | 87 % | 100 % |
| 300 goods from China to the USA, 2017 to 2021 | 47.3 bn USD | 73 % | 61 % | 60 % | 92 % |

The rule: the smaller of what a country bought from the origin and what it sold to the destination, of all goods in the same
chapter, times the part of all its exports that goes to the destination (*smaller leg (chapter) x tie* in the table). It was
chosen by the mean of the goods from the same three cases, so it will do less well on others, and its lead over the next rules
is small. That trade grew on both legs does not prove that the same goods went through. It only says where to look: the rest
is the work of [stage 3](../trade.md).

## Where the goods come from

- American duties on goods from China: the lists of the USTR, as published in the Federal Register: 83 FR 28710 (list 1), 83
  FR 40823 (list 2), 83 FR 47974 (list 3), 84 FR 43304 (lists 4A and 4B). Read by a program from the PDF files, by lines of
  eight digits: 820, 285, 5,748, 3,236 and 551 of them, where the official numbers are 818, 279, 5,745, about 3,233 and 555. A
  code of six digits belongs to a list if all its lines that are on a list are on this one; 413 codes with lines on several
  lists are left out (*several*). Some codes also have lines that are on no list, so the duty did not hit all of their trade.
- European duties on American goods: Annex I of the Regulation (EU) 2018/886, 86 codes. Those of Annex II did not come in
  these years. Those of 2020 because of aircraft (Regulation (EU) 2020/1646) are not part of this case.
- Steel and aluminium: the first clauses of the proclamations 9705 (83 FR 11625) and 9704 (83 FR 11619). Left out are the
  sellers that did not have to pay in 2019 to 2021 or only for some months (for steel Argentina, Australia, Brazil, South
  Korea, Canada and Mexico; for aluminium Argentina, Australia, Canada and Mexico), and China, whose goods had other duties as
  well.
- High priority goods: the list of common high priority items of the European Commission, the United States, Japan and the
  United Kingdom, version of February 2024.

## Sources

- CEPII, BACI, release 202601: Gaulier, G. and Zignago, S. (2010), *BACI: International Trade Database at the Product-Level*,
  CEPII Working Paper 2010-23. Etalab Open Licence 2.0.
- CEPII, ProTEE: Fontagné, L., Guimbard, H. and Orefice, G. (2022), *Tariff-based product-level trade elasticities*, Journal
  of International Economics 137, 103593. Etalab Open Licence 2.0.
- Eurostat, FIGARO tables `naio_10_fcp_ii4`. CC BY 4.0. The part of imports for the United States in it may not be used
  commercially without asking.
