# Evidence: what an official document says

Everything that Dragonfly computes begins with a shock: this country does this to that one, for these goods, this high, from this
day. It is accepted only if the program finds the evidence again, in a document that it has fetched itself from an official list
or journal. Whoever proposes a shock may have made it up, or may repeat what a web page has told it to write. So nobody has to
believe the proposal, and least of all a language model.

## The documents

| Kind | Which | How they are read |
| --- | --- | --- |
| Lists of names | OFAC of the United States (the SDN list and the consolidated one), European Union, United Kingdom | the whole file of the publisher; where it lies is asked anew each time |
| Journals | [Federal Register](https://www.federalregister.gov/) | its open interface, and the full text as XML |
| | [Official Journal of the European Union](https://eur-lex.europa.eu/) | the catalogue and the text in the store of the Publications Office |

Each document stays in the data folder under its SHA-256, with address and day. Their terms are in [sources](sources.md).

## Looking something up

`dragonfly find` and the tool `verify_policy_registry` take a name or a number for a list. For a journal they take the number of
a notice, a code of goods with 4 or 6 digits, or words.

**A name matches exactly, or not at all.** Capitals, spaces and signs that nobody sees do not count; everything else does. If the
name is not there, the match is `null`. Names that are only alike stand beside it under `near`, with the reason: another script, another
transliteration, look-alike letters, accents, the order of the words, a legal form such as LLC, a typing error, or an alias that the list
itself calls weak. None of them is ever counted as a match.

- A match has the list, the number of the entry, the date of the list and the SHA-256 of its file.
- `null` means: not on this list, under this name. It does not mean that there are no sanctions.
- The same name does not prove that it is the same person or firm.
- If an entry was added, changed or removed since the edition before, the answer says so.

**A notice comes back with the shocks that it bears out**, each ready to be accepted as it stands, and with the reasons why
nothing else can be claimed. Later documents that amend, suspend or end it are listed too, as far as the journal names them.

A question may cost time: a journal is asked at most 24 times and at most 5 new notices are read. If something was left out, the
answer says what.

## What a shock has to show

`dragonfly shock` and the tool `emit_policy_shock` open the stored document and look for each field of the shock.

| Field | What has to be found |
| --- | --- |
| `evidence` | The document with this address and this SHA-256, fetched by this program. An address alone proves nothing |
| `quote` | These words, letter by letter, five at least. They have to show the words that lay the measure down |
| `source_country` | The country whose journal or list it is. An act of the Union is one of `EU`, and not of a member |
| `target_country` | The sentence that lays the measure down names it. A member does not stand for the Union, nor the Union for a member |
| `instrument` | What the sentence does: a duty, a ban or a licence, on imports or on exports |
| `hs_codes` | Each code stands in the sentence or in the list that belongs to it, and in no exception. The edition of the codes is the one in which the notice was printed |
| `magnitude` | How much comes on top of the duty of the day before. "Raised to 100 percent" is not 100 percent more, and can only be `not_stated` |
| `timestamp_utc` | The day on which this measure begins for these goods, as it is written and not counted from another day, and nothing suspended, ended or changed it before |

What makes a quote worthless although its words are there: the sentence only proposes, reports, denies, suspends or makes an
exception; or it only mentions a measure while it orders something else, as in "goods for which a licence is required shall be
reported from July 1". The reasons that a notice gives for itself bind nobody and prove nothing: the recitals of a regulation, and
whatever stands before "do proclaim".

**The rest of the notice counts too.** Nothing is taken from a notice that itself suspends, ends or puts off a measure beyond the
day. Nor for goods or for a country of which another sentence says that they are free, that their rate is another one, or that
theirs begins later. What it says under a condition ("only if they contain ...") is kept with the shock. If a measure ends one day, a
note says so.

A shock without a rate (`not_stated`) says in its `conditions` which rates the notice does name.

## The answer

**`verified`**: the notice names all of it.

**`verified_with_open_exceptions`**: the notice speaks of "all products" or "all countries" and does not name yours. The exceptions
that it makes in words are kept with the shock as `conditions`. Everything computed from it holds only if none of them covers the
goods, and every report says so. If the goods, their heading or their chapter stand anywhere else in the notice, this way is
closed. Whoever builds on the library can close it altogether (`Rules { blanket: false }`).

**`refused`**: with the field, the reason, and what would help.

`confidence` puts the kinds of evidence in an order. The numbers are not measured, and they are no probabilities:

| | |
| --- | --- |
| 0.95 | The notice names country, goods, day and measure |
| 0.8 | It names only some of the goods under a code of six digits, or takes some out |
| 0.7 | It speaks of all goods, or of all countries |
| 0.5 | Of both |
| 0.3 | Only a name on a list. Which goods that touches is an assumption |

## What "accepted" does not mean

- **Not that the measure still applies.** Checked is what a document says on its date. Later documents are shown if the journal
  knows them. Courts, and announcements outside of the journal, are not looked at.
- **Not that all goods under a code are touched.** Journals name goods with 8 or 10 digits, and the model counts with 6.
- **Not that no exception in words covers the goods.** "Processors are exempt" names no code. If that stands in the same section as the
  measure, a note tells it; elsewhere it can be overlooked.
- **Not that the measure has the effect that is computed.** That is a matter for the [method](method.md).

## What is refused although it may be true

The program refuses what it cannot read or does not understand. As far as we know, this is what it cannot do:

- **Lists of goods that are printed as pictures**, as in many annexes of the Federal Register. The answer says how many pages of a
  notice are pictures. The same list often stands in the official tariff schedule, but its server refuses programs.
- **Goods in words**, or by the numbers of the control list (ECCN), for which there is no official table to customs codes.
- **Measures that say how high only in another document**, and rates that stand in a text beside a table of countries.
- **Duties that are not only a part of the value**, such as 40 euros a tonne: only `not_stated`. The same goes for duties that are
  raised from one rate to another, that are a part of another duty or of the value of some content, and for a number that is only
  a bound ("not exceeding 25 percent").
- **Duties that end, quotas, and closed straits**: no shock at all.
- **Orders against dumping and subsidies of the United States**, which are worded in another way.
- **Unusual wording.** A sentence that the program does not know lays nothing down. One that lays two measures down is read with the
  country of the first.
- **A notice that ends something else as well.** Whether it ends the claimed measure or another one, the program cannot always tell.
- **A measure that began more than a month before its notice.** Then another document has laid it down.
- **Texts beyond all measure**: more than 50,000 paragraphs or 500 annexes. The largest real one we met has 2,285 paragraphs.

A second duty on all goods beside the one on yours is not added up; it is written into the conditions.

Not found by a code, but by their number: notices that print goods as pictures, name them in words or by a whole chapter, or
speak of all goods. The catalogue of the Union can only be searched for words in titles.

**Which edition of the codes?** The one that was in the tariff on the day on which the notice was printed. The United States took
over the edition of 2022 only on 27 January 2022 (87 FR 4704), that of 2012 on 3 February 2012 (77 FR 76300), that of 2007 on
3 February 2007 (72 FR 33246) and that of 2002 on 10 January 2002 (68 FR 18319). For everybody else we take the 1st of January.

## How it was checked

- [The trial](gate-trial/README.md): 96 claims about 40 real notices, most of them false in one way.
- Tests that try to cheat: invented and cut quotes, true quotes from another notice, letters from other alphabets, exceptions,
  neighbours in a table, days of something else, and texts that tell the reader what to write.
- Notices, quotes and the answers of the journals, damaged at random 26,000 times each: nothing crashed, hung, or got through.
- The three lists were read a second time by a script in Python that shares nothing with the program: the same 19,635 entries of
  OFAC, 8,009 of the Union and 6,478 of the United Kingdom.
