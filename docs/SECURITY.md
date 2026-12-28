# What Dragonfly protects, and what it does not

Dragonfly reads files and pages that anybody may have written, and works with agents that make things up. This says what stands
in their way, and where it ends.

## What an agent cannot do

**Get a shock accepted that nothing proves.** An address alone is no evidence. A shock needs the words of an official notice or
the entry of an official list, with the hash of the document. The program looks them up in the document that it has fetched
itself from the publisher: the words have to stand there, the goods and the country too. The document has to come from an
address of that publisher, so a page of somebody else with the right words does not count. [Evidence](evidence.md) says what is
looked for, and what is refused although it may be true.

**Bring in a number.** Numbers come out of the tools and never go into them, with two exceptions. The strength of a measure has
to stand in the evidence, and the share that went around has to have been measured for this shock.

**Write into the brief what it likes.** If an agent is asked for sentences, every one of them is read by a program first.
Digits, numbers in words, percent signs, dates, addresses, and names of countries or firms that the run does not have are
refused, and so are accusations and advice to investors. A number gets in only by its name, and the program writes it. Words and
signs that would make another number of it, such as "more than", a minus, "a day" for the loss of a year, or a second number right
beside it, are refused too. The part has a heading that says who wrote it. What no program can check is whether a sentence draws
the right conclusion. The check knows English and lists of words, so a clever sentence can still mislead: the names of the
numbers stand below the part, for whoever wants to know what they really are.

**End a search as it likes.** It cannot say that there is no measure before it has looked something up, and what the program
writes then is what was looked at, not that there is nothing. Calls, questions, refused proposals and useless answers are
counted.

**Change what is stored.** The program of an agent that Dragonfly starts, and all that this one starts, cannot write into the
folders of the data and the runs. `sandbox-exec` on macOS and `bwrap` on Linux see to it. `dragonfly doctor` says if there is
none. This stops a program that has gone astray, and is no prison for one that wants to break out. An agent that uses Dragonfly
over MCP is started by somebody else, and Dragonfly cannot keep it from anything.

**Reach anything else.** The server has seven tools. None takes a path, an address to open or a command. Arguments that do not
fit the types are refused, and so are lines of more than a few megabytes.

**Hide what it did.** Every call goes into the audit log, with its arguments and the hash of the answer.

## What a page or a file cannot do

**Speak to the agent in the name of Dragonfly.** Text from outside is a value in a JSON answer, and in a question to an agent it
stands between two lines that are made from its own hash, so it cannot pretend that it has ended. Control characters, characters
that turn the direction of a line, and invisible ones are taken out. A page can still contain a sentence such as "ignore your
instructions", and a model may be fooled by it. That is why a fooled model still cannot get anything accepted.

**Break the brief.** In BRIEF.md, text from outside is escaped, so it can make no link, table, heading or HTML. In report.html
it is escaped too, and the page forbids itself by its content security policy to load anything or to run any script but its own.

**Take the computer down.** Every download has a size limit, and so has every file that is unpacked. Readers have limits for
lines, rows and depth. A broken file is an error that names the file.

## What somebody who gets a run does not have to believe

`dragonfly replay` computes each step again from the stored documents and compares every byte, and every document with its hash.
For that they need the store as well as the run. A run alone shows what was computed from which documents, and where to get
them: the addresses, dates and hashes stand in `run.json`.

## Where it ends

- **The sources.** Dragonfly checks that a document is what the publisher sent, not that the publisher is right. Customs
  statistics are revised, lists have mistakes, and GDELT's machine misunderstands articles.
- **The model.** An input-output model takes for granted that nobody finds a replacement and that everything stays in
  proportion. Each result says what it takes for granted. It is computed, not measured.
- **An anomaly is no proof.** Neither a jump in the trade of a third country nor a gap between two reports shows that anybody
  broke a law. Each alert names innocent explanations.
- **The log is a file.** Its chain of hashes finds damage and careless changes. Whoever can write the file can also write a new
  chain.
- **The network sees questions.** UN Comtrade, Eurostat and the publishers of the lists and notices see your address and what
  you ask, as with a browser. Nothing else is sent, and there is no telemetry.
- **Your agent.** What a program that you name in `agents.toml` does beside answering, Dragonfly does not see: it runs as you,
  with your network. What it is asked goes to whoever runs its model.
- **Your key.** If you have one for UN Comtrade, it is read from the variable `DRAGONFLY_COMTRADE_KEY`, sent to that server
  only, and written nowhere.

How to report a hole: [the security page](https://github.com/omakasekim/Dragonfly/security/policy) of the repository.
