# Changelog

All notable changes to Dragonfly. 0.X.0 brings features, 0.0.X fixes.

## Unreleased

- **Evidence:** "New Mexico", "New Jersey", "Northern Ireland", "Inner Mongolia" and "the State of Georgia" are no longer read as
  Mexico, Jersey, Ireland, Mongolia and Georgia.

## 0.1.0 (2026-12-29)

The first release.

- **News:** how much more than usual the news of the world, in GDELT's reading of it, files two countries as opponents: in four
  channels, day by day, with the addresses behind a spike.
- **Evidence:** a measure counts only if the program finds it itself, word for word, in the stored notice of the US Federal
  Register or of the Official Journal of the EU, or as an entry of a sanctions list of the United States, the European Union or
  the United Kingdom. `dragonfly find` looks a notice up by its number, a code of goods or words, and shows the measures in it.
- **Loss:** what a tariff, a ban or a sanction takes out of the trade in each good, and how that spreads through 64 industries of 49
  countries and the rest of the world (Eurostat's FIGARO tables, or the ICIO tables of the OECD if you bring the file). Always as a
  range, and once more without counting anything twice.
- **Trade:** what customs counted afterwards, month by month and from both sides. Third countries that suddenly get much more, gaps
  between two reports of the same trade, and the share of the loss that came back another way.
- **Runs:** `dragonfly run` does all of it for one measure and writes a brief, as Markdown and as a page with charts that needs no
  network. `dragonfly replay` computes a run again from the stored documents and compares every byte.
- **Agents:** seven typed tools over the Model Context Protocol, with which an agent can look around and propose, but can bring in
  neither a number nor a measure without proof. `dragonfly investigate` lets a program that you name look for the measure behind
  the news, and `dragonfly run --agent` lets it add to a run and to its brief. What it is asked and answers is written down, and
  goes on after a crash.
- `dragonfly import` takes in the tables of the OECD and series of your own.
- `dragonfly demo`: the whole way in a made-up world, in seconds and without the network. `dragonfly example`: a case of 2022 that
  economists have documented, found again in the real statistics.
