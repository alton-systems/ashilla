// SPDX-License-Identifier: MPL-2.0

//! The place a string or a number was written: which values have one, that
//! the host is told the right one, for a result and for an error, and that
//! nothing in the language can tell it is there.

use ashilla::{Data, Error, Host, Limits, Package, Place};

fn package() -> Package {
    Package::load_granted(
        "places",
        &[],
        vec![],
        "",
        &Host::new(std::env::temp_dir()),
        ashilla::DEFAULT_LIMITS,
    )
    .unwrap()
}

/// The text of `src` at the place of the value at `path` in the result.
fn at<'a>(p: &Package, src: &'a str, path: &[usize]) -> Option<&'a str> {
    let place = p.place(path)?;
    assert_eq!(place.source, p.source(), "{src}");
    Some(&src[place.start..place.end])
}

/// Runs each source, and compares the text its result was written as.
fn check(cases: &[(&str, Option<&str>)]) {
    let mut p = package();
    for (src, want) in cases {
        p.run(src).unwrap_or_else(|e| panic!("{src}: {e}"));
        assert_eq!(at(&p, src, &[]), *want, "{src}");
    }
}

#[test]
fn what_is_read_has_its_place() {
    check(&[
        ("  42 ", Some("42")),
        ("-7", Some("-7")),
        ("007", Some("007")),
        ("0.53", Some("0.53")),
        ("2/4", Some("2/4")),
        ("4/2", Some("4/2")),
        ("9223372036854775807", Some("9223372036854775807")),
        (r#" "x..." "#, Some(r#""x...""#)),
        (r#""""#, Some(r#""""#)),
        // Bytes, whatever is before it and in it.
        (
            r#"; ação é 😀
            "a\"é\n😀""#,
            Some(r#""a\"é\n😀""#),
        ),
        ("#| 1 |# '2", Some("2")),
        // Only strings and numbers have one.
        ("'a", None),
        ("#t", None),
        ("'(1 2)", None),
        ("(lambda () 1)", None),
    ]);
}

#[test]
fn it_goes_wherever_the_value_goes() {
    for literal in [r#""x . o .""#, "33", "0.53"] {
        for around in [
            "(define v @) v",
            "(define v @) (define w v) (let ((u w)) u)",
            "(let* ((v @) (w v)) w)",
            "(letrec ((v @)) v)",
            "(define (same x) x) (same @)",
            "((lambda xs (car xs)) @)",
            "(apply (lambda (a b) b) (list 1 @))",
            "(let loop ((n 0) (v @)) (if (= n 100) v (loop (+ n 1) v)))",
            "(let ((v #f)) (set! v @) v)",
            "(let ((v @)) ((lambda () v)))",
            "(define (make) (let ((v @)) (lambda () v))) ((make))",
            "(car '(@))",
            "(vector-ref #(@) 0)",
            "(map-set! state 'v @) (map-ref state 'v)",
            "(map-ref (make-map) 'none @)",
            "(fold (lambda (a b) b) '() (list @))",
            "(define-syntax twice (syntax-rules () ((_ e) (begin e e)))) (twice @)",
            "(define-syntax it (syntax-rules () ((_) @))) (it)",
            "(try (raise @) (lambda (e) e))",
            "(eval-in (list (cons 'v @)) \"v\")",
            "(cond (#f 0) (else (and #t (or #f @))))",
        ] {
            check(&[(&around.replace('@', literal), Some(literal))]);
        }
    }
}

#[test]
fn what_is_computed_has_none() {
    check(&[
        ("(+ 1 2)", None),
        ("(+ 1)", None),
        ("(* 1 1/2)", None),
        ("(abs 5)", None),
        ("(abs -5)", None),
        ("(min 1 2)", None),
        ("(quotient 7 2)", None),
        (r#"(string-append "a" "b")"#, None),
        (r#"(string-append "a")"#, None),
        (r#"(substring "abc" 0 3)"#, None),
        (r#"(string-length "abc")"#, None),
        (r#"(string->number "12")"#, None),
        (r#"(repr "a")"#, None),
        // Text a program reads is not the host's source.
        (r#"(eval-in '() "\"abc\"")"#, None),
        (r#"(eval-in '() "0.5")"#, None),
        // A map holds its keys by content, not the values given as keys.
        (
            r#"(let ((m (make-map))) (map-set! m "k" 1) (car (map-keys m)))"#,
            None,
        ),
        ("(try (car 5) (lambda (e) e))", None),
    ]);
}

#[test]
fn the_host_asks_by_position() {
    let mut p = package();
    let src = r#"(define groove "x . o .")
(define m (make-map))
(map-set! m "z" 0.5)
(map-set! m "b" '("deep"))
(list 'track groove (vector 1 (+ 1 1) groove) m)"#;
    let result = p.run(src).unwrap();
    let Data::List(items) = &result else {
        panic!("{result}");
    };
    // The map's entries are in the order the host gets them.
    assert!(matches!(&items[3], Data::Map(e) if e[0].0 == Data::str("b")));
    for (path, want) in [
        (&[1][..], Some("\"x . o .\"")),
        (&[2, 0], Some("1")),
        (&[2, 1], None),
        (&[2, 2], Some("\"x . o .\"")),
        (&[3, 0, 0], Some("\"deep\"")),
        (&[3, 1], Some("0.5")),
        // No value has a place there, or there is no value.
        (&[], None),
        (&[0], None),
        (&[2], None),
        (&[4], None),
        (&[2, 3], None),
        (&[3, 2], None),
        (&[1, 0], None),
        (&[usize::MAX], None),
    ] {
        assert_eq!(at(&p, src, path), want, "{path:?}");
    }
    // It is one string, wherever it went.
    assert_eq!(p.place(&[1]), p.place(&[2, 2]));
}

#[test]
fn it_says_which_source() {
    let mut p = package();
    assert_eq!(p.source(), 1);
    p.run("(define a \"one\") (map-set! state 'kept 1.5)")
        .unwrap();
    p.run("(define (both) (list a \"two\" (map-ref state 'kept)))")
        .unwrap();
    // One that fails counts too: what it left in the state came from it.
    let failed = "(map-set! state 'late 7) (car '())";
    p.run(failed).unwrap_err();
    p.run("(").unwrap_err();
    assert_eq!(p.source(), 5);
    assert_eq!(p.version(), 3);

    p.call("both", &[]).unwrap();
    let sources = [0, 1, 2].map(|i| p.place(&[i]).unwrap().source);
    assert_eq!(sources, [2, 3, 2]);
    // The state outlives a reload; so does the place, in the old source.
    p.reload("(define (kept) (list (map-ref state 'kept) (map-ref state 'late)))")
        .unwrap();
    p.call("kept", &[]).unwrap();
    assert_eq!(p.place(&[0]).unwrap().source, 2);
    let late = p.place(&[1]).unwrap();
    assert_eq!((late.source, &failed[late.start..late.end]), (4, "7"));
}

#[test]
fn only_the_last_result_is_there_to_ask_about() {
    let mut p = package();
    assert_eq!(p.place(&[]), None);
    p.run("(define (same x) x) 5").unwrap();
    assert!(p.place(&[]).is_some());
    // What the host passes in was read from nowhere.
    p.call("same", &[Data::Int(5)]).unwrap();
    assert_eq!(p.place(&[]), None);
    p.call("same", &[Data::str("a")]).unwrap();
    assert_eq!(p.place(&[]), None);
    p.run("5").unwrap();
    p.run("(car 1)").unwrap_err();
    assert_eq!(p.place(&[]), None);
    assert!(p.error_place().is_some());
    p.run("5").unwrap();
    assert_eq!(p.error_place(), None);
    // A collection between the two doesn't take it away.
    p.gc_stress(true);
    p.run("(list \"a\" 1/2)").unwrap();
    p.collect_garbage();
    assert!(p.place(&[0]).is_some() && p.place(&[1]).is_some());
}

#[test]
fn an_error_says_where_its_value_was_written() {
    let mut p = package();
    for (src, want) in [
        (
            "(define gain \"loud\") (define (up x) (+ x 1)) (up gain)",
            Some("\"loud\""),
        ),
        ("(string-length 5)", Some("5")),
        ("(car 1/2)", Some("1/2")),
        ("(vector-ref (vector 1 2) 9)", Some("9")),
        ("(/ 1 0)", Some("0")),
        ("(modulo 7 0.0)", Some("0.0")),
        ("(\"f\" 1)", Some("\"f\"")),
        ("(map-ref (make-map) \"k\")", Some("\"k\"")),
        ("(raise \"stop\")", Some("\"stop\"")),
        // `error`: what it is about, or else the message.
        (
            "(define bar \"x . .\") (error \"short bar:\" 'snare bar)",
            Some("\"x . .\""),
        ),
        ("(error \"no bars\")", Some("\"no bars\"")),
        ("(error \"length\" (+ 1 2))", Some("\"length\"")),
        // Through a handler that raises what it got.
        ("(try (raise 5) (lambda (e) (raise e)))", Some("5")),
        // The value was computed, or it is no string or number.
        ("(car (+ 1 2))", None),
        ("(car '())", None),
        ("(* 9223372036854775807 2)", None),
        ("(string-length (string-length \"abc\"))", None),
        ("nothing", None),
        // A handler gets a message, which is a new string.
        ("(try (car 5) (lambda (e) (raise e)))", None),
        // Not run at all.
        ("(+ 1", None),
        ("(if)", None),
    ] {
        p.run(src).expect_err(src);
        let place = p.error_place();
        assert_eq!(place.map(|a| &src[a.start..a.end]), want, "{src}");
        assert!(place.is_none_or(|a| a.source == p.source()), "{src}");
    }
    // The message is the one it always was.
    assert_eq!(
        p.run("(car 5)"),
        Err(Error::Raised("car: expected a pair, got 5".into()))
    );
    // An error the package handled is no error of the call.
    p.run("(try (car 5) (lambda (e) 1))").unwrap();
    assert_eq!(p.error_place(), None);
}

/// Programs can't tell two values apart by where they were written.
#[test]
fn a_program_cannot_see_a_place() {
    let mut p = package();
    for (a, b) in [("7", "7"), ("7", "007"), ("0.5", "1/2"), ("\"a\"", "\"a\"")] {
        let computed = format!("(car (list {b}))");
        for b in [b, &computed, "(string->number \"7\")"] {
            if b.contains("->") && a != "7" {
                continue;
            }
            let src = format!(
                "(define a {a}) (define b {b}) (define m (make-map)) (map-set! m a 'found)
                 (list (equal? a b) (equal? (list a) (list b)) (equal? (vector a) (vector b))
                       (map-ref m b #f) (equal? (repr a) (repr b))
                       (or (string? a) (eq? a b)))"
            );
            assert_eq!(
                p.run(&src).unwrap().to_string(),
                "(#t #t #t found #t #t)",
                "{src}"
            );
        }
    }
    // A macro's literal matches the same one written elsewhere.
    let src = "(define-syntax is (syntax-rules () ((_ 1) 'one) ((_ \"a\") 'a) ((_ 0.5) 'half)))
               (list (is 1) (is \"a\") (is 1/2))";
    assert_eq!(p.run(src).unwrap().to_string(), "(one a half)");
    // Nothing in the base library speaks of them.
    for name in p.base_names() {
        assert!(
            !name.contains("place") && !name.contains("source"),
            "{name}"
        );
    }
}

/// A place is of one package's sources. What crosses to another is data.
#[test]
fn a_place_does_not_cross_to_another_package() {
    let (mut a, mut b) = (package(), package());
    b.run("(define (same x) x)").unwrap();
    let data = ashilla::transfer(&a.run("'(\"a\" 1)").unwrap()).unwrap();
    assert!(a.place(&[0]).is_some());
    b.call("same", std::slice::from_ref(&data)).unwrap();
    assert_eq!((b.place(&[0]), b.place(&[1])), (None, None));
}

/// An editor reloads at every keystroke: places leave nothing behind.
#[test]
fn reloading_for_ever_takes_no_more_memory() {
    let mut p = package();
    let source = format!(
        "(define song '({})) song",
        "\"x . o .\" 33 0.53 ".repeat(200)
    );
    let settled = |p: &mut Package| {
        p.reload(&source).unwrap();
        assert_eq!(p.place(&[599]).map(|a| a.source), Some(p.source()));
        p.collect_garbage();
        p.memory_used()
    };
    let first = settled(&mut p);
    for _ in 0..500 {
        p.reload(&source).unwrap();
    }
    assert_eq!(settled(&mut p), first);
}

/// The last result is kept, and charged, until the next call.
#[test]
fn a_result_is_let_go_at_the_next_call() {
    let limits = Limits {
        memory: 4 << 20,
        ..ashilla::DEFAULT_LIMITS
    };
    let host = Host::new(std::env::temp_dir());
    let mut p = Package::load_granted("big", &[], vec![], "", &host, limits).unwrap();
    // Most of the budget each time, with the copy for the host.
    for _ in 0..10 {
        p.run("(make-vector 75000 \"a\")").unwrap();
        assert!(p.memory_used() > 1 << 20);
        assert!(p.place(&[74_999]).is_some());
    }
    p.run("1").unwrap();
    p.collect_garbage();
    assert!(p.memory_used() < 1 << 20);
}

/// Past the 16 MiB a place counts there is none, rather than a wrong one.
#[test]
fn far_into_a_long_source_there_is_no_place() {
    let mut p = package();
    let near = format!("{}'(12 \"ab\")", " ".repeat((1 << 24) - 100));
    p.run(&near).unwrap();
    assert_eq!(at(&p, &near, &[0]), Some("12"));
    assert_eq!(at(&p, &near, &[1]), Some("\"ab\""));
    let far = format!("{}'(12 \"ab\")", " ".repeat(1 << 24));
    p.run(&far).unwrap();
    assert_eq!((p.place(&[0]), p.place(&[1])), (None, None));
    // Nor for a number of more than 255 digits.
    p.run(&format!("{}1", "0".repeat(255))).unwrap();
    assert_eq!(p.place(&[]), None);
    p.run(&format!("{}1", "0".repeat(254))).unwrap();
    let source = p.source();
    assert_eq!(
        p.place(&[]),
        Some(Place {
            source,
            start: 0,
            end: 255
        })
    );
}
