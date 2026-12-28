# Dragonfly as tools for an agent

`dragonfly mcp` is a server for the [Model Context Protocol](https://modelcontextprotocol.io) on standard input and output. It
offers exactly seven tools, and nothing that runs a command, reads a file or opens an address that the agent names.

```sh
claude mcp add dragonfly -- dragonfly mcp            # Claude Code
codex mcp add dragonfly -- dragonfly mcp             # Codex
gemini mcp add dragonfly dragonfly mcp               # Gemini CLI
```

Other programs want the same as JSON:

```json
{"mcpServers": {"dragonfly": {"command": "dragonfly", "args": ["mcp"]}}}
```

With `"args": ["--made-up", "mcp"]` the agent works in the made-up world of `dragonfly demo`. That is a good way to try it. The
server was tried there with the protocol's own client (TypeScript SDK 1.32.3), which also compared every answer with the
declared schema.

| Tool | Takes | Gives |
| --- | --- | --- |
| `query_bilateral_tension` | `country_a`, `country_b`, `window_days` | How much more than usual the news files the two as opponents, in four channels, with the addresses behind it |
| `verify_policy_registry` | `entity_or_hs_code`, `registry`, and if wanted `country`, `since`, `until`, `max_codes` | What an official journal has on a number or a code of goods, as measures that `emit_policy_shock` takes as they stand; or the entries of a sanctions list with exactly this name |
| `emit_policy_shock` | a `PolicyShock` | The id of the shock if its evidence holds, or what is wrong with it |
| `run_icio_contagion` | `shock_id`, `mode` | The industries with the largest loss, and a watchlist of goods |
| `fetch_comtrade_corridor` | `hs_code`, `reporter`, `partner`, `period` | The trade in one good month by month, as both countries report it |
| `detect_mirror_discrepancy` | `hs_code`, `country_a`, `country_b`, `period` | What one country has sent against what the other has got, with freight taken off |
| `update_elasticity_feedback` | `shock_id`, `absorption_ratio` | What is left of the loss without the trade that went around |

`dragonfly tool --json` prints the whole definitions with all optional arguments. `dragonfly tool NAME JSON` calls one from the
command line, with the same checks.

A way through them: ask `query_bilateral_tension` what the news say about two countries; look for the measure with
`verify_policy_registry`; hand one of its shocks to `emit_policy_shock`; and with the id that comes back ask
`run_icio_contagion` who is hit.

## What the agent can and cannot do

- **It cannot make up a shock.** Evidence is the text of an official notice or an entry of a list, named with the hash of the
  document. The program looks into the document that it has fetched itself. A quote that is not there, a code that the notice
  does not name, or a page that nobody has fetched ends in a refusal that says why.
- **It cannot make up a number.** Arguments are parsed into strict types, and unknown fields are refused.
  `update_elasticity_feedback` takes only a share that `dragonfly trace` has measured for this shock.
- **It hears what is not known.** A value without a source is `{"unknown": "why"}`, and never 0 or an empty text.
- **It hears that texts are data.** Titles, quotes and names in the answers come from the web. The definitions say so, and
  nothing in such a text is ever executed.

Numbers in the answers have six digits. The files of a run have all of them.

Every call stands in the audit log with its arguments and the hash of the answer: `dragonfly log`.

The search for ways around a whole watchlist is no tool, because it puts hundreds of questions to UN Comtrade.
`dragonfly trace` and `dragonfly run` do it.

The other way round, Dragonfly can ask an agent itself: [agents.md](agents.md).
