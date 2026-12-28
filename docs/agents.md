# Working with an agent

Dragonfly has no language model and no key for one. Everything but one command works without. Where reading and judging help, it
can ask a program that you name: the command line of Claude, Codex or Gemini, a model on your own computer, or a script.

There are two ways, and both keep to the same rule: an agent can look, propose and write, and nothing that it says is believed.

- **Dragonfly asks the agent.** `dragonfly investigate` and `dragonfly run --agent` start your program with a question, read its
  answer, check it, and ask again. That is what this page is about.
- **The agent asks Dragonfly.** `dragonfly mcp` gives an agent that you talk to yourself the seven tools. See [mcp.md](mcp.md).

## Name one

Write the file `agents.toml` into the folder of the data. `dragonfly doctor` says where that is, and whether the program is
found.

```toml
[[agent]]
name = "claude"
command = ["claude", "-p", "--tools", ""]                    # the question comes on standard input

[[agent]]
name = "gemini"
command = ["gemini", "--approval-mode", "plan", "-p", "{prompt}"]

[[agent]]
name = "local"
command = ["ollama", "run", "gemma4"]
time = "10m"
```

| Key | What it says | If it is missing |
| --- | --- | --- |
| `command` | The program and its arguments, each on its own. There is no shell. The question stands in the place of `{prompt}`, or in a file in the place of `{file}`, or else comes on standard input | needed |
| `name` | For `--agent`, the log and the brief | `agent` |
| `time` | For one answer: `90s`, `10m`, `1h` | `5m` |
| `memory_mb` | For the program and everything that it starts | `4096` |
| `protect` | Whether it is kept from writing into the data and the runs. Say `false` only if your program does not start inside of a sandbox | `true` |

Without `--agent` the first one is asked. Choose the mode in which your program asks for no permission and changes nothing: only
what it prints counts. Every question is a new process in an empty folder of its own, and it ends when Dragonfly ends.

## Look for the measure behind the news

```sh
dragonfly investigate USA CHN
dragonfly investigate EU CHN --day 2024-10-30 --about "the duty on electric cars"
```

1. The program reads the news of that day, or of the last one that is stored. `dragonfly sync` fetches those of the last weeks,
   and `dragonfly sync gdelt --until 2024-10-31` those of an earlier time.
2. The agent says what to look up in the journals and lists: a code, a number, some words, a name. The program does it. It makes
   shocks out of the notices that it finds, and the agent can choose one of them, or put one together itself.
3. The proposal goes to the same check as everybody's. If a word, a code, a rate or a day is not in the official document, it is
   refused, and the agent hears why.
4. If the evidence holds, everything goes on as with `dragonfly run`, up to the brief.

If nothing is proven, that is an answer too, and often the right one: `RESULT.md` in the folder of the search says what the news
say, what was looked up and what was refused. It never says that there is no measure.

The search ends when the agent gives up, and it may do that only after it has looked something up. It also ends after 30 calls,
after 5 refused proposals, after 4 useless answers in a row, and after 40 questions (`--questions`). A proposal that is proven
but is about other countries, or about a measure half a year away from the day, does not count.

A measure of a country whose journal Dragonfly cannot read cannot be proven. It reads the Federal Register of the United States
and the Official Journal of the European Union, and the sanctions lists of both and of the United Kingdom.

## What else it is asked

With `dragonfly run SHOCK --agent`, and after an investigation, the agent is asked two more things.

- **Where else to look.** The program searches the trade statistics for the goods with the most trade. The agent sees the next
  twenty and can add two of them, and it can name countries that deserve a closer look. What went there is found out by the same
  tests as always.
- **What the numbers mean.** It writes a few sentences, and picks industries that are hit far down the chain. A number can stand
  in them only as the name of a number of this run, such as `{{demand.total}}`, and the program puts it there. A digit, a number
  in words, a percent sign, a date, a country or firm that the run does not have, an accusation or advice to investors sends the
  text back with the reason. So does what makes another number of a right one: "more than", "nearly", "up to" or "minus" before
  it, "or more" after it, a second number that touches it, and "a month" for a loss that takes a year. And so does a sentence with
  more than 35 words or two numbers. After four answers the brief goes out without it and says so.

In the brief this part comes after everything that was found, has its own heading and says who has written it. Below it stands
what Dragonfly itself calls each number in it, in case the sentences take one for something else. Whether they draw the right
conclusions no program can check.

## What is kept, and going on

Every question, every answer and every call is written down at once, in `journal.jsonl` with the texts beside it: for a search
in `runs/search_<time>_<A>_<B>/`, for a run in `runs/<shock_id>/agent/`. Each line has the hash of the one before it.

If Dragonfly is stopped or the computer goes down, the same command goes on where it was. No question that has been answered is
asked again, so nobody pays twice. If your program fails three times in a row the search stops, and the same command goes on
once it works again.

## A program of your own

It gets a question as text, and prints one JSON object. What stands around the object is ignored, and so is everything after the
first one. The three questions, each with everything that is needed to answer it, and the answers:

```json
{"call": {"tool": "verify_policy_registry", "arguments": {"entity_or_hs_code": "854231", "registry": "federal_register", "country": "CHN"}}}
{"propose": "o1"}
{"give_up": "why"}
```

```json
{"watch": [{"line": 5, "through": ["VNM", "MEX"]}], "why": "one sentence"}
```

```json
{"paragraphs": ["The suppliers lose {{demand.total}} of output."],
 "further": [{"industry": "demand.TWN_C26", "text": "It loses {{demand.TWN_C26.output}} without selling any of these goods itself."}]}
```

A question has at most 100,000 bytes, an answer 256 KiB. The program ends with status 0. Texts from the web stand in a question
between two lines that are made from their own hash, so nothing in them can pretend to be the end of them.

## What keeps it in check, and what does not

- **It cannot get anything accepted that is not proven**, put a number or a name into the brief, or take away what the program
  found.
- **It cannot write into the data or the runs**, neither can what it starts: `sandbox-exec` on macOS and `bwrap` on Linux see to
  that. Otherwise a model that a web page has fooled could put a notice there that nobody has published. `dragonfly doctor` says
  if nothing does.
- **Its own tools are its own.** What your program does beside answering, on the network or in your other files, Dragonfly does
  not see. Switch its tools off, as in the examples.
- **What it is sent** goes to whoever runs your model: the names of two countries, your words after `--about`, what the news,
  the journals and the lists say, and the results of the run. Nothing about you or your computer is in it.
- **It costs.** An investigation takes between five and forty questions, each with up to 100,000 bytes.
