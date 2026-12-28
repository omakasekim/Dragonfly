# Dragonfly

A new tariff hits one border. Which factories lose orders on the other side of the world? Who lacks a part? And which small
country suddenly buys ten times as many chips? Dragonfly follows a trade measure from the news over input-output tables to
what customs really counted, and writes it down in a brief.

Nobody has to believe a language model for that:

- **A measure needs proof.** It counts only if the program finds it itself, word for word, in the official notice or in the
  sanctions list. An address, an article or a model that is sure of itself is no proof.
- **Every number comes from code.** An agent can look around, propose and write sentences, but it can bring in no number.
  `dragonfly replay` computes a whole run again from the stored documents and compares every byte.
- **Unknown is not zero.** What a country has not reported, what a table leaves out and what a model takes for granted stands
  beside the number. What is known roughly is a range.

It works with every agent that takes a question and prints an answer, as an MCP server with the agent you already use, and
without any agent. For macOS and Linux. No account, no key, no telemetry. All data comes from open sources and is stored on your
computer.

[See it](#see-it) · [How it works](#how-it-works) · [How good is it?](#how-good-is-it) · [Install](#install) ·
[With real data](#with-real-data) · [With an agent](#with-an-agent) · [What it cannot do](#what-it-cannot-do) ·
[Documents](#documents) · [License](#license)

## See it

`dragonfly demo` needs no network and takes some seconds. It plays the whole way in a made-up world, in which the United States
put a duty of 25 % on chips from Tokelau, three atolls in the Pacific:

```
The United States puts a duty of 25 % on goods from Tokelau
===========================================================

- By the model, the suppliers of these goods and all who supply them lose 118 million EUR (82.1 to
  280) of output a year, with 74.5 million EUR (52.1 to 176) of value added in it.
- Hit hardest: computers and electronics in Tokelau, 86 million EUR (60 to 205) a year.
- In the trade statistics, 30.8 % (26 to 37) of the lost direct trade came back through third
  countries.
- The sign is strong for Niue.
- Without what came back, the loss is 81.5 million EUR (51.8 to 208) a year.
```

![Two years of customs data as a line chart. When the measure comes, the direct trade from Tokelau to the United States falls
from about 25 to about 10 million dollars a month, and the trade from Tokelau to Niue and from Niue to the United States rises
from 1 or 2 to 7 or 8 million.](docs/pictures/way-around.svg)

The brief has all of it as Markdown, and as a page with charts that opens without a network: the words of the notice, the
industries that lose, the countries through which the goods went, the sources with their hashes, and what is not known.

## How it works

1. **Sense.** GDELT reads the news of the world and files who does what to whom. Dragonfly counts, for two countries and each
   day, how much more than usual is filed as fighting, military posture, diplomacy or trade conflict. A spike says where to
   look, and proves nothing.
2. **Prove.** Somebody, you or an agent, names the measure: who, against whom, which goods, how strong, since when, and the
   words that say so. The program looks them up in the document that it has fetched itself from the US Federal Register, the
   Official Journal of the EU or a sanctions list. If a word, a code or the country is not there, the measure is refused, with
   the reason.
3. **Simulate.** From the trade in each good and how buyers react to a duty follows what is lost. An input-output table with 64
   industries in 49 countries says who supplies whom, and so how the loss spreads: first, second and all further steps.
4. **Verify.** Customs statistics of both sides say what really happened. If the direct trade falls while a third country
   suddenly gets much more of the same goods and sends more on, that is a way around. Seven checks say how strong the sign is.
5. **Correct.** The share that came back another way is taken off the loss, and both numbers stand in the brief.

The formulas, each with its source: [docs/method.md](docs/method.md).

## How good is it?

Each part was tried on what really happened. The pages below say which cases a rule was made from, list what it missed, and have
their tables beside them.

- **News.** In 2018 and 2022, 15 of 19 well-known events made the spike that was expected. In 2025 it was 9 of 14, although the rule
  had been improved with these. Of 25 spikes in December 2026 only 11 certainly had to do with the two countries.
  [More](docs/tension-trial/README.md)
- **Evidence.** All of 96 claims about 40 real notices, most of them false in one way, were judged as expected: 20 accepted, 76
  refused. But the program and the claims have the same author. 12 of the refused ones may well be true: in most of them the goods are
  printed as pictures, which the program cannot read. And six mistakes that would have let something wrong through were found
  later, by other means. [More](docs/gate-trial/README.md)
- **Loss by a duty.** In three real cases since 2018, 34 of 36 results lie inside of the range. But the range is wide: for the
  American duties on China it went from 13 to 68 % of the trade in 2021 with 28 % as the likely number, and 31 to 35 % were lost.
  The likely number was off by about 9 points in the mean, and for single goods only about half are inside. The plain formula
  foretold 1.7 to 5.4 times the loss that came. [More](docs/trade-trial/README.md)
- **Ways around.** Given only a good, two countries and a day (cars with large petrol engines, Germany, Russia, 16 March 2022),
  Dragonfly put 160 countries to the test and raised a strong or moderate alert for 7: Kazakhstan, Armenia, Georgia, Azerbaijan,
  Kyrgyzstan, Belarus and Tajikistan. [Economists have described this case](https://users.ox.ac.uk/~econ0247/Roundabout.pdf): they
  count 286 million dollars of such cars going to Armenia, Kazakhstan and Kyrgyzstan from May to December 2022, Dragonfly 276
  million (source: UN Comtrade). The rules were finished with these cars in view. On six more goods of the same paper they did
  worse: in three of them at least one of the three countries was found, in none all three. [More](docs/roundabout.md)
- **False alarms and misses.** Where nothing has happened, a search like that one gives 0.16 such alerts. Of detours through members
  of the EU it finds 31 of 100, even if all of the lost trade goes that way. [More](docs/calibration.md)

## Install

From a [release](https://github.com/omakasekim/Dragonfly/releases/latest), for macOS 13 or newer and for Linux with glibc 2.39 or
newer (such as Ubuntu 24.04, Debian 13 or Fedora 40), each for x86-64 and arm64. It goes into `~/.local`, without sudo, and
`./install.sh --uninstall` removes it:

```sh
tar xzf dragonfly-*.tar.gz && cd dragonfly-*/
xattr -dr com.apple.quarantine .   # macOS only, after a download by a browser: Apple has not signed Dragonfly
./install.sh
```

From source, with [Rust](https://rustup.rs) 1.90 or newer and a C++ compiler. It fetches DuckDB's own library, checks its hash and
builds the rest:

```sh
git clone https://github.com/omakasekim/Dragonfly && cd Dragonfly
scripts/install.sh
```

## With real data

```sh
dragonfly sync
```

says from whom it would fetch what, how large that is and under which licence, and then asks. The usual sources are about
680 MB together. `dragonfly doctor` says what is there, and [docs/sources.md](docs/sources.md) names every source with its terms.

Then look a measure up and follow it. This is the European duty on electric cars from China:

```sh
dragonfly find 2024/2754                  # what the Official Journal says, and the measure that it proves
dragonfly run shk_32024r2754_chn_1        # from the evidence to the brief
```

The first run asks UN Comtrade some ninety questions, one after the other, which takes fifteen to thirty minutes. Then it says:

```
The European Union puts a duty on goods from China
==================================================

Note: The notice names a rate for each producer, from 7.8 to 35.3 percent, and this shock
      names none.

Note: Of the goods under 870380 the notice names only some, so what is computed for the whole
      code is an upper bound.

- Which part of the trade the measure stops is not known here. Output of 10 billion EUR a year hangs
  on all of it.
- Most exposed: motor vehicles in China, 4.44 billion EUR a year.
- How much of the lost trade came back through third countries cannot be told: by the trade
  statistics it can be nothing, and it can be all of it.
```

The rate of this duty differs from producer to producer, so Dragonfly says what hangs on the trade, and not what is lost. It finds
no clear way around in the statistics, and says that too. Where a notice names one rate for all, such as the 10 % of the United
States in February 2025, you get the loss as a range.

`dragonfly example DIR` does the documented case of the cars to Russia again, with the real numbers.

## With an agent

Name the program of your agent in `agents.toml`, in the folder that `dragonfly doctor` names:

```toml
[[agent]]
name = "claude"
command = ["claude", "-p", "--tools", ""]
```

Then it looks for the measure behind the news, and Dragonfly checks what it finds and follows it to the brief:

```sh
dragonfly investigate USA CHN                   # around the last day of which the news are stored
```

If nothing can be proven, that is an answer too, and it says what was looked at. Everything that is asked and answered is written
down as it happens: a search that was broken off goes on where it was, and no answer is paid for twice.

To work from inside an agent instead, add `dragonfly mcp` to its MCP servers. It gets seven tools, and none of them runs a command
or opens an address that the agent names. [docs/agents.md](docs/agents.md) and [docs/mcp.md](docs/mcp.md) say more.

## What it cannot do

- It proves measures of the **United States** and the **European Union**, and entries on the sanctions lists of both and of the
  **United Kingdom**. It cannot read the journals of other countries, nor lists of goods that are printed as pictures, as in the
  American notices of 2018.
- The input-output table is two years old or more, knows 49 countries and puts the rest of the world into one. That buyers find other
  suppliers is part of the range, not of the model.
- Trade statistics come two to six months late. Many countries publish no months at all, and then nobody can see what went
  through them.
- An anomaly is no proof that anybody broke a law, and nothing here is investment advice. The results name countries and goods,
  not firms or persons.

## Documents

| | |
|---|---|
| [News](docs/news.md) | When two countries count as opponents more than usual, and [which events count](docs/channels.md) |
| [Evidence](docs/evidence.md) | What an official document has to say before a measure counts, and what is refused although it may be true |
| [Method](docs/method.md) | Every formula, where it comes from, and what it takes for granted |
| [Sources](docs/sources.md) | Every source, its terms and what is taken from it |
| [Agents](docs/agents.md) | Naming an agent, what it is asked, what keeps it in check |
| [MCP](docs/mcp.md) | The seven tools |
| [Trade data](docs/trade.md) | How corridors, gaps and ways around are found |
| [Trials](docs/tension-trial/README.md) | News, [evidence](docs/gate-trial/README.md), [duties](docs/trade-trial/README.md), [ways around](docs/roundabout.md), [chance](docs/calibration.md) |
| [Security](docs/SECURITY.md) | What is protected, how, and what is not |
| [Architecture](docs/ARCHITECTURE.md) | The parts, the store, a run |
| [Changelog](CHANGELOG.md) | What is new |

`dragonfly help` and `dragonfly help COMMAND` explain the commands.

## Help and changes

Something does not work, or could be better: [open an issue](https://github.com/omakasekim/Dragonfly/issues/new/choose). A measure
that was accepted without proof, or another security problem: [in private,
please](https://github.com/omakasekim/Dragonfly/security). To change something yourself: [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MITNC-1.0](LICENSE), "MIT + No Claude". You may use, copy, change and sell Dragonfly, as with the MIT license, on one more
condition: its source code must not be given to Claude, Anthropic's AI, and must not be used to train it. Claude may use Dragonfly
on your own work, through the commands and the MCP tools. Because of that condition it is not "open source" as the Open Source
Initiative defines it.

Dragonfly contains software of others under their own licenses: [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). The data that
it fetches belongs to its publishers and has its own terms: [docs/sources.md](docs/sources.md).
