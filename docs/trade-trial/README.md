# What duties and bans really did to trade

Dragonfly says how much trade a duty, a ban or a closed way takes out, and through which countries the goods will go instead.
This is a trial of these rules on what happened after 2018. It is written down here which cases were used to choose the rules,
and which were not, because a rule always fits the cases it was made from.

`python3 -I scripts/trade-trial.py DATA` computes everything again. It says itself which files it needs. The goods of each case
are in [goods.csv](goods.csv).

## The cases

1. **American duties on goods from China**, 2018 to 2024. The four lists of the USTR: 25 % on the first two since July and
   August 2018, 10 % and since May 2019 25 % on the third, 15 % and since February 2020 7.5 % on list 4A. List 4B was announced
   and never came. The rule for duties was made from this case: the middle was a third of the exponent then.
2. **European duties on American goods**, 2018 to 2021: whiskey, motorcycles, jeans, orange juice, steel, mostly 25 %. This case
   had no part in choosing the third. It showed that a third is too much, and so the middle became a quarter.
3. **American duties on steel (25 %) and aluminium (10 %)** from most countries, 2018 to 2021. This is another kind of case: nearly
   all foreign sellers have to pay, so none of them loses much to another. *When the rules below were fixed and committed, nobody
   had computed this case.*
4. **Bans on trade with Russia**, since 2022: what the same goods were worth in 2021 and afterwards. The range for bans was made
   from it.
5. **Ways around**: for high priority goods and cars to Russia, and for 300 goods from China to the United States, the ten countries
   that a rule names from the trade of the year before, against the countries through which the new trade really went. The
   rule was chosen from 16 on these three cases.

## The rules

**A duty** of `t` on goods whose sellers have the part `w` of the market leaves of their trade, counted without the duty

```text
(1 + t)^x / (1 - w + w (1 + t)^(x + 1))        x = (e - 1) / 10, (e - 1) / 4, (e - 1)
```

at most, most likely and at least. `e` is the elasticity of the good in CEPII's ProTEE. `w` is the part of the sellers in the
imports of the good, times the part of imports in all that the country gets from this industry (FIGARO, 2022).

**What would have come without the duty** nobody knows, so there are three guesses, and all of them are shown:

- *others*: the sales of each good would have grown like the sales of the same good by the same sellers to other countries. But
  what is no longer sold in one country goes to others, so this makes the loss too large.
- *untouched*: they would have grown like the sales of the goods without a duty on the same way. But these are other goods.
- *both*: like the first, times how much better or worse the goods without a duty did on this way than to the others.

A result is *inside* if it lies between the least and the most.
