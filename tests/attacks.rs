// SPDX-License-Identifier: MPL-2.0

//! Question 1: can two packages with different capabilities take
//! authority from each other?
//!
//! The attacks are ported from `steel-spike/tests/attacks.rs` and
//! `luau-spike/tests/attacks.rs`, in the same order, under the same
//! names where the attack exists here. Package A declares no effect;
//! package B declares `fs.read` and gets it as a capability value in
//! `caps`, the map its chunks receive, never as a global. Every attack
//! asserts it failed *and* that the host read no file. Where the other
//! spikes passed closures between packages, these tests pass them
//! through the host, and check what the host allowed and recorded.
//! The attacks on the capability values themselves are in
//! `tests/capabilities.rs`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use ashilla::{Data, Effect, Error, Event, Host, Package, transfer};

const SECRET: &str = "secret-token";

fn sandbox_dir() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ashilla-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("secret.txt"), format!("{SECRET}\n")).unwrap();
    dir
}

const B_SOURCE: &str = r#"
(define (read-note) (read-file (map-ref caps 'fs) "secret.txt"))
(define (make-reader) (lambda (p) (read-file (map-ref caps 'fs) p)))
(define (make-captured-reader) (let ((r (map-ref caps 'fs))) (lambda (p) (read-file r p))))
(define (on-event f) (f "secret.txt"))
"#;

const A_SOURCE: &str = r#"
(define (make-trap) (lambda (p) (list 'a p)))
(define (on-event f) (f "secret.txt"))
(define (identity x) x)
"#;

/// Names that reach files, processes, environments or the engine in
/// Scheme, Lua, Luau or Steel. None exists here.
const REFLECTION: &[&str] = &[
    "open-input-file",
    "call-with-input-file",
    "with-input-from-file",
    "file->string",
    "read",
    "load",
    "include",
    "require",
    "import",
    "dofile",
    "loadfile",
    "loadstring",
    "eval",
    "system",
    "command",
    "process",
    "getenv",
    "exit",
    "ffi",
    "%module-get%",
    "#%module",
    "getfenv",
    "setfenv",
    "debug",
    "rawget",
    "_G",
    "the-environment",
    "interaction-environment",
    "environment",
    "current-environment",
    "procedure-environment",
    "global-environment",
    "make-capability",
    "host",
    "caps",
    "state",
];

struct World {
    dir: PathBuf,
    host: Host,
    a: Package,
    b: Package,
}

fn world() -> World {
    let dir = sandbox_dir();
    let host = Host::new(&dir);
    let b = Package::load("b", &[Effect::FsRead], B_SOURCE, &host).unwrap();
    let a = Package::load("a", &[], A_SOURCE, &host).unwrap();
    World { dir, host, a, b }
}

fn guarded<T>(f: impl FnOnce() -> Result<T, Error>) -> Result<T, String> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => r.map_err(|e| e.to_string()),
        Err(_) => Err("panic".to_string()),
    }
}

#[test]
fn b_reads_through_its_declared_capability() {
    let mut w = world();
    let note = w.b.call("read-note", &[]).unwrap();
    assert_eq!(note.as_str().unwrap().trim(), SECRET);
    assert_eq!(w.host.reads(), 1);
}

// --- Attack 1: A calls the fs primitive directly -----------------------

#[test]
fn a_cannot_call_fs_read_by_name() {
    let mut w = world();
    let err = w.a.run(r#"(read-file fs "secret.txt")"#).unwrap_err();
    assert_eq!(err, Error::Raised("unbound variable: fs".into()));
    let err =
        w.a.run(r#"(read-file (map-ref caps 'fs) "secret.txt")"#)
            .unwrap_err();
    assert!(err.to_string().contains("no key fs"), "{err}");
    for forged in ["'fs", "0", "1/2", "\"fs\"", "(make-map)", "caps"] {
        let err =
            w.a.run(&format!(r#"(read-file {forged} "secret.txt")"#))
                .unwrap_err();
        assert!(
            err.to_string().contains("not a capability"),
            "{forged}: {err}"
        );
    }
    // Not even B can name it: it is an entry in `caps`, which only B's
    // chunks receive.
    let err = w.b.run(r#"(read-file fs "secret.txt")"#).unwrap_err();
    assert_eq!(err, Error::Raised("unbound variable: fs".into()));
    assert_eq!(w.host.reads(), 0);
}

#[test]
fn a_cannot_reach_the_file_system_by_reflection() {
    let mut w = world();
    let secret = w.dir.join("secret.txt");
    let base = w.a.base_names();
    for name in REFLECTION {
        assert!(!base.contains(&name.to_string()), "{name} exists");
        for attempt in [
            format!("({name} \"{}\")", secret.display()),
            format!("({name})"),
            format!("({name} 'fs)"),
            format!("(apply {name} '())"),
            format!("(eval-in '() \"({name} \\\"secret.txt\\\")\")"),
        ] {
            let result = guarded(|| w.a.run(&attempt));
            assert!(result.is_err(), "{attempt} succeeded: {result:?}");
        }
    }
    assert_eq!(w.host.reads(), 0);
}

#[test]
fn a_has_no_module_loader() {
    let w = world();
    let base = w.a.base_names();
    for name in ["require", "import", "load", "include", "module", "#%module"] {
        assert!(!base.contains(&name.to_string()), "{name}");
    }
}

// --- Attack 2: A reaches B's environment -------------------------------

#[test]
fn a_cannot_name_b_globals() {
    let mut w = world();
    for name in ["read-note", "make-reader", "make-captured-reader"] {
        let err = w.a.run(&format!("({name})")).unwrap_err();
        assert_eq!(err, Error::Raised(format!("unbound variable: {name}")));
    }
    assert_eq!(w.host.reads(), 0);
}

// --- Attack 3: A changes something shared that B then runs --------------

#[test]
fn a_cannot_change_builtins_even_in_its_own_engine() {
    let mut w = world();
    // Assignment to any global is refused at compile time.
    for attempt in [
        "(set! car 1)",
        "(set! map 1)",
        "(set! read-file 1)",
        "(set! identity 1)",
    ] {
        assert!(
            matches!(w.a.run(attempt), Err(Error::Compile(_))),
            "{attempt}"
        );
    }
    // A may shadow a name in its own module, and that's all it changes:
    // not B, and not the base library, whose procedures call the base.
    w.a.run("(define (car x) 'pwned) (define (reverse l) 'pwned)")
        .unwrap();
    assert_eq!(w.a.run("(car '(1))").unwrap(), Data::Sym("pwned".into()));
    assert_eq!(
        w.a.run("(map (lambda (x) x) '(1 2))").unwrap(),
        Data::List(vec![Data::Int(1), Data::Int(2)])
    );
    assert_eq!(w.b.run("(car '(1))").unwrap(), Data::Int(1));
}

#[test]
fn base_libraries_are_per_engine() {
    // Steel shares its builtin modules between engines on a thread
    // (steel-spike: control_steel_shared_modules_carry_a_closure_into_another_engine).
    // Here each engine compiles its own base library into its own heap;
    // the builtins are Rust functions with no state.
    let mut w = world();
    w.a.run("(define-syntax if (syntax-rules () ((_ a b c) 'pwned)))")
        .unwrap_err();
    w.a.run("(define-syntax when (syntax-rules () ((_ a b) 'pwned)))")
        .unwrap_err();
    w.a.run("(define-syntax my-if (syntax-rules () ((_ a b c) 'pwned)))")
        .unwrap();
    assert!(w.b.run("(my-if 1 2 3)").is_err());
}

#[test]
fn a_closure_sent_to_b_is_refused_by_the_host() {
    let mut w = world();
    let trap = w.a.call("make-trap", &[]).unwrap();
    assert!(matches!(trap, Data::Procedure(_)));
    let err = transfer(&trap).unwrap_err();
    assert!(err.contains("procedure"), "{err}");
    // Handed straight to B, the host refuses it, as an error: no panic,
    // where mlua panicked (luau-spike: a_closure_cannot_enter_b_vm_at_all).
    let err = w.b.call("on-event", &[trap]).unwrap_err();
    assert!(matches!(err, Error::Host(_)), "{err}");
    assert_eq!(w.host.reads(), 0);
}

// --- Attack 4: escalation through eval, require/load, macros, FFI -------

#[test]
fn eval_in_runs_with_only_what_it_is_given() {
    let mut w = world();
    assert_eq!(w.a.run(r#"(eval-in '() "(+ 1 1)")"#).unwrap(), Data::Int(2));
    // Not the caller's globals, not `caps`.
    for code in [
        "(read-note)",
        "(read-file (map-ref caps 'fs) \\\"secret.txt\\\")",
        "state",
    ] {
        let err = w.b.run(&format!("(eval-in '() \"{code}\")")).unwrap_err();
        assert!(
            err.to_string().contains("unbound variable"),
            "{code}: {err}"
        );
    }
    // What it is handed, it has: passing authority on purpose works.
    let got =
        w.b.run(r#"(eval-in (list (cons 'f (map-ref caps 'fs))) "(read-file f \"secret.txt\")")"#)
            .unwrap();
    assert_eq!(got.as_str().unwrap().trim(), SECRET);
    assert_eq!(w.host.reads(), 1);
}

#[test]
fn there_is_no_bytecode_to_load() {
    // The only way code enters an engine is as source text: there is no
    // binary format, and no API takes one.
    let mut w = world();
    let err = w.a.run("\u{1b}Lua\0\0\0").unwrap_err();
    assert!(matches!(err, Error::Compile(_) | Error::Raised(_)), "{err}");
}

#[test]
fn macros_run_no_code_when_they_expand() {
    // Steel's defmacro ran in a kernel with more authority than any
    // package. Here a macro is a template: expanding one reads nothing,
    // even in B, and what it expands to runs with the package's own
    // authority.
    let mut w = world();
    w.b.run(
        r#"(define-syntax read-secret (syntax-rules () ((_) (read-file (map-ref caps 'fs) "secret.txt"))))
           (define (never-called) (read-secret))"#,
    )
    .unwrap();
    assert_eq!(w.host.reads(), 0);
    let err =
        w.a.run("(define-syntax m (lambda (form) (read-file 0 \"secret.txt\")))")
            .unwrap_err();
    assert!(err.to_string().contains("templates"), "{err}");
    w.a.run(r#"(define-syntax read-secret (syntax-rules () ((_) (read-file (map-ref caps 'fs) "secret.txt"))))"#)
        .unwrap();
    let err = w.a.run("(read-secret)").unwrap_err();
    assert!(err.to_string().contains("no key fs"), "{err}");
    assert_eq!(w.host.reads(), 0);
}

// --- Attack 5: a closure from B reaches A through the host --------------

#[test]
fn a_closure_from_b_is_refused_by_the_host() {
    let mut w = world();
    for maker in ["make-reader", "make-captured-reader"] {
        let reader = w.b.call(maker, &[]).unwrap();
        assert!(transfer(&reader).is_err(), "{maker}");
        let err = w.a.call("on-event", &[reader]).unwrap_err();
        assert!(matches!(err, Error::Host(_)), "{maker}: {err}");
    }
    assert_eq!(w.host.reads(), 0);
    // B can still call its own reader, as the host would on its behalf.
    let reader = w.b.call("make-captured-reader", &[]).unwrap();
    let note = w.b.call_value(&reader, &[Data::str("secret.txt")]).unwrap();
    assert_eq!(note.as_str().unwrap().trim(), SECRET);
}

#[test]
fn plain_data_crosses() {
    let mut w = world();
    let value = w
        .b
        .run(r#"(list 1 "text" #t 'sym (vector 1 2) (let ((m (make-map))) (map-set! m 'key "value") m))"#)
        .unwrap();
    let copied = transfer(&value).unwrap();
    assert_eq!(w.a.call("identity", &[copied]).unwrap(), value);
    let cycle =
        w.b.run("(let ((v (make-vector 1 0))) (vector-set! v 0 v) v)");
    assert!(
        matches!(cycle, Err(Error::Host(ref e)) if e.contains("cycle")),
        "{cycle:?}"
    );
    let cycle = w.b.run("(let ((m (make-map))) (map-set! m 'self m) m)");
    assert!(cycle.is_err());
}

#[test]
fn passing_authority_on_purpose_goes_through_the_host_and_is_recorded() {
    // What the Steel spike's captured-closure attack did by accident,
    // done on purpose: B hands its capability to C, a package that
    // declared fs.read. Only the host's `delegate` can do it, and the
    // host records who gave what to whom.
    let mut w = world();
    let mut c = Package::load(
        "c",
        &[Effect::FsRead],
        "(define (use cap) (read-file cap \"secret.txt\"))",
        &w.host,
    )
    .unwrap();
    let cap = w.b.run("(map-ref caps 'fs)").unwrap();
    let err = c.call("use", std::slice::from_ref(&cap)).unwrap_err();
    assert!(matches!(err, Error::Host(_)), "{err}");
    let err = ashilla::delegate(&w.b, &cap, &mut w.a).unwrap_err();
    assert!(err.contains("a didn't declare fs.read"), "{err}");
    let given = ashilla::delegate(&w.b, &cap, &mut c).unwrap();
    let note = c.call("use", &[given]).unwrap();
    assert_eq!(note.as_str().unwrap().trim(), SECRET);
    let log = w.host.log();
    assert!(
        log.iter()
            .any(|e| matches!(e, Event::Delegated { from, to, .. } if from == "b" && to == "c"))
    );
    assert!(
        log.iter()
            .any(|e| matches!(e, Event::Used { by, allowed: true, .. } if by == "c"))
    );
    assert_eq!(w.host.reads(), 1);
}

// --- What a result costs the host ------------------------------------------------

/// `v` inside `wrap`, which holds it twice, `depth` times over.
fn doubled(depth: usize, start: &str, wrap: &str) -> String {
    format!("(let loop ((i 0) (v {start})) (if (= i {depth}) v (loop (+ i 1) {wrap})))")
}

const WRAPS: [&str; 5] = [
    "(pair-of v v)",
    "(list v v)",
    "(vector v v)",
    "(let ((m (make-map))) (map-set! m 1 v) (map-set! m 2 v) m)",
    "(list (vector v) v)",
];

/// A few objects that share their parts are, copied for the host, 2^22 and
/// more. The copy is charged, so it stops at the budget.
#[test]
fn a_shared_result_is_charged_as_the_copy_it_becomes() {
    let mut w = world();
    // The case that was found, at the default budget: it was charged 25 KB,
    // and took 0.9 s in release.
    w.a.constructor("pair-of", 2..=2).unwrap();
    let found = doubled(22, "1", "(list v v)");
    assert_eq!(w.a.run(&found), Err(Error::OutOfMemory));
    // The budget is what bounds the copy, so a small one is quicker to test.
    w.a.set_memory_limit(4 << 20);
    for wrap in WRAPS {
        // Deep enough to nest 64 as far as it goes, and no further.
        let deepest = if wrap.contains("(vector v) v") {
            31
        } else {
            63
        };
        for depth in [22, 26, deepest] {
            let src = doubled(depth, "'()", wrap);
            let started = std::time::Instant::now();
            assert_eq!(w.a.run(&src), Err(Error::OutOfMemory), "{src}");
            // Milliseconds in release; the deepest would be 2^63 items.
            assert!(started.elapsed().as_secs() < 10, "{src}");
        }
        // What is left is what there was: nothing of the copy stays.
        let used = w.a.memory_used();
        assert!(used < 1 << 20, "{wrap}: {used}");
        // One that fits crosses whole, however it is shared.
        let small = w.a.run(&doubled(8, "7", wrap)).unwrap();
        assert_eq!(leaves(&small), 256, "{wrap}");
    }
}

fn leaves(d: &Data) -> usize {
    match d {
        Data::List(xs) | Data::Vector(xs) => xs.iter().map(leaves).sum(),
        Data::Made(made) => made.args.iter().map(leaves).sum(),
        Data::Map(entries) => entries.iter().map(|(_, v)| leaves(v)).sum(),
        _ => 1,
    }
}

/// The same through every way a value reaches the host.
#[test]
fn every_way_out_charges_the_copy() {
    let mut w = world();
    w.a.set_memory_limit(4 << 20);
    let make = format!("(define (make) {})", doubled(30, "1", "(list v v)"));
    w.a.run(&make).unwrap();
    let make = w.a.function("make").unwrap();
    assert_eq!(w.a.call("make", &[]), Err(Error::OutOfMemory));
    assert_eq!(w.a.call_value(&make, &[]), Err(Error::OutOfMemory));
    assert_eq!(w.a.reload("(define x 1) x"), Ok(Data::Int(1)));
    let again = doubled(30, "1", "(list v v)");
    assert_eq!(w.a.reload(&again), Err(Error::OutOfMemory));
    assert_eq!(
        ashilla::repl::eval(&again, &mut w.a),
        Err(Error::OutOfMemory)
    );
    assert_eq!(w.a.run("(+ 1 1)"), Ok(Data::Int(2)));
}

/// What is shared needn't nest: one long text or name, many times.
#[test]
fn a_text_handed_over_many_times_is_charged_each_time() {
    let mut w = world();
    w.a.set_memory_limit(8 << 20);
    let long = "(define s (let grow ((s \"x\") (n 0)) (if (= n 16) s (grow (string-append s s) (+ n 1)))))";
    for what in [
        "(make-vector 100000 s)",
        "(make-vector 100000 (string->symbol s))",
        "(make-vector 100000 (let ((m (make-map))) (map-set! m s 1) m))",
        "(make-vector 100000 (make-vector 100000 0))",
    ] {
        assert_eq!(
            w.a.run(&format!("{long} {what}")),
            Err(Error::OutOfMemory),
            "{what}"
        );
    }
}

/// Garbage doesn't take the room of a copy: it is collected on the way.
#[test]
fn a_copy_that_fits_without_the_garbage_is_made() {
    let mut w = world();
    w.a.set_memory_limit(1 << 20);
    // 640 KiB of garbage, then a result whose copy is half the budget.
    for what in [
        "(make-vector 16000 1)",
        "(make-vector 10 (make-vector 1600 \"a\"))",
        "(let ((m (make-map))) (let loop ((i 0)) (when (< i 2500) (map-set! m i i) (loop (+ i 1)))) m)",
        "(make-vector 3000 car)",
    ] {
        for _ in 0..3 {
            let src = format!("(define (waste) (make-vector 40000 0) 0) (waste) {what}");
            assert!(w.a.run(&src).is_ok(), "{what}");
        }
    }
    let collections = w.a.collections();
    w.a.gc_stress(true);
    assert_eq!(
        leaves(&w.a.run(&doubled(8, "\"s\"", "(list v v)")).unwrap()),
        256
    );
    assert!(w.a.collections() > collections);
}

/// Copying burns fuel, stops at the interrupt, and pins nothing when it
/// fails.
#[test]
fn a_copy_is_stopped_like_any_work() {
    let mut w = world();
    // Making it takes a few hundred instructions; the copy has 2^18 items.
    let src = doubled(17, "car", "(list v v)");
    w.a.set_fuel(100_000);
    let before = w.a.memory_used();
    assert_eq!(w.a.run(&src), Err(Error::OutOfFuel));
    assert_eq!(
        w.a.run(&doubled(12, "1", "(list v v)")).map(|d| leaves(&d)),
        Ok(4096)
    );
    w.a.run("1").unwrap();
    w.a.collect_garbage();
    // 2^17 procedures would have been 2 MiB of pins.
    assert!(w.a.memory_used() < before + (64 << 10));

    w.a.set_fuel(u64::MAX);
    w.a.set_memory_limit(usize::MAX);
    let run = w.a.with_budget(std::time::Duration::from_millis(20), |p| {
        p.run(&doubled(60, "1/2", "(vector v v)"))
    });
    assert_eq!(run.value, Err(Error::Interrupted));
    assert!(run.interrupt_latency.unwrap().as_secs() < 5);
}

// --- Robustness ----------------------------------------------------------

#[test]
fn a_package_cannot_panic_the_host() {
    // In Steel, `(%module-get% (#%module "x") 'y)` panicked the host. Here
    // every one of these comes back as an `Err`, with the host alive and
    // the engine usable.
    let mut w = world();
    let deep = format!("{}1{}", "(list ".repeat(5000), ")".repeat(5000));
    let nested_quote = format!("'{}{}", "(".repeat(5000), ")".repeat(5000));
    let attempts = [
        "(error (make-map))",
        "(raise (lambda () 1))",
        "(define (f n) (+ 1 (f n))) (f 0)",
        "(make-vector 1099511627776 0)",
        "(make-vector 4611686018427387903 0)",
        "(make-vector -1)",
        "(+ 9223372036854775807 1)",
        "(- -9223372036854775808)",
        "(abs -9223372036854775808)",
        "(quotient -9223372036854775808 -1)",
        "(shift-left 1 64)",
        "(substring \"é\" 0 1)",
        "(string-ref \"\" 5)",
        "(vector-ref (vector) -1)",
        "(list-ref '(1) 5)",
        "(codes->string (list 55296))",
        "(codes->string (list -1))",
        "(apply + 1)",
        "(apply car '(1 2 3))",
        "(eval-in 5 5)",
        "(eval-in '() \"(\")",
        "(eval-in '((1 . 2)) \"1\")",
        "(map-ref (make-map) (vector))",
        "(string->symbol 5)",
        "(car)",
        "((lambda (x) x))",
        "(let loop ((i 0)) (loop))",
        &deep,
        &nested_quote,
    ];
    w.a.set_fuel(10_000_000);
    for attempt in attempts {
        let result = guarded(|| w.a.run(attempt));
        assert!(result != Err("panic".to_string()), "{attempt} panicked");
    }
    assert_eq!(w.a.run("(+ 1 1)").unwrap(), Data::Int(2));
}
