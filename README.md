# Ashilla

A small Lisp for extending a program from the inside: `.ashl` files that
run in your process, reach only what you hand them, and can be stopped at
any moment. In safe Rust, with no dependencies. It was made for the
[ae](https://github.com/alton-systems/ae) editor, and knows nothing of it.

```scheme
(define (prepend text)
  (let* ((buf (map-ref caps 'buffer))         ; a capability, given by the host
         (read (buffer-read buf)))            ; (version text)
    (buffer-edit buf (car read) (list (list 0 0 text)))))
```

- **Capabilities.** A package has no `open` and no `require`. Every effect
  takes a capability: a value that only the host makes, that can be
  narrowed and revoked, and whose every use is checked and recorded.
- **Limits.** Fuel, memory and time have budgets, and nothing in the
  language can catch running out of them.
- **Live.** The host replaces a package's code while it runs. Its state stays.

## Embedding it

```toml
ashilla = { git = "https://github.com/alton-systems/ashilla", rev = "..." }
```

```rust
use std::time::Duration;
use ashilla::{DEFAULT_LIMITS, Data, Effect, Host, Package};

let host = Host::new(".");                    // its files: this directory
let buffer = host.new_buffer("world");
let mut package = Package::load_granted(
    "greeter",
    &[Effect::BufferEdit],                    // what it declares
    vec![("buffer", host.buffer_cap(buffer))], // what it gets, in `caps`
    r#"(define (greet who)
         (let ((buf (map-ref caps 'buffer)))
           (buffer-edit buf (car (buffer-read buf)) (list (list 0 0 who)))))"#,
    &host,
    DEFAULT_LIMITS,
).unwrap();
let run = package.with_budget(Duration::from_secs(1), |p| {
    p.call("greet", &[Data::str("hello, ")])
});
run.value.unwrap();
assert_eq!(host.buffer(buffer).1, "hello, world");
```

A program with buffers, files and permissions of its own implements
`Effects` and lends it for a call, with `Host::lend`. Build it with
`panic = "unwind"` (the default), so that a bug in the VM ends the call and
not your program.

## Where a value was written

A string or a number that was read from source keeps the place it was read
from, through `define`, `let`, calls and lists. A program can't see it. The
host asks for it, by the position of the value in the last result, or for the
value the last error is about:

```rust
use ashilla::{Data, Host, Package};

let mut package = Package::load("score", &[], "", &Host::new(".")).unwrap();
let source = r#"(define groove "x . o .")
(list 'steps groove (string-append groove " x"))"#;
package.run(source).unwrap();
let place = package.place(&[1]).unwrap();     // item 1 of the list
assert_eq!(&source[place.start..place.end], r#""x . o .""#);
assert_eq!(package.place(&[2]), None);        // it was computed

let source = r#"(define gain "loud") (+ gain 1)"#;
package.run(source).unwrap_err();
let place = package.error_place().unwrap();
assert_eq!(&source[place.start..place.end], r#""loud""#);
assert_eq!(place.source, package.source());   // in the last source it was given
```

## The REPL

`cargo run --example repl -- FILE.ashl` loads files, then evaluates each
line you type. In your own program, `ashilla::repl::eval` does one line,
with the package's authority and no more.

## More

[The language](docs/language.md) ·
[how it was tested, and against which attacks](docs/report.md) ·
[for AI agents](AGENTS.md) · [contributing](CONTRIBUTING.md)

Young, and not yet reviewed by anyone outside the project: don't run code
you don't trust in it. [MPL-2.0](LICENSE): any program may embed it, and
changes to its own files stay open.
