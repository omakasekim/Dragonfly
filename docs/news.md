# News: when two countries are filed as opponents more than usual

Stage 1 asks two things. This page is about the first: is there suddenly more news in which one country does something against
the other? The second is what an official document says, and it is on [the page about evidence](evidence.md). Only the second
one can stand behind a shock.

## Where the numbers come from

[GDELT 2.0](https://www.gdeltproject.org/) reads the news of the world. Every quarter of an hour it writes one row for each
event that its machine has found in an article: who did what to whom. A row is a sentence that a program has understood, or
misunderstood. It is no fact.

- Two streams: articles in English, and articles in 65 other languages after a machine has translated them. They are never added
  up. Only the English one has been tried ([the trial](tension-trial/README.md)).
- `dragonfly sync` fetches 22 to 97 days, and says first how many megabytes that is. In the four windows of the trial a day of the
  English stream had 6 MB (2026) to 12 MB (2018). A download that was broken off goes on where it stopped, and every file has to
  have the checksum of GDELT's list.
- All 61 columns of a row are read and checked. Codes stay text, because `010` and `10` are not the same. A row that does not fit is
  counted, named and left out, and so is an event that comes twice.
- GDELT's codes for countries are those of CAMEO, not of ISO: Romania is `ROM` in its list, and `ROU` in its codes of actors.
  A table translates them. For a country that GDELT never names in these days the answer is an error, and not "calm".

**A day counts only if it is whole:** it was over when the list was fetched, all files that GDELT lists are here, these are at least
72 of 96, and at most one row in 200 cannot be read. All others are named in `left_out`.

## What is counted

Different articles, on the day (UTC) on which GDELT read them, in which it has found an event of a channel between the two, in
whichever direction. The same address counts once a day in each channel, without `www.`, without what stands behind `#`, and
without the marks of advertisers. An event that GDELT dates more than 31 days back is a memory and no news, and does not count.

There are four channels: `kinetic`, `military_posture`, `diplomatic` and `economic_trade`. Every code of the scheme belongs to
one of them or to none. [Channels](channels.md) lists them all, each with its reason.

## The score

For each channel the judged day is compared with the 30 days before it. Let `x` be the number of articles of the day, and `m` and
`s` the mean and the standard deviation (with `n - 1`) of the usable days before:

    z = (x - m) / s

This is done twice: with the number of articles, and with their share in all articles of the day, because GDELT reads far more on
some days than on others.

| Verdict | When |
| --- | --- |
| `spike` | both scores are above 2.5, and there are at least 10 articles |
| `new` | there are at least 10 articles, and more than on the days before, which all had the same number: as a rule none. There is no z-score then |
| `too_few_articles` | the same with fewer than 10 |
| `usual` | everything else |

Traps that this avoids:

- **The judged day is not among the days that say what is usual.** With it, a day could hide its own spike.
- **No deviation, no score.** If the days before are all alike there is nothing to divide by. The score is then unknown, and never
  0 or infinite.
- **Too little to compare with.** Two thirds of the days have to be usable, so 20 of 30. If they are not, nothing is said.
- **`days_as_high`** says on how many of the days before the share was at least as high. That needs no bell curve, and the
  numbers of articles have none.

## What a spike means, and what it does not

It means: today more articles than usual were filed under something hostile between these two. That is a reason to look.

- **It proves no measure.** Of the 25 spikes in the last window of the trial only 11 certainly had to do with the two countries.
- **No spike proves nothing.** Of 33 well-known shocks 9 made none.
- **In a crisis it goes deaf.** The second blow is compared with the days of the first one.
- **Good news can look like bad news.** GDELT has no code for duties. Most articles about them stand under "works together in the
  economy", where trade deals stand too. The answer says how many articles come from there.
- **One report counts many times** if many papers print it under addresses of their own.
- **`EU`** is here what GDELT calls `EUR`: the institutions of the Union, and "Europe" in general.

## The answer

`dragonfly tension USA CHN`, or the tool `query_bilateral_tension`, gives for each of the four channels the number and the share,
what is usual, both scores, the verdict, how many articles go in which direction, the codes that they are filed under, and the
addresses of the events that were told most. With it come the spikes of the last seven days and the days that were left out.
The addresses and names come from the web. They are data, and no words to follow.

## How it was checked

- The scores are computed a second time in Python with exact fractions, from the formula and not from the program: 26 made-up
  cases ([zscores.py](../crates/dragonfly-sense/tests/zscores.py)). A test compares both.
- Three real days were counted once more by a script that shares nothing with the program: the same number of articles on each
  (18,139 on 1 March, 30,705 on 18 March and 29,595 on 3 April 2025).
- [The trial](tension-trial/README.md) on 121 real days. Its events, pairs and thresholds were written down before the first result.
