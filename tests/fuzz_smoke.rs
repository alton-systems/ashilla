// SPDX-License-Identifier: MPL-2.0

//! A fuzz run that fits in `cargo test`: generated source, from random
//! bytes and from random sequences of the language's own tokens, read,
//! compiled and run with small budgets. Nothing may panic; everything
//! must come back as a value or an error, and the engine must keep
//! working. The libFuzzer targets in `fuzz/` run the same entry points
//! for as long as one likes.

use std::collections::BTreeMap;

use ashilla::{Data, Effect, Error, Event, Host, Limits, Package, check_selections, read_only};

mod generate;
use generate::{
    Gen, add_constructors, buffer_call, builtins, constructor_call, constructor_calls_are_right,
    copy_is_within_its_charge, form, made_values_stay_apart, number, numbers_are_reduced, pick,
    places_are_right, shared,
};

/// The words that aren't functions of the base library.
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
    "caps",
    "state",
    ";",
    "\n",
    " ",
];

#[derive(Default, Debug)]
struct Outcomes {
    ok: usize,
    /// How many of those gave a rational.
    rationals: usize,
    /// How many values of constructors were in them.
    made: usize,
    /// How many calls of constructors had a place.
    calls: usize,
    /// How many places of results, and of errors, were checked.
    places: usize,
    error_places: usize,
    syntax: usize,
    compile: usize,
    raised: usize,
    limits: usize,
    host: usize,
}

/// The sources a package was given, and another package to read again what
/// a place in them points at.
struct Sources {
    given: Vec<String>,
    reader: Package,
}

impl Sources {
    /// `first` is what the package was loaded with.
    fn new(first: &str) -> Sources {
        let host = Host::new(std::env::temp_dir());
        Sources {
            given: vec![first.to_string()],
            reader: Package::load("reader", &[], "", &host).unwrap(),
        }
    }
}

fn run_one(p: &mut Package, src: &str, sources: &mut Sources, seen: &mut Outcomes) {
    sources.given.push(src.to_string());
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = read_only(src);
        p.run(src)
    }));
    if let Ok(result) = &r {
        seen.calls += constructor_calls_are_right(p, result.as_ref().ok(), &sources.given);
        let places = places_are_right(p, result.as_ref().ok(), &sources.given, &mut sources.reader);
        match result {
            Ok(_) => seen.places += places,
            Err(_) => seen.error_places += places,
        }
    }
    match r {
        Err(_) => panic!("panicked on {src:?}"),
        Ok(Ok(value)) => {
            assert!(numbers_are_reduced(&value), "{src:?} gave {value}");
            copy_is_within_its_charge(p, &value);
            seen.made += made_values_stay_apart(&value, &mut sources.reader);
            seen.ok += 1;
            seen.rationals += usize::from(matches!(value, Data::Ratio(_)));
        }
        Ok(Err(Error::Syntax(_))) => seen.syntax += 1,
        Ok(Err(Error::Compile(_))) => seen.compile += 1,
        Ok(Err(Error::Raised(_))) => seen.raised += 1,
        Ok(Err(Error::OutOfFuel | Error::OutOfMemory | Error::Interrupted)) => seen.limits += 1,
        Ok(Err(Error::Host(_))) => seen.host += 1,
        Ok(Err(Error::Internal(e))) => panic!("internal error {e} on {src:?}"),
    }
}

#[test]
fn every_builtin_is_in_the_words() {
    let host = Host::new(std::env::temp_dir());
    let p = Package::load("words", &[], "", &host).unwrap();
    let mut words = builtins().to_vec();
    words.sort();
    assert_eq!(words, p.base_names(), "fuzz/words.dict is out of date");
}

#[test]
fn generated_source_never_panics() {
    let host = Host::new(std::env::temp_dir());
    let limits = Limits {
        memory: 1 << 20,
        fuel: 200_000,
    };
    let mut p = Package::load_granted("fuzz", &[], vec![], "", &host, limits).unwrap();
    add_constructors(&mut p);
    let mut g = Gen::random(0x5eed);
    let cases = if cfg!(debug_assertions) {
        3_000
    } else {
        30_000
    };
    let mut seen = Outcomes::default();
    let mut sources = Sources::new("");
    for _ in 0..cases {
        let n = 1 + g.below(40);
        let src: String = match g.below(5) {
            0 => {
                let bytes: Vec<u8> = (0..n).map(|_| g.next() as u8).collect();
                String::from_utf8_lossy(&bytes).into_owned()
            }
            1 => (0..n)
                .map(|_| match g.below(6) {
                    0 | 1 => pick(&mut g, builtins()).to_string(),
                    2 => number(&mut g),
                    _ => pick(&mut g, TOKENS).to_string(),
                })
                .collect::<Vec<_>>()
                .join(" "),
            2 => constructor_call(&mut g, 3),
            _ => (0..1 + g.below(3))
                .map(|_| form(&mut g, 5))
                .collect::<Vec<_>>()
                .join(" "),
        };
        run_one(&mut p, &src, &mut sources, &mut seen);
    }
    println!("{seen:?}");
    // Generated forms reach the compiler and the VM, not only the reader.
    assert!(
        seen.ok > cases / 50
            && seen.rationals > 0
            && seen.made > cases / 100
            && seen.calls > cases / 20
            && seen.places > cases / 100
            && seen.error_places > cases / 300
            && seen.raised > cases / 20
            && seen.limits > 0,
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

/// The buffer functions, on a buffer with text and selections in it. A
/// form that asks for something wrong is refused, and leaves the buffer
/// as sound as one that is performed.
#[test]
fn generated_buffer_calls_leave_the_buffer_sound() {
    let limits = Limits {
        memory: 1 << 20,
        fuel: 200_000,
    };
    let mut g = Gen::random(0xb0ffe5);
    let cases = if cfg!(debug_assertions) {
        2_000
    } else {
        20_000
    };
    let mut seen = Outcomes::default();
    let setup = "(define buf (map-ref caps 'buffer)) (define own (map-ref caps 'own))";
    let mut sources = Sources::new(setup);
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
            setup,
            &host,
            limits,
        )
        .unwrap();
        sources.given = vec![setup.to_string()];
        let mut names = p.base_names();
        names.retain(|n| n.starts_with("buffer-"));
        for name in &names {
            used.entry(name.clone()).or_default();
        }
        for _ in 0..1 + g.below(6) {
            let name = &names[g.below(names.len())];
            let src = buffer_call(&mut g, name);
            let before = host.buffer(id);
            run_one(&mut p, &src, &mut sources, &mut seen);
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

/// Values that share their parts, whose copy for the host may be far larger
/// than they are: each is handed over within its charge, or refused.
#[test]
fn shared_values_cross_within_their_charge() {
    let host = Host::new(std::env::temp_dir());
    let limits = Limits {
        memory: 1 << 20,
        fuel: 200_000,
    };
    let mut g = Gen::random(0x5a4ed);
    let cases = if cfg!(debug_assertions) { 300 } else { 3_000 };
    let mut seen = Outcomes::default();
    for _ in 0..cases {
        let mut p = Package::load_granted("fuzz", &[], vec![], "", &host, limits).unwrap();
        add_constructors(&mut p);
        run_one(&mut p, &shared(&mut g), &mut Sources::new(""), &mut seen);
        assert!(p.memory_used() <= limits.memory);
    }
    println!("{seen:?}");
    assert!(
        seen.ok > cases / 10 && seen.limits > cases / 10 && seen.made > cases,
        "{seen:?}"
    );
}

/// The programs the libFuzzer targets start from still run as they are, and
/// use every buffer function.
#[test]
fn the_fuzz_seeds_use_every_buffer_function() {
    let mut unused: Vec<String> = Vec::new();
    let mut performed: Vec<&str> = Vec::new();
    for entry in std::fs::read_dir("fuzz/seeds").unwrap() {
        let path = entry.unwrap().path();
        let host = Host::new(std::env::temp_dir());
        let id = host.new_buffer("one\ntwo\r\n");
        let mut p = Package::load_granted(
            "fuzz",
            &[Effect::BufferEdit, Effect::BufferOpen],
            vec![("buffer", host.buffer_cap(id)), ("own", host.open_cap())],
            "",
            &host,
            ashilla::DEFAULT_LIMITS,
        )
        .unwrap();
        add_constructors(&mut p);
        if let Err(e) = p.run(&std::fs::read_to_string(&path).unwrap()) {
            panic!("{}: {e}", path.display());
        }
        unused = p.base_names();
        performed.extend(host.log().iter().filter_map(|event| match event {
            Event::Used {
                op, allowed: true, ..
            } => Some(*op),
            _ => None,
        }));
    }
    unused.retain(|n| n.starts_with("buffer-") && !performed.contains(&n.as_str()));
    assert!(unused.is_empty(), "no seed uses {unused:?}");
}
