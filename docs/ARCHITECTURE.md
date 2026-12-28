# How Dragonfly is built

One rule holds it together: **nobody has to believe a language model.** An agent may look around, propose a shock and write
sentences. Every number, every match in a list and every verdict comes from code, and can be computed again from documents that
are stored with their hash.

## The way of a shock

```
news (GDELT) ──► tension between two countries        an anomaly, no proof
official notices and sanctions lists ──► evidence     looked up again in the stored document
        │
        ▼
   PolicyShock ──► input-output table, trade data, elasticities ──► ContagionReport with a watchlist
                                                                          │
                        monthly customs statistics of both sides ◄────────┘
                                   │
                                   ▼
                     EvasionAlert and the share that went around ──► the loss without that share
```

| Crate | What it does |
| --- | --- |
| `dragonfly-core` | The types that all stages share, the crosswalks between names of countries and goods, the store, the fetcher, and the made-up world for tests |
| `dragonfly-sense` | Stage 1: events of GDELT, tension in four channels, sanctions lists, official notices, and the check of evidence |
| `dragonfly-model` | Stage 2: input-output tables, what a measure does to trade, how the loss spreads, what is left of it |
| `dragonfly-trace` | Stage 3: customs statistics by month, sudden growth of third countries, gaps between two reports of the same trade |
| `dragonfly` | The command line, the seven tools and their MCP server, runs and their replay, the brief |

The stages know nothing of each other but the types in `dragonfly-core`. [method.md](method.md) has the formulas.

## Unknown is not zero

A value that can be missing has the type `Maybe`: the value, or the reason why there is none. In JSON that is the value itself
or `{"unknown": "why"}`. There is no way to get a number out of it without saying what happens if there is none. A month that no
country has reported, a z-score without any deviation in the days before, a share of a loss when nothing was lost: all of these
are unknown, and every text says so.

A value that is only known roughly has the type `Range`: the lowest, the most likely and the highest. Freight is one, an
elasticity is one, and so everything that is computed from them is one.

## The store

A folder with four parts:

| Part | What is in it |
| --- | --- |
| `documents/` | Every document that was ever fetched, under the SHA-256 of its content. None is ever changed. If the disk has damaged one, it counts as not there and is fetched again |
| `state.sqlite` | Which address gave which document when and under which licence, the measures that `dragonfly find` has shown, the accepted shocks, and the audit log |
| `dragonfly.duckdb` | Tables made from the documents. They can be thrown away and made again |
| `solved/` | Solved input-output tables, for the same reason |

Every line of the audit log has the hash of the line before it. `dragonfly doctor` checks the chain.

## Fetching

`dragonfly-core::fetch` is the only part that talks to the network. It asks a host one question at a time, waits as long as the
server says, goes on where a download was broken off, stops at a size limit, and compares the checksum where the publisher gives
one. It calls itself `dragonfly/VERSION`, and says nothing about you. Everything that would be large comes with `dragonfly sync`
only, which first says from whom, how much and under which licence. Looking something up in a journal or a list, and the tools of
stage 3, put small questions to the publishers when they are used; `--offline` forbids even that.

Several Dragonflies can share a store, such as a command of yours beside the MCP server of an agent. Locked files see to it that
only one of them asks a host at a time, and that a document is fetched only once: the second one waits, says so, and takes what
the first one has got. If that takes more than five minutes, it gives up and says why. If the first one is killed, the second one
goes on where it stopped.

## Runs

`dragonfly run` writes the folder `runs/<shock_id>/`:

| File | What it is |
| --- | --- |
| `run.json` | The steps in their order, each with the tool, its arguments, how far the store was then, and the hash of the result; and every document that the results name as a source |
| `steps/*.json` | The result of each step, whole |
| `goods.json` | What the goods are called |
| `agent.json`, `agent/` | Only if an agent was asked: what it has added, and everything that it was asked and has answered |
| `numbers.json` | Every number of the brief: its name, its text, and the file and place where it stands |
| `BRIEF.md`, `report.html` | The brief. The page has charts, needs no network and loads nothing |

A step that could not be done has the reason in the place of its result, and the run goes on. A run that was broken off goes on
where it was, with the same command.

Only one Dragonfly at a time writes into a run. It holds a locked file beside the folder, `runs/.<shock_id>.lock`, and removes it
when it is done. A second one says that another is at work on it, and changes nothing. If the first one is killed, the empty file
stays, but the system has unlocked it: the next one goes on where it was, and removes it in the end.

`dragonfly replay` makes a fresh store, puts in the documents that the first one had at the time of each step and nothing else,
does every step again and compares each byte of the result. So a result that depends on anything that is not stored is found
out.

## An agent in the chain

`dragonfly investigate` lets a program of the user look for a measure, and `dragonfly run --agent` lets it add to a run. How
that is used stands in [agents.md](agents.md). Inside it is one function that runs from top to bottom: it asks, calls tools,
decides, and stops by its own rules. Each question, each answer and each call goes into a journal before anything is done that
depends on it.

There is no second way for going on after a crash. The same function runs from its beginning once more, and as long as the
journal has something, it gets that instead of asking and calling. When the journal ends, it goes on for real. A question of
which no answer is there is asked again, after the process that was still at work on it has been ended. If the journal does not
fit to what the function does, it stops and says so.

What the agent gives is checked where it is used, and again whenever it is used anew. A proposal goes through the check of the
evidence. A choice of goods becomes an argument of the search, so `dragonfly replay` needs no agent. Its sentences are kept with
the names of numbers in them, and each time a brief is written from the files of the run, the check of sentences decides anew
whether they may stand there.

## Tests

Tests need no network. They happen in a made-up world: the United States and four small islands with an invented industry, whose
input-output table, trade and news are made by `data/fixtures/world/make.py` and by `dragonfly-sense`. The numbers that have to
come out are computed there a second time with exact fractions in Python, by other means than in the program. `dragonfly demo`
is the same world.

`scripts/gate.sh` runs everything that has to be right before a release: format, lints, tests, words that stand for unfinished
work, links, notices of the dependencies, and the package with a first use in a throwaway home.
