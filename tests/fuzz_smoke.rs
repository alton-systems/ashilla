// SPDX-License-Identifier: MPL-2.0

//! A fuzz run that fits in `cargo test`: generated source, from random
//! bytes and from random sequences of the language's own tokens, read,
//! compiled and run with small budgets. Nothing may panic; everything
//! must come back as a value or an error, and the engine must keep
//! working. The libFuzzer targets in `fuzz/` run the same entry points
//! for as long as one likes.

use std::collections::BTreeMap;

use ashilla::{Data, Effect, Error, Event, Host, Limits, Package, check_selections, read_only};

struct Gen(u64);

impl Gen {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const TOKENS: &[&str] = &[
    "(",
    "(",
    "(",
    ")",
    ")",
    ")",
    "[",
    "]",
    "'",
    ".",
    "#(",
    "\"s\"",
    "\"\\\"",
    "0",
    "1",
    "-1",
    "9223372036854775807",
    "#t",
    "#f",
    "x",
    "f",
    "l",
    "...",
    "_",
    "quote",
    "if",
    "define",
    "set!",
    "lambda",
    "let",
    "let*",
    "letrec",
    "begin",
    "cond",
    "else",
    "and",
    "or",
    "when",
    "unless",
    "define-syntax",
    "syntax-rules",
    "try",
    "car",
    "cdr",
    "cons",
    "list",
    "apply",
    "map",
    "vector",
    "make-vector",
    "vector-set!",
    "make-map",
    "map-set!",
    "string-append",
    "codes->string",
    "eval-in",
    "raise",
    "error",
    "read-file",
    "narrow",
    "buffer-read",
    "buffer-selections",
    "buffer-line-count",
    "buffer-line-of",
    "buffer-line",
    "buffer-edit",
    "buffer-open",
    "caps",
    "state",
    "repr",
    "equal?",
    "+",
    "*",
    "quotient",
    ";",
    "\n",
    " ",
];

const ATOMS: &[&str] = &[
    "0",
    "1",
    "-1",
    "9223372036854775807",
    "#t",
    "#f",
    "\"s\"",
    "'x",
    "'()",
    "x",
    "f",
    "l",
    "caps",
    "state",
    "car",
    "cdr",
    "cons",
    "list",
    "apply",
    "map",
    "vector",
    "make-vector",
    "vector-set!",
    "vector-ref",
    "make-map",
    "map-set!",
    "map-ref",
    "string-append",
    "codes->string",
    "eval-in",
    "raise",
    "error",
    "read-file",
    "narrow",
    "buffer-read",
    "buffer-selections",
    "buffer-line-count",
    "buffer-line-of",
    "buffer-line",
    "buffer-edit",
    "buffer-open",
    "repr",
    "equal?",
    "+",
    "*",
    "quotient",
    "length",
    "reverse",
    "((lambda (f) (f f)) (lambda (f) (f f)))",
    "(let l ((v '())) (l (cons v v)))",
];
const HEADS: &[&str] = &[
    "if",
    "define",
    "set!",
    "lambda",
    "let",
    "let*",
    "letrec",
    "begin",
    "cond",
    "and",
    "or",
    "when",
    "unless",
    "try",
    "quote",
    "define-syntax",
    "syntax-rules",
    "else",
    "...",
    "_",
];

/// A balanced form: mostly well formed, so it reaches the compiler and
/// the VM.
fn form(g: &mut Gen, depth: usize) -> String {
    if depth == 0 || g.below(3) == 0 {
        return ATOMS[g.below(ATOMS.len())].to_string();
    }
    let head = if g.below(2) == 0 {
        HEADS[g.below(HEADS.len())].to_string()
    } else {
        form(g, depth - 1)
    };
    let args: Vec<String> = (0..g.below(4)).map(|_| form(g, depth - 1)).collect();
    format!("({head} {})", args.join(" "))
}

#[derive(Default, Debug)]
struct Outcomes {
    ok: usize,
    syntax: usize,
    compile: usize,
    raised: usize,
    limits: usize,
    host: usize,
}

fn run_one(p: &mut Package, src: &str, seen: &mut Outcomes) {
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = read_only(src);
        p.run(src)
    }));
    match r {
        Err(_) => panic!("panicked on {src:?}"),
        Ok(Ok(_)) => seen.ok += 1,
        Ok(Err(Error::Syntax(_))) => seen.syntax += 1,
        Ok(Err(Error::Compile(_))) => seen.compile += 1,
        Ok(Err(Error::Raised(_))) => seen.raised += 1,
        Ok(Err(Error::OutOfFuel | Error::OutOfMemory | Error::Interrupted)) => seen.limits += 1,
        Ok(Err(Error::Host(_))) => seen.host += 1,
        Ok(Err(Error::Internal(e))) => panic!("internal error {e} on {src:?}"),
    }
}

#[test]
fn generated_source_never_panics() {
    let host = Host::new(std::env::temp_dir());
    let limits = Limits {
        memory: 1 << 20,
        fuel: 200_000,
    };
    let mut p = Package::load_granted("fuzz", &[], vec![], "", &host, limits).unwrap();
    let mut g = Gen(0x5eed);
    let cases = if cfg!(debug_assertions) {
        3_000
    } else {
        30_000
    };
    let mut seen = Outcomes::default();
    for _ in 0..cases {
        let n = 1 + g.below(40);
        let src: String = match g.below(4) {
            0 => {
                let bytes: Vec<u8> = (0..n).map(|_| g.next() as u8).collect();
                String::from_utf8_lossy(&bytes).into_owned()
            }
            1 => (0..n)
                .map(|_| TOKENS[g.below(TOKENS.len())])
                .collect::<Vec<_>>()
                .join(" "),
            _ => (0..1 + g.below(3))
                .map(|_| form(&mut g, 5))
                .collect::<Vec<_>>()
                .join(" "),
        };
        run_one(&mut p, &src, &mut seen);
    }
    println!("{seen:?}");
    // Generated forms reach the compiler and the VM, not only the reader.
    assert!(
        seen.ok > cases / 50 && seen.raised > cases / 20 && seen.limits > 0,
        "{seen:?}"
    );
    // The generated code may have redefined anything in its module;
    // a reload starts the module over.
    p.reload("(define (two) (+ 1 1))").unwrap();
    assert_eq!(p.call("two", &[]), Ok(Data::Int(2)));
    assert!(p.memory_used() <= 1 << 20);
}

// --- Buffers ------------------------------------------------------------------

const TEXTS: &[&str] = &["", "a", "one\ntwo\r\n", "\n\n", "é😀\r\nação"];

fn pick<'a>(g: &mut Gen, from: &[&'a str]) -> &'a str {
    from[g.below(from.len())]
}

/// A byte offset or a line number: mostly a small one, that may be in
/// range; sometimes one that can't be, or no number at all.
fn offset(g: &mut Gen) -> String {
    match g.below(20) {
        0 => pick(g, &["-1", "9223372036854775807", "-9223372036854775808"]).into(),
        1 => form(g, 2),
        _ => g.below(8).to_string(),
    }
}

fn text(g: &mut Gen) -> String {
    match g.below(12) {
        0 => form(g, 2),
        _ => pick(
            g,
            &[
                "\"\"",
                "\"x\"",
                "\"é\"",
                "\"😀\"",
                "\"\\n\"",
                "\"two\\r\\nlines\"",
            ],
        )
        .into(),
    }
}

/// `(list item ...)`, of up to `most` items; sometimes no list.
fn list_of(g: &mut Gen, most: usize, item: impl Fn(&mut Gen) -> String) -> String {
    if g.below(20) == 0 {
        return form(g, 2);
    }
    let items: Vec<String> = (0..g.below(most + 1)).map(|_| item(g)).collect();
    format!("(list {})", items.join(" "))
}

/// A call of the buffer function `name`, in its own shape, with
/// arguments that are mostly right.
fn buffer_call(g: &mut Gen, name: &str) -> String {
    let right = if name == "buffer-open" { "own" } else { "buf" };
    let cap = match g.below(10) {
        0 => pick(g, &["own", "buf", "0"]),
        _ => right,
    };
    let args = match name {
        "buffer-selections" | "buffer-line-count" => String::new(),
        "buffer-line-of" | "buffer-line" => offset(g),
        "buffer-read" if g.below(2) == 0 => String::new(),
        "buffer-read" => format!("{} {}", offset(g), offset(g)),
        "buffer-open" => format!("{} {}", text(g), text(g)),
        "buffer-edit" => {
            let version = match g.below(8) {
                0 => offset(g),
                _ => "(car (buffer-selections buf))".into(),
            };
            let changes = list_of(g, 2, |g| {
                format!("(list {} {} {})", offset(g), offset(g), text(g))
            });
            let selections = match g.below(2) {
                0 => String::new(),
                _ => list_of(g, 2, |g| format!("(list {} {})", offset(g), offset(g))),
            };
            format!("{version} {changes} {selections}")
        }
        _ => panic!("{name} is new: give it a shape here"),
    };
    format!("({name} {cap} {args})")
}

/// The buffer functions, on a buffer with text and selections in it. A
/// form that asks for something wrong is refused, and leaves the buffer
/// as sound as one that is performed.
#[test]
fn generated_buffer_calls_leave_the_buffer_sound() {
    let limits = Limits {
        memory: 1 << 20,
        fuel: 200_000,
    };
    let mut g = Gen(0xb0ffe5);
    let cases = if cfg!(debug_assertions) {
        2_000
    } else {
        20_000
    };
    let mut seen = Outcomes::default();
    // How often each function was performed, and refused by the host.
    let mut used: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for _ in 0..cases {
        // A host and a package of its own, so that a case that fails
        // does it alone.
        let host = Host::new(std::env::temp_dir());
        let start = pick(&mut g, TEXTS);
        let id = host.new_buffer(start);
        let ends: Vec<usize> = (0..=start.len())
            .filter(|at| start.is_char_boundary(*at))
            .collect();
        let selections: Vec<_> = (0..1 + g.below(3))
            .map(|_| (ends[g.below(ends.len())], ends[g.below(ends.len())]))
            .collect();
        host.set_selections(id, selections.clone()).unwrap();
        let mut p = Package::load_granted(
            "fuzz",
            &[Effect::BufferEdit, Effect::BufferOpen],
            vec![("buffer", host.buffer_cap(id)), ("own", host.open_cap())],
            "(define buf (map-ref caps 'buffer)) (define own (map-ref caps 'own))",
            &host,
            limits,
        )
        .unwrap();
        let mut names = p.base_names();
        names.retain(|n| n.starts_with("buffer-"));
        for name in &names {
            used.entry(name.clone()).or_default();
        }
        for _ in 0..1 + g.below(6) {
            let name = &names[g.below(names.len())];
            let src = buffer_call(&mut g, name);
            let before = host.buffer(id);
            run_one(&mut p, &src, &mut seen);
            let (version, text) = host.buffer(id);
            let case = format!("{src:?}, on {before:?}, from {start:?} {selections:?}");
            assert_eq!(version as usize, host.history(id).len(), "{case}");
            assert!(version > before.0 || text == before.1, "{case}");
            if let Err(e) = check_selections(&text, &host.selections(id)) {
                panic!("{e}: {case}, now {text:?}");
            }
            assert!(p.memory_used() <= limits.memory, "{case}");
        }
        for event in host.log() {
            if let Event::Used { op, allowed, .. } = event {
                let count = used.entry(op.to_string()).or_default();
                *(if allowed { &mut count.0 } else { &mut count.1 }) += 1;
            }
        }
    }
    println!("{seen:?}\n{used:?}");
    for (name, (performed, refused)) in &used {
        assert!(*performed > 0 && *refused > 0, "{name}: {used:?}");
    }
}
