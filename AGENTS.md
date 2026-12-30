# Working with this repository

Ashilla is a small Lisp that runs inside another program. It is not
Scheme, Clojure or Emacs Lisp, so read the skill before you write any.

| To write | Read |
|---|---|
| Ashilla code (`.ashl` files) | [skills/ashilla/SKILL.md](skills/ashilla/SKILL.md) |
| A Rust program that embeds Ashilla | [README.md](README.md), then [examples/repl.rs](examples/repl.rs), and `tests/lend.rs` for a program with buffers of its own |
| The language or its VM (`src/`) | [CLAUDE.md](CLAUDE.md), then the [report](docs/report.md)'s section on what you change |

There is nothing to install but Rust: `cargo run --example repl` is the
language, and `cargo test` checks everything.
