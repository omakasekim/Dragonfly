# The gate on real notices

Does the program accept what official notices say, and nothing else? This is a trial with 40 real ones: 33 of the Federal
Register and 7 acts of the European Union, from March 2018 to December 2026. They were not drawn at random. They were chosen
because they are awkward: raised duties, annexes printed as pictures, proposals, corrections, suspensions, orders that change
other orders, duties by weight, goods named by control numbers.

[claims.json](claims.json) holds 96 claims about them, each with quotes, country, goods, rate and day, and with the answer that is right.
Whoever wrote the claims also wrote the program. Read this as a test of the program, and not as a measurement of how often it is right.

## What comes out

Computed on the 28th of December 2026: **all 96 as expected.** 20 claims are accepted and 76 are refused.

| What is wrong with the claim | How many | For example |
| --- | --- | --- |
| Nothing: accepted | 20 | 25 % of the Union on American maize since 22 June 2018; chips from China from 1 January 2025; a licence for machines to Russia |
| The words | 6 | another number in the quote, a Cyrillic letter, a sign that nobody sees, true words from another notice, only the exception, two words |
| The country | 9 | goods of Hong Kong under the duty on China, Belarus under a ban on Russian coal, an act of the Union taken for one of Germany |
| The goods | 10 | coffee, which the duty on Brazil excepts; cranes, which are listed and excepted; peas in a chapter that is hit but for them |
| How much | 9 | "raised to 100 percent" taken for 100 percent more; the rate of the row below; 6.5 % without the 40 euros a tonne |
| The day | 5 | that of a later order, of the memorandum before it, or of an earlier rule that the notice mentions |
| The kind of measure | 5 | a ban for a licence, the coal ban the other way round |
| Not in force | 10 | suspended before it began, suspended by the same notice, a suspension that has ended |
| Only told or proposed | 7 | a proposed duty on cranes, a plan for wind turbines |
| Something else | 3 | 40 % for goods that were sent around, a correction, an act about another matter |
| **The program cannot read it** | 12 | see below |

**These twelve may well be true, and are refused all the same.** In eight the goods, or the exceptions, are printed as pictures: the
first two lists of duties on China in 2018, cars, copper, 10 percent on everything in April 2025, and three on Argentina and Canada. Two name
chips by control numbers and not by customs codes. In one the rate stands in another proclamation. And one duty is on "those not
named", so the notice does not name the country.

## How it got there

The first 84 claims were written before the gate judged any of them. In the first run 74 came out as expected. The other 10 were true and
refused: no false one was accepted. After repairs it was 81, then 83, then all.

That was no proof. **Six mistakes were found later, by other means, and each of them would have let something wrong through:**

- *The day of something else.* An act of 2025 puts duties on fertilisers of Russia from 1 July and has the prices watched from 21 June.
  The program took 21 June for the first day. Found by comparing what it offered before and after a change.
- *The day of another rule.* A rule of May 2023 corrects "an inadvertent omission in the Iran UAVs rule that became effective February
  24, 2023". The program took that day for the first one of the new rule. Found in the same way.
- *A measure that is only mentioned.* "Goods for which a license is required shall be reported on or after July 1" was read as a new
  licence from July 1. Found with 29 made-up sentences, after one real sentence had looked odd: most of them were read wrongly.
- *Two things in one sentence.* In "goods in Annex B shall be labelled, and goods in Annex A shall be subject to a duty" the duty was
  tied to both annexes.
- *A notice that takes its own measure back.* "The duties are hereby suspended, so that the parties may negotiate" was overlooked,
  because "may" made a proposal of it, and "the duties are lifted" because the program did not know the verb. Found with 24 made-up
  sentences, of which 21 were overlooked.
- *A sentence elsewhere about the same goods.* The annex lists them, and ten pages before it stands that they are exempt, or that their
  rate is 10 percent, or a second annex lists them again. Of the first 17 made-up sentences of this kind 13 were overlooked, and all 12
  about a second annex.

All six are repaired, and are claims or tests now. After the last two, every sentence of the 40 notices that takes something back was
read by hand, and what the program made of it. That there were six says that there may be a seventh. The gate makes it hard to have an
unproven shock accepted. It does not replace reading the notice: every answer has its address and the words that count.

## To compute it again

```sh
cargo run --release -p dragonfly-sense --example gate_trial fetch STORE docs/gate-trial/claims.json
cargo run --release -p dragonfly-sense --example gate_trial judge STORE docs/gate-trial/claims.json
```

`STORE` is an empty folder. The first command fetches the 40 notices from the journals, in two to three minutes. The second needs no
network. The journals add later documents all the time, so an answer may name more of them than it did here.
