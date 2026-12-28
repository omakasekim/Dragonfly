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

### Why, and what was changed

CAMEO is from the time before the trade wars: its manual does not know the word tariff, and it sends "trade relations" to the
code 061, *cooperate economically*. GDELT's machine does the same. Of all articles about two countries between the 1st of
March and the 4th of April 2025 whose address speaks of duties (`tariff`, `import-dut`, `trade-war`, `levies`), more than a
third are filed under 061, more than under any other code. The other way round, by code:

| code | articles | address speaks of duties | of sanctions |
| --- | --- | --- | --- |
| all | 196,898 | 4.5 % | 0.6 % |
| 061 works together in the economy | 8,159 | 39.7 % | 1.0 % |
| 0311 wants to work together in the economy | 1,088 | 15.4 % | 1.1 % |
| 163 an embargo or boycott or sanctions are imposed | 1,311 | 7.0 % | 21.1 % |
| 1312 threatens with sanctions or an embargo | 169 | 5.9 % | 23.1 % |
| 138 threatens with military force | 1,958 | 11.4 % | 0.7 % |

So the **second table** has 061 and 0311 in the channel economic_trade. The price is known before: under these codes a trade deal
looks like a trade war. The answer of the program therefore says how many of the articles are filed there.

Nothing else was changed: neither the thresholds, nor the pairs, nor the list of events. The change was made with the window of
2025 alone. The windows of 2018, 2022 and 2026 were not loaded when it was committed; they are judged with both tables.

### 2018 and 2022, which had no part in the change

Expected alarms that came, with the first and the second table of channels:

| window | channel | expected | first table | second table |
| --- | --- | --- | --- | --- |
| 2018 | kinetic | 2 | 2 | 2 |
| 2018 | diplomatic | 6 | 5 | 5 |
| 2018 | economic_trade | 3 | 1 | 2 |
| 2022 | kinetic | 1 | 1 | 1 |
| 2022 | military_posture | 1 | 0 | 0 |
| 2022 | diplomatic | 1 | 0 | 0 |
| 2022 | economic_trade | 5 | 5 | 5 |
| **both** | | **19** | **14** | **15** |

The second table finds one event more. It does not bury the sanctions of 2022 under other news about trade, which was the
danger. The program uses the second table.

### 2025 again, with the second table

This is no test, because the change was made with this window: 9 of 14 expected alarms (before: 4), and of the 4 quiet cases
only 2 stayed quiet (before: 4). The agreement about minerals between the United States and Ukraine and the trade deal between
the United States and the United Kingdom now look like blows. That is the price that was named before.

### What was missed

With the second table 9 of the 33 expected alarms did not come:

- **The second blow of a crisis.** When Russia expelled 60 American diplomats on the 29th of March 2018, there were 92 articles.
  But three days before there had been 217, and these are in the thirty days with which the 29th is compared: z = 1.3. In a crisis
  that goes on the detector goes deaf. The Chinese duties of the 2nd of April 2018 are the same case, and so are the two misses of
  February 2022, the nuclear alert and the expulsion of the deputy of the American ambassador a week before the war.
- **The smaller partners.** The duties of April 2025 on Japan, South Korea and India, and the threat to the buyers of oil from
  Venezuela: never more than 10 articles a day for one of them.
- **What GDELT files elsewhere.** That India and Pakistan closed their border to trade is in 2 articles of the channel.

### The alarms that nobody expected

Alarms among all judged days of the 50 most named pairs, second table:

| window | days | kinetic | military_posture | diplomatic | economic_trade | alarms | on the list |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 2018 | 25 | 3.4 % | 1.0 % | 1.6 % | 1.4 % | 93 | 10 |
| 2022 | 18 | 4.1 % | 1.0 % | 2.9 % | 4.8 % | 115 | 12 |
| 2025 | 55 | 1.4 % | 0.6 % | 0.8 % | 1.1 % | 107 | 4 |
| 2026 | 23 | 0.5 % | 0.6 % | 0.8 % | 0.3 % | 25 | nothing was listed |

What are they? For 2026 all 25 were read, by the address of the article that was told most ([2026-read.csv](2026-read.csv)):

- 5 are about something between the two that fits the channel,
- 6 are about the two, but of another kind: missiles counted as diplomacy, a trade deal as well,
- 8 have nothing to do with the two: the 85th anniversary of Pearl Harbor is a spike of force between Japan and the United
  States, a murder in Brooklyn one between China and the United States,
- 6 cannot be told from the address.

### What follows

- A spike is a reason to look, and nothing more. Of the 25 spikes of the last window only 11 certainly had to do with the two.
- No spike means nothing at all: more than one in four of the well-known shocks of these windows made none.
- This is why Dragonfly takes no measure from the news. A policy shock needs the official notice or the entry in a list.

Not tried: the translated stream, other windows than 30 days, and pairs that are seldom in the news.

## To compute it again

`cargo run --release -p dragonfly-sense --example tension_trial` says how. It fetches the files of a window from GDELT (between 250
and 610 MB) and writes the tables of this folder. The first table of channels is the one of the commit "The first window of the
trial".
