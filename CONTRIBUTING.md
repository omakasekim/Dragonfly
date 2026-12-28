# Changing Dragonfly

Fixes and improvements are welcome. Before you work on something big,
[open an issue](https://github.com/omakasekim/Dragonfly/issues/new/choose) and say what you have in mind.

**The license concerns you too.** What you send becomes part of Dragonfly under its license, [MITNC-1.0](LICENSE). Its second
condition says that the source code must not be given to Claude. So please do not work on Dragonfly with Claude Code, or with
another product that uses Claude.

## Build and test

You need [Rust](https://rustup.rs) (1.90 or newer), a C compiler for SQLite, and on Linux the C++ library of GCC 13 or newer.
DuckDB is not compiled: `scripts/duckdb.sh` fetches the official library of a release, checks its hash and puts it into
`.duckdb/`.

```sh
scripts/duckdb.sh
cargo build
cargo test             # needs no network: everything happens in a made-up world
scripts/gate.sh        # everything that has to be right; --help explains the parts
```

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) says which part does what.

## What belongs to a change

- A test that fails without it. For a check, one that tries to cheat it.
- For a number, a second way to compute it: by hand, or with exact fractions in another language, as
  `data/fixtures/world/make.py` does. A wrong number that looks right is the worst bug there is.
- The document that describes what you changed, and an entry under "Unreleased" in [CHANGELOG.md](CHANGELOG.md).
- After a change of the dependencies: run `scripts/gen-notices.py`.

What a result does not know has to be said in the result. A change that turns "unknown" into a number needs an argument why
that is right, in the document of the stage.

Data of others do not belong into the repository, not even a small piece for a test. The crosswalks in `data/crosswalks` are the
exception: each names its source and the licence that allows it. Make up what a test needs.
