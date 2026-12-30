# CLAUDE.md — ashilla

@AGENTS.md

Rules for whoever works in this repository, people or AI.

Ashilla is the language of [ae](https://github.com/alton-systems/ae)'s
light packages, and any program may embed it. Why it exists and what was
decided is ae's
[ADR 0025](https://github.com/alton-systems/ae/blob/main/docs/decisions/0025-ashilla-for-the-light-tier.md):
don't reopen a decision without discussing it.

## Where things are

```
src/reader.rs, expand.rs, compile.rs   # text to bytecode; macros are templates
src/vm.rs, heap.rs, value.rs           # the machine, and the gate that charges memory
src/place.rs       # where a string or a number was written, for the host only
src/number.rs      # integers and exact rationals: reading, arithmetic, printing
src/builtins.rs, prelude.ashl          # the base library
src/host.rs        # every effect: capabilities, revocation, the log, `Effects`
src/package.rs     # one engine as the host sees it; budgets, the watchdog
src/repl.rs, locate.rs                 # a line; the expression at a cursor
examples/repl.rs   # the REPL, and the smallest whole host
tests/, benches/, fuzz/
docs/language.md   # the language; docs/report.md: the tests and the reasons
skills/ashilla/    # the skill; tests/docs.rs runs its code
```

## Fixed decisions

- **No dependencies**, `std` only, and `#![forbid(unsafe_code)]`
  (`deny.toml`, in CI). It never depends on ae or on any program that
  embeds it: what is theirs comes in through `Host` and `Effects`.
- **Every effect goes through `Host::invoke`**, with a capability. No
  name, builtin or global gives authority.
- **Memory is charged before it is allocated**, through the heap's gate.
  A builtin's temporaries come from `Heap::buf` and `Heap::text`, and it
  burns fuel in proportion to its work, before the work.
- **Nothing in the language catches** the interrupt, or running out of
  fuel or memory.
- **The language stays small.** Every builtin is part of the security
  surface: a new one, a new special form or a new effect is a decision for
  the author, recorded in an amendment to ADR 0025.
- **Nothing visible comes from a `HashMap`'s order.** Sort first.

## Rules of work

- Before each commit: `cargo fmt`, `cargo clippy --all-targets -- -D
  warnings`, `cargo test`.
- **New state goes into the fuzzer in the same pull request**: a special
  form, an effect or a kind of value goes into the generator the fuzzers
  share (`tests/generate/`), a builtin into `fuzz/words.dict` (a test
  fails without it), and the targets in `fuzz/` get whatever else they need to
  reach it: a capability, a seed. A bug the fuzzer finds is committed
  with its input as a test.
- A new way for a package to reach something gets an attack in
  `tests/attacks.rs` or `tests/capabilities.rs`; whatever grows with what
  a package does gets a row in `tests/real_heap.rs` or
  `tests/real_heap_peak.rs`.
- A change to the language changes `docs/language.md`, and the skill if it
  says otherwise, in the same commit.
- Each change on a branch, with a pull request. Never push to `main` nor
  merge your own: the author does.
- Commits are small and signed off (`git commit -s`; CI checks it).
  Commits, code, comments and docs in English.
- Every file of code or configuration starts with
  `SPDX-License-Identifier: MPL-2.0` (CI checks it). Never copy code from
  ae, which is GPL.
- **Never build in `/tmp`, nor write large files there**: on the author's
  machine it is RAM. Use `target/`.
- Simple, readable code over clever code. Nothing for a future step.

## With ae

ae pins a commit of this repository. A change to the language lands here
first, with its tests; then a pull request in ae moves the pin. ae's
`CONTRIBUTING.md` says how to work on both at once. A commit that ae pins
must stay on `main`: never rewrite `main`.
