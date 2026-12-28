# The detector of tension on real days

Does a spike in the news about two countries mean what we take it for? This is a trial on days on which something is known to
have happened, and on ordinary ones. The events, the days, the pairs and the thresholds below were written down and committed
before any result was seen. Whatever comes out stands here, the misses and the false alarms too.

## What was fixed before

**The detector**, as it is in the program: the English stream of GDELT 2.0; an article counts on the day (UTC) on which GDELT
read it, once per address; for each pair of countries and each of the four channels the number of articles and their share of
all articles of the day are compared with the 30 days before, without the judged day; at least 20 of these days have to be
there and whole. A *spike* needs more than 2.5 standard deviations by number and by share, and at least 10 articles. *New*
means at least 10 articles where the days before all had the same number, as a rule none. Both count as an alarm.

**The windows.** The first 20 days of each only say what is usual.

| name | days of events | judged from |
| --- | --- | --- |
| 2018 | 2018-02-20 to 2018-04-05 | 2018-03-12 |
| 2022 | 2022-01-22 to 2022-02-28 | 2022-02-11 |
| 2025 | 2025-02-25 to 2025-05-10 | 2025-03-17 |
| 2026 | 2026-11-15 to 2026-12-27 | 2026-12-05 |

**The events** are in [events.csv](events.csv): 33 times an alarm is expected between a pair, in a channel, within the two or
three days given; 4 times none is, although the two are much in the news (an earthquake, an agreement, a trade deal). For 2026
nothing is listed: whoever wrote the list did not know what had happened in these weeks, so there every alarm is read
afterwards.

**The ordinary days** are all judged days of the 50 pairs that are named together in most articles in the first 20 days of a
window. An alarm that is not in the list is counted as *not listed*. That is not the same as false: the list is short and the
world is large. Each one is in the tables with the article that was told most, so that everybody can judge for themselves.

**Rules to compare with**, which were not chosen from, whatever comes out: only the number, only the share, both without the
smallest number of articles.

One thing speaks against the window of 2018: the table of channels was written after looking at the addresses of articles of
two of its days, the 22nd and the 26th of March 2018. The other three windows had no part in anything.

## What came out

### 2025, with the first table of channels

Computed once, on the 28th of December 2026, with the detector as described above. The tables:
[events](2025-first-events.csv), [alarms](2025-first-alarms.csv), [rates](2025-first-rates.csv).

| channel | expected alarms | came | expected quiet | stayed quiet |
| --- | --- | --- | --- | --- |
| kinetic | 3 | 3 | 1 | 1 |
| diplomatic | 1 | 1 | 0 | 0 |
| economic_trade | 10 | 0 | 3 | 3 |

**The channel for trade was blind.** On the days on which the United States announced duties on goods from almost all
countries, it saw 1 to 4 articles between the United States and China, and none or one for the others. That it also stayed
quiet when it should have is worth nothing then.

83 alarms in 55 days and 50 pairs, one of them on the list (the pairs of the others on the list, such as India and Pakistan,
are not among the 50). In each channel between 0.25 % (economic_trade) and 1.38 % (kinetic) of
all judged days of a pair had an alarm. Without the smallest number of ten articles it would have been 2.6 % to 3.1 %.
