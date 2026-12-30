// SPDX-License-Identifier: MPL-2.0

//! Constructors: procedures the host names, whose calls are written down as
//! values. What a program can do with one is pass it around; what it can't
//! is make one another way, open it, change it or tell what is inside.

use ashilla::{DEFAULT_LIMITS, Data, Error, Host, Limits, Made, Package, transfer};

/// A package with the three constructors of a small score.
fn package() -> Package {
    let host = Host::new(std::env::temp_dir());
    let mut p = Package::new("score", &[], &host, DEFAULT_LIMITS).unwrap();
    p.constructor("bars", 1..).unwrap();
    p.constructor("times", 2..=2).unwrap();
    p.constructor("rest", 0..3).unwrap();
    p
}

fn made(d: Data) -> Made {
    match d {
        Data::Made(made) => *made,
        other => panic!("not made: {other}"),
    }
}

fn raised<T: std::fmt::Debug>(r: Result<T, Error>) -> String {
    match r {
        Err(Error::Raised(e)) => e,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_call_crosses_as_it_was_written() {
    let mut p = package();
    let bars = made(p.run("(bars (times 2 \"x...\") '(a 1/2))").unwrap());
    assert_eq!(bars.name, "bars");
    let times = made(bars.args[0].clone());
    assert_eq!(times.name, "times");
    assert_eq!(times.args, [Data::Int(2), Data::str("x...")]);
    assert_eq!(bars.args[1].to_string(), "(a 1/2)");
    // The inner call came first.
    assert_eq!((times.serial, bars.serial), (1, 2));
}

#[test]
fn only_the_number_of_arguments_is_checked() {
    let mut p = package();
    for (src, want) in [
        ("(bars)", "bars: expected at least 1 argument(s), got 0"),
        ("(times 1)", "times: expected 2 argument(s), got 1"),
        ("(times 1 2 3)", "times: expected 2 argument(s), got 3"),
        ("(rest 1 2 3)", "rest: expected 0 to 2 argument(s), got 3"),
    ] {
        assert_eq!(raised(p.run(src)), want);
        // An error like any other, in tail position or not.
        let caught = p.run(&format!("(try {src} (lambda (e) e))")).unwrap();
        assert_eq!(caught, Data::str(want));
    }
    for src in ["(rest)", "(rest 1 2)", "(times car (make-map))"] {
        assert!(matches!(p.run(src), Ok(Data::Made(_))), "{src}");
    }
}

/// It is a procedure: it can be passed, mapped, applied, and called last.
#[test]
fn a_constructor_is_a_procedure() {
    let mut p = package();
    let src = "(define (twice x) (times 2 x))
               (list (procedure? bars) bars (map twice '(1 2)) (apply bars '(1 2 3)) (twice 1))";
    assert_eq!(
        p.run(src).unwrap().to_string(),
        "(#t #<procedure> (#<times> #<times>) #<bars> #<times>)"
    );
    assert_eq!(p.run("(repr bars)"), Ok(Data::str("#<procedure bars>")));
    // The host may call one, or hold it.
    let bars = p.function("bars").unwrap();
    for made_by_host in [
        p.call("bars", &[Data::Int(1)]).unwrap(),
        p.call_value(&bars, &[Data::Int(1)]).unwrap(),
    ] {
        assert_eq!(made(made_by_host).args, [Data::Int(1)]);
    }
}

#[test]
fn a_value_says_only_what_made_it() {
    let mut p = package();
    let shown = p
        .run("(define v (times 2 \"secret\")) (repr (list v v))")
        .unwrap();
    assert_eq!(shown, Data::str("(#<times> #<times>)"));
    for test in [
        "null?",
        "pair?",
        "list?",
        "symbol?",
        "string?",
        "vector?",
        "map?",
        "procedure?",
        "boolean?",
        "number?",
        "integer?",
        "capability?",
        "not",
    ] {
        assert_eq!(p.run(&format!("({test} v)")), Ok(Data::Bool(false)));
    }
    // The same one is equal to itself, and to no other.
    let src = "(list (eq? v v) (equal? (list v) (list v))
                     (equal? v (times 2 \"secret\")) (eq? v (times 2 \"secret\")))";
    assert_eq!(p.run(src).unwrap().to_string(), "(#t #t #f #f)");
    assert_eq!(
        raised(p.run("(map-ref (make-map) v)")),
        "map-ref: map keys are booleans, numbers, symbols or strings, not #<times>"
    );
    assert_eq!(raised(p.run("(v)")), "not a procedure: #<times>");
}

/// What the front of a score can no longer have done to it.
#[test]
fn a_program_can_neither_forge_nor_change_one() {
    let mut p = package();
    p.run("(define v (times 2 \"x...\"))").unwrap();
    for src in [
        "(vector-set! v 0 3)",
        "(vector-fill! v 0)",
        "(vector-ref v 0)",
        "(vector-length v)",
        "(vector->list v)",
        "(car v)",
        "(cdr v)",
        "(length v)",
        "(map-ref v 0)",
        "(map-set! v 'name 1)",
        "(map-keys v)",
        "(apply list v)",
    ] {
        raised(p.run(src));
    }
    for src in [
        "(vector 'times 2 \"x...\")",
        "(list 'times 2 \"x...\")",
        "'#<times>",
        "(string->symbol \"#<times>\")",
        "(repr v)",
    ] {
        assert!(!matches!(p.run(src), Ok(Data::Made(_))), "{src}");
    }
    assert_eq!(made(p.run("v").unwrap()).args[0], Data::Int(2));
    // Its list of arguments isn't the one it was applied to.
    let v = p
        .run("(define l (list 2 \"x...\")) (apply times l)")
        .unwrap();
    assert_eq!(made(v).args, [Data::Int(2), Data::str("x...")]);
}

/// Nothing a program does gives it a constructor of its own, or changes one
/// for another part of it: a definition shadows it in the module.
#[test]
fn a_module_shadows_a_constructor_and_a_reload_brings_it_back() {
    let mut p = package();
    assert_eq!(
        p.run("(define (bars x) (list 'mine x)) (bars 1)")
            .unwrap()
            .to_string(),
        "(mine 1)"
    );
    assert!(matches!(p.reload("(bars 1)"), Ok(Data::Made(_))));
    // An error in the source leaves the shadowing out too.
    p.run("(define (bars x) x) (car 1)").unwrap_err();
    assert!(matches!(p.run("(bars 1)"), Ok(Data::Made(_))));
    assert!(matches!(p.run("(set! bars 1)"), Err(Error::Compile(_))));
}

/// `eval-in` shows the base library and what it is given, and no more.
#[test]
fn eval_in_sees_no_constructor_unless_given() {
    let mut p = package();
    for src in [
        "(eval-in '() \"(times 1 2)\")",
        "(eval-in '() \"(lambda () times)\")",
        "(eval-in '() \"(let ((f times)) f)\")",
        "(eval-in '() \"(eval-in '() \\\"times\\\")\")",
    ] {
        let e = p.run(src).unwrap_err().to_string();
        assert!(e.contains("unbound variable: times"), "{src}: {e}");
    }
    let given = p.run("(eval-in (list (cons 'two times)) \"(two 1 2)\")");
    assert_eq!(made(given.unwrap()).name, "times");
}

#[test]
fn a_name_is_one_the_language_leaves_free() {
    let mut p = package();
    for name in [
        "",
        " ",
        "a b",
        "a ",
        "(a)",
        "'a",
        "a;b",
        "1",
        "1/2",
        "#t",
        "\"a\"",
        "if",
        "else",
        "...",
        "define-syntax",
        "caps",
        "state",
        "car",
        "map",
        "+",
        "bars",
    ] {
        let refused = p.constructor(name, 1..);
        assert!(matches!(refused, Err(Error::Host(_))), "{name:?}");
    }
    #[allow(clippy::reversed_empty_ranges)]
    let empty = [3..=2, 1..=0];
    for range in empty {
        assert!(p.constructor("none", range).is_err());
    }
    assert!(p.constructor("none", ..0).is_err());
    for name in ["none", "%track", "λ", "track!"] {
        p.constructor(name, ..).unwrap();
        assert!(matches!(p.run(&format!("({name})")), Ok(Data::Made(_))));
    }
    // The base library is what it was.
    assert_eq!(p.run("(car (map + '(1)))"), Ok(Data::Int(1)));
    assert!(!p.base_names().contains(&"bars".to_string()));
}

#[test]
fn it_works_only_where_it_was_made() {
    let (mut p, mut other) = (package(), package());
    let v = p.run("(times 1 2)").unwrap();
    for d in [v.clone(), Data::List(vec![v.clone()])] {
        assert!(transfer(&d).is_err());
        for package in [&mut other, &mut p] {
            assert_eq!(
                package.call("list", std::slice::from_ref(&d)),
                Err(Error::Host(
                    "#<times> can't go into a package: it only comes out of one".into()
                ))
            );
        }
    }
    // A package without them has no such name.
    let host = Host::new(std::env::temp_dir());
    let mut plain = Package::load("plain", &[], "", &host).unwrap();
    assert_eq!(raised(plain.run("times")), "unbound variable: times");
}

/// The number grows with each call, and is the same each time a program runs.
#[test]
fn two_uses_are_told_apart_and_the_same_on_every_run() {
    let src = "(define a (times 1 2)) (list a a (times 1 2) (try (times 1) (lambda (e) 0)) (rest))";
    let mut p = package();
    let first = p.run(src).unwrap();
    let Data::List(items) = &first else {
        panic!("{first}");
    };
    let serial = |d: &Data| made(d.clone()).serial;
    let serials = [&items[0], &items[1], &items[2], &items[4]].map(serial);
    // The call that was refused made nothing.
    assert_eq!(serials, [1, 1, 2, 3]);
    let mut again = package();
    again.gc_stress(true);
    assert_eq!(again.run(src).unwrap(), first);
    // They go on in the next source.
    assert_eq!(made(p.run("(rest)").unwrap()).serial, 4);
}

/// Arguments are kept, and let go, like the items of a vector; a cycle can
/// only go through something mutable, and is collected and refused as such.
#[test]
fn made_values_are_collected() {
    let mut p = package();
    p.gc_stress(true);
    let kept = p
        .run("(let loop ((i 0) (v (rest))) (if (= i 40) v (loop (+ i 1) (times (list i) v))))")
        .unwrap();
    let mut inner = made(kept);
    for i in (0..40).rev() {
        assert_eq!(inner.args[0], Data::List(vec![Data::Int(i)]));
        inner = made(inner.args[1].clone());
    }
    let cycle = p.run("(let ((v (make-vector 1 0))) (vector-set! v 0 (bars v)) v)");
    assert_eq!(cycle, Err(Error::Host("too deep, or a cycle".into())));
    p.gc_stress(false);
    p.run("0").unwrap();
    p.collect_garbage();
    let (objects, used) = (p.objects(), p.memory_used());
    p.run("(let loop ((i 0)) (when (< i 100000) (let ((v (make-vector 1 0))) (vector-set! v 0 (bars v))) (loop (+ i 1))))")
        .unwrap();
    // The record of the calls is there until the next one.
    assert!(p.memory_used() > used + 100_000 * 16);
    p.run("0").unwrap();
    p.collect_garbage();
    assert_eq!(p.objects(), objects);
    assert!(p.memory_used() < used + 4096);
}

/// A call burns fuel for its arguments, and takes their memory first.
#[test]
fn a_call_is_charged_for_its_arguments() {
    let host = Host::new(std::env::temp_dir());
    let limits = Limits {
        memory: 4 << 20,
        ..DEFAULT_LIMITS
    };
    let mut p = Package::new("small", &[], &host, limits).unwrap();
    p.constructor("bars", ..).unwrap();
    p.run("(define l (vector->list (make-vector 20000 0)))")
        .unwrap();
    // `apply` burns some 20,000 to spread the list.
    p.set_fuel(30_000);
    assert_eq!(p.run("(begin (apply bars l) 0)"), Err(Error::OutOfFuel));
    p.set_fuel(100_000);
    assert_eq!(p.run("(begin (apply bars l) 0)"), Ok(Data::Int(0)));
    p.set_fuel(DEFAULT_LIMITS.fuel);
    let dropped = "(let loop () (bars 0 0) (loop))";
    p.set_fuel(500_000);
    assert_eq!(p.run(dropped), Err(Error::OutOfFuel));
    // Each holds the one before, and nothing can catch the end of it.
    let kept = "(let loop ((v 0)) (loop (try (bars v v) (lambda (e) 0))))";
    p.set_fuel(DEFAULT_LIMITS.fuel);
    assert_eq!(p.run(kept), Err(Error::OutOfMemory));
    assert_eq!(p.run("1"), Ok(Data::Int(1)));
}

/// An argument knows where it was written, however deep.
#[test]
fn places_go_through_a_made_value() {
    let mut p = package();
    let src = "(define line \"x...\")
               (define four (times 4 line))
               (list 'track (bars four (times (+ 1 1) \"o...\")) four)";
    p.run(src).unwrap();
    let at = |path: &[usize]| {
        let place = p.place(path)?;
        assert_eq!(place.source, p.source());
        Some(&src[place.start..place.end])
    };
    assert_eq!(at(&[1, 0, 0]), Some("4"));
    assert_eq!(at(&[1, 0, 1]), Some("\"x...\""));
    assert_eq!(at(&[1, 1, 1]), Some("\"o...\""));
    assert_eq!(at(&[2, 1]), Some("\"x...\""));
    // The value itself has none, nor what was computed, nor what isn't there.
    for path in [&[1][..], &[1, 0], &[1, 1, 0], &[1, 7], &[1, 0, 0, 0]] {
        assert_eq!(at(path), None, "{path:?}");
    }
}

// --- The calls of a run ---------------------------------------------------------

/// The calls in the last run: what each made, and the text at its place.
fn calls<'a>(p: &Package, src: &'a str) -> Vec<(String, Option<&'a str>)> {
    p.made()
        .map(|m| {
            let at = m.place.map(|at| {
                assert_eq!(at.source, p.source(), "{src}");
                &src[at.start..at.end]
            });
            (m.name.to_string(), at)
        })
        .collect()
}

#[test]
fn every_call_of_a_run_is_told_with_its_place() {
    let mut p = package();
    for (src, want) in [
        // Kept, dropped, inside another, and in tail position.
        (
            "(times 1 2) (bars (rest) 1)",
            &["(times 1 2)", "(rest)", "(bars (rest) 1)"][..],
        ),
        ("(define v (rest)) [rest 1]", &["(rest)", "[rest 1]"]),
        // Where the call is written, not where its function is called.
        (
            "(define (f x) (times 2 x)) (f 1) (f 2)",
            &["(times 2 x)", "(times 2 x)"],
        ),
        (
            "(let loop ((i 0)) (when (< i 2) (rest i) (loop (+ i 1))))",
            &["(rest i)", "(rest i)"],
        ),
        ("(map (lambda (x) (bars x)) '(1))", &["(bars x)"]),
        // A call by the base library is where that was called.
        ("(map bars '(1 2))", &["(map bars '(1 2))"; 2]),
        ("(length (map bars '(1)))", &["(map bars '(1))"]),
        ("(for-each bars '(1)) 0", &["(for-each bars '(1))"]),
        ("(apply bars '(1 2))", &["(apply bars '(1 2))"]),
        (
            "(map (lambda (l) (apply bars l)) '((1)))",
            &["(apply bars l)"],
        ),
        (
            "(eval-in (list (cons 'b bars)) \"(define (f) (b 1)) (+ 0 1) (f)\")",
            &["(eval-in (list (cons 'b bars)) \"(define (f) (b 1)) (+ 0 1) (f)\")"],
        ),
        ("(list 1 (try (raise 1) bars))", &["(try (raise 1) bars)"]),
        // Under another name.
        ("(define / bars) (/ 1 2)", &["(/ 1 2)"]),
        ("(define * bars) (* 1 2)", &["(* 1 2)"]),
        ("((if #t bars times) 1)", &["((if #t bars times) 1)"]),
        // One that is refused makes nothing.
        ("(try (times 1) (lambda (e) e)) (car '(1))", &[]),
    ] {
        p.reload(src).unwrap_or_else(|e| panic!("{src}: {e}"));
        let found: Vec<_> = calls(&p, src).into_iter().map(|(_, at)| at).collect();
        let want: Vec<_> = want.iter().map(|at| Some(*at)).collect();
        assert_eq!(found, want, "{src}");
    }
}

/// What a macro's template makes is at the macro's use, the outermost if one
/// uses another; what was given to the macro is where it was written.
#[test]
fn a_call_a_macro_makes_is_at_the_use_of_the_macro() {
    let mut p = package();
    p.run(
        "(define-syntax twice (syntax-rules () ((_ x) (bars (times 2 x)))))
         (define-syntax four (syntax-rules () ((_ x) (twice (times 2 x)))))
         (define-syntax call (syntax-rules () ((_ f . args) (f . args))))
         (define-syntax each (syntax-rules () ((_ (x ...)) (list (rest x) ...))))
         (define-syntax fun (syntax-rules () ((_ name) (define (name) (rest)))))",
    )
    .unwrap();
    for (src, want) in [
        (
            "(twice (rest))",
            &["(rest)", "(twice (rest))", "(twice (rest))"][..],
        ),
        ("(four 1)", &["(four 1)"; 3]),
        ("(call bars 1 2)", &["(call bars 1 2)"]),
        ("(call bars (rest))", &["(rest)", "(call bars (rest))"]),
        ("(length (each (1 2)))", &["(each (1 2))"; 2]),
        ("(fun f) (f)", &["(fun f)"]),
    ] {
        p.run(src).unwrap_or_else(|e| panic!("{src}: {e}"));
        let found: Vec<_> = calls(&p, src).into_iter().map(|(_, at)| at).collect();
        let want: Vec<_> = want.iter().map(|at| Some(*at)).collect();
        assert_eq!(found, want, "{src}");
    }
}

#[test]
fn the_calls_are_those_of_the_last_run() {
    let mut p = package();
    let first = "(define (f) (rest)) (times 1 2) (times 3 4)";
    p.run(first).unwrap();
    let serials = |p: &Package| p.made().map(|m| m.serial).collect::<Vec<_>>();
    assert_eq!(serials(&p), [1, 2]);
    // The numbers are those in the result, and go on from run to run.
    let v = made(p.run("(rest) (car (list (bars 1) (rest)))").unwrap());
    assert_eq!(serials(&p), [3, 4, 5]);
    assert_eq!(v.serial, 4);
    assert_eq!(p.made().len(), 3);
    // A call in a function is in the source that defined it.
    p.call("f", &[]).unwrap();
    let place = p.made().next().unwrap().place.unwrap();
    assert_eq!(place.source, 1);
    assert_eq!(&first[place.start..place.end], "(rest)");
    // The host's own has none.
    p.call("bars", &[Data::Int(1)]).unwrap();
    assert_eq!(p.made().next().unwrap().place, None);
    // A run that fails tells what it made before.
    p.run("(rest) (times 1 2) (car 1)").unwrap_err();
    assert_eq!(calls(&p, "(rest) (times 1 2) (car 1)").len(), 2);
    p.run("1").unwrap();
    assert_eq!(p.made().len(), 0);
}

/// The record is charged before it grows: a program that makes values for
/// ever, and keeps none, ends at the limit and not past it.
#[test]
fn making_many_is_refused_at_the_limit() {
    let host = Host::new(std::env::temp_dir());
    let limits = Limits {
        memory: 2 << 20,
        ..DEFAULT_LIMITS
    };
    let mut p = Package::new("many", &[], &host, limits).unwrap();
    p.constructor("rest", ..).unwrap();
    p.collect_garbage();
    let before = p.memory_used();
    for src in [
        "(let loop () (rest) (loop))",
        "(let loop () (try (rest) (lambda (e) 0)) (loop))",
        "(define (f x) (rest) (f x)) (f 0)",
    ] {
        assert_eq!(p.run(src), Err(Error::OutOfMemory), "{src}");
        assert!(p.memory_used() <= limits.memory);
        // Most of the budget was the record, 16 bytes for each.
        let made = p.made().len();
        assert!(made * 16 > limits.memory / 4, "{made}");
        assert!(made * 16 <= limits.memory, "{made}");
        // It is given back at the next call.
        assert_eq!(p.run("1"), Ok(Data::Int(1)));
        p.collect_garbage();
        assert!(p.memory_used() < before + (64 << 10));
    }
}
