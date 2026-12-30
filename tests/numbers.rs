// SPDX-License-Identifier: MPL-2.0

//! Numbers: integers and exact rationals. What is read as one, what each
//! procedure answers, what overflows, and that nothing is ever rounded.

use std::cmp::Ordering;
use std::time::{Duration, Instant};

use ashilla::{Data, Error, Host, Limits, Package};

fn package() -> Package {
    Package::load("numbers", &[], "", &Host::new(std::env::temp_dir())).unwrap()
}

/// The written form of what `src` gives.
fn show(p: &mut Package, src: &str) -> String {
    p.run(src)
        .unwrap_or_else(|e| panic!("{src}: {e}"))
        .to_string()
}

fn check(cases: &[(&str, &str)]) {
    let mut p = package();
    for (src, want) in cases {
        assert_eq!(show(&mut p, src), *want, "{src}");
    }
}

fn fails(cases: &[(&str, &str)]) {
    let mut p = package();
    for (src, want) in cases {
        let error = p.run(src).expect_err(src).to_string();
        assert!(error.contains(want), "{src}: {error}, not {want}");
    }
}

#[test]
fn numbers_are_read_exactly() {
    check(&[
        ("0.53", "53/100"),
        ("-0.5", "-1/2"),
        ("+0.5", "1/2"),
        ("1/3", "1/3"),
        ("-1/3", "-1/3"),
        ("2/4", "1/2"),
        // A rational equal to an integer is that integer.
        ("4/2", "2"),
        ("0/5", "0"),
        ("1.0", "1"),
        ("-0.0", "0"),
        ("007.50", "15/2"),
        ("#(0.5 1/4)", "#(1/2 1/4)"),
        // As far as 64 bits go, on both sides.
        ("9223372036854775807/2", "9223372036854775807/2"),
        ("-9223372036854775808/3", "-9223372036854775808/3"),
        ("-9223372036854775808.0", "-9223372036854775808"),
        ("1/9223372036854775807", "1/9223372036854775807"),
        ("18446744073709551614/2", "9223372036854775807"),
        // Its size when written doesn't matter, only the number's.
        (
            "0.50000000000000000000000000000000000000000000000000",
            "1/2",
        ),
        (
            "0.00000000000000000021684043449710088680149056017398834228515625",
            "1/4611686018427387904",
        ),
    ]);
}

#[test]
fn what_only_looks_like_a_number_is_still_a_name() {
    let mut p = package();
    for name in [
        ".5", "5.", "-.5", "1e3", "1.5e3", "1/-2", "1/2/3", "1.2.3", "1.5/2", "1/2.5", "/", "+",
        "-", "1/", "/2", "33:3@110", "36:4~", "--1", "1_000", "0x10", "٣.٥",
    ] {
        assert_eq!(p.run(&format!("'{name}")), Ok(Data::Sym(name.into())));
        let as_text = format!("(string->number \"{name}\")");
        assert_eq!(p.run(&as_text), Ok(Data::Bool(false)), "{name}");
    }
    // The dot of a dotted pair isn't a point.
    assert_eq!(show(&mut p, "(repr '(1 . 2))"), "\"(1 . 2)\"");
    assert_eq!(show(&mut p, "(repr '(0.5 . 1/4))"), "\"(1/2 . 1/4)\"");
}

#[test]
fn a_number_that_does_not_fit_is_a_syntax_error() {
    let mut p = package();
    for (src, want) in [
        ("1/0", "a denominator can't be zero: 1/0 at byte 0"),
        ("(+ 1 0/0)", "0/0 at byte 5"),
        ("9223372036854775808", "integer out of range"),
        (
            "(list 1/9223372036854775808)",
            "number out of range: 1/9223372036854775808 at byte 6",
        ),
        ("9223372036854775807.5", "number out of range"),
        ("0.12345678901234567891", "number out of range"),
        (
            "0.3333333333333333333333333333333333333333",
            "number out of range",
        ),
        ("99999999999999999999999/3", "number out of range"),
        (
            "1/99999999999999999999999999999999999999999999",
            "number out of range",
        ),
    ] {
        match p.run(src) {
            Err(Error::Syntax(e)) => assert!(e.contains(want), "{src}: {e}"),
            other => panic!("{src}: {other:?}"),
        }
    }
}

#[test]
fn arithmetic_is_exact() {
    check(&[
        ("(= (+ 0.1 0.2) 0.3)", "#t"),
        ("(+ 1/2 1/3)", "5/6"),
        ("(+ 1/2 1/2)", "1"),
        ("(+ 1 1/2 0.25)", "7/4"),
        ("(- 1/2)", "-1/2"),
        ("(- 1 1/3 1/3)", "1/3"),
        ("(* 2/3 3/2)", "1"),
        ("(* 0.53 100)", "53"),
        ("(/ 1 2)", "1/2"),
        ("(/ 6 3)", "2"),
        ("(/ 1 -3)", "-1/3"),
        ("(/ 3)", "1/3"),
        ("(/ 1/3)", "3"),
        ("(/ 1 2 2 2)", "1/8"),
        ("(/ 0 5)", "0"),
        ("(/ -9223372036854775808 -9223372036854775808)", "1"),
        ("(abs -1/2)", "1/2"),
        ("(abs 1/2)", "1/2"),
        ("(min 1/2 1/3 1)", "1/3"),
        ("(max 0.5 2/3 0)", "2/3"),
        // How many times it goes, toward zero, and what is left: the
        // cycle a time is in, and where in it.
        ("(quotient 7/2 1)", "3"),
        ("(quotient -7/2 1)", "-3"),
        ("(quotient 1 1/3)", "3"),
        ("(remainder 7/2 1)", "1/2"),
        ("(remainder -7/2 1)", "-1/2"),
        ("(modulo 7/2 1)", "1/2"),
        ("(modulo -7/2 1)", "1/2"),
        ("(modulo 7/2 -1)", "-1/2"),
        ("(modulo 1.75 0.5)", "1/4"),
        ("(fold + 0 (map (lambda (n) (/ n 10)) '(1 2 3 4)))", "1"),
    ]);
    fails(&[
        ("(/ 1 0)", "/: division by zero"),
        ("(/ 0)", "/: division by zero"),
        ("(/ 1/2 0)", "/: division by zero"),
        ("(/ 1 2 0)", "/: division by zero"),
        ("(quotient 1/2 0)", "quotient: division by zero"),
        ("(modulo 1/2 0)", "modulo: division by zero"),
        ("(/)", "/: expected at least 1 argument"),
        ("(/ 'a)", "/: expected a number, got a"),
        ("(+ 1/2 \"1\")", "+: expected a number, got \"1\""),
        ("(bit-and 1/2 1)", "bit-and: expected an integer, got 1/2"),
        (
            "(vector-ref (vector 1 2) 1/2)",
            "vector-ref: expected an integer, got 1/2",
        ),
        ("(make-vector 0.5)", "make-vector: expected an integer"),
    ]);
}

#[test]
fn overflow_is_an_error_and_never_rounds() {
    fails(&[
        ("(* 1/9223372036854775807 1/2)", "*: rational overflow"),
        ("(+ 1/9223372036854775807 1/2)", "+: rational overflow"),
        ("(- 1/9223372036854775807 1/2)", "-: rational overflow"),
        ("(+ 9223372036854775807 1/2)", "+: rational overflow"),
        ("(/ 9223372036854775807/2 1/3)", "/: rational overflow"),
        (
            "(quotient 9223372036854775807 1/2)",
            "quotient: rational overflow",
        ),
        ("(- -9223372036854775808/3)", "-: rational overflow"),
        ("(abs -9223372036854775808/3)", "abs: rational overflow"),
        // Its denominator would be 2^63.
        ("(/ 1 -9223372036854775808)", "/: integer overflow"),
        ("(/ -9223372036854775808 -1)", "/: integer overflow"),
    ]);
    check(&[
        // What fits once it is reduced isn't one, however large on the way.
        ("(* 9223372036854775807/2 2/9223372036854775807)", "1"),
        (
            "(+ 9223372036854775806/9223372036854775807 1/9223372036854775807)",
            "1",
        ),
        ("(/ 2 -9223372036854775808)", "-1/4611686018427387904"),
        // The remainder on the way to it doesn't fit; it does.
        (
            "(modulo 3332216454/11 -716604255595154395/9223372036854775807)",
            "-52416192228447208/2070552906232704773",
        ),
        // Comparing never overflows.
        (
            "(< 9223372036854775806/9223372036854775807 1 9223372036854775807/9223372036854775806)",
            "#t",
        ),
        ("(< 4611686018427387903/9223372036854775807 1/2)", "#t"),
        (
            "(try (* 1/9223372036854775807 1/2) (lambda (e) 'caught))",
            "caught",
        ),
    ]);
}

#[test]
fn comparison_and_tests() {
    check(&[
        ("(= 1/2 0.5 2/4)", "#t"),
        ("(= 1/2 1)", "#f"),
        ("(< 1/3 0.34 1/2 1)", "#t"),
        ("(< -1/2 -1/3)", "#t"),
        ("(>= 1/2 0.5)", "#t"),
        ("(> 1 1/2 1/2)", "#f"),
        ("(number? 1/2)", "#t"),
        ("(integer? 1/2)", "#f"),
        ("(integer? 4/2)", "#t"),
        ("(symbol? '0.5)", "#f"),
        ("(symbol? '/)", "#t"),
        // A number has no identity of its own.
        ("(eq? 1/2 0.5)", "#t"),
        ("(eq? 1/2 1/3)", "#f"),
        ("(eq? 1/2 'x)", "#f"),
        ("(equal? '(1/2 #(0.25)) (list (/ 1 2) (vector 1/4)))", "#t"),
        ("(equal? 1/2 1)", "#f"),
        // It is true, like 0.
        ("(if 1/2 'yes 'no)", "yes"),
    ]);
}

#[test]
fn printing_is_a_fraction_and_a_decimal_is_asked_for() {
    check(&[
        ("(repr 0.53)", "\"53/100\""),
        ("(number->string 0.53)", "\"53/100\""),
        ("(string->number \"0.53\")", "53/100"),
        ("(string->number \"-1/3\")", "-1/3"),
        ("(string->number \"6/3\")", "2"),
        ("(string->number \"1/0\")", "#f"),
        ("(string->number \"1/9223372036854775808\")", "#f"),
        ("(string->number \"\")", "#f"),
        ("(string->number \" 1\")", "#f"),
        ("(number->decimal 0.53)", "\"0.53\""),
        ("(number->decimal 53/100)", "\"0.53\""),
        ("(number->decimal -5/4)", "\"-1.25\""),
        ("(number->decimal -0.05)", "\"-0.05\""),
        ("(number->decimal 7)", "\"7\""),
        (
            "(number->decimal -9223372036854775808)",
            "\"-9223372036854775808\"",
        ),
        ("(number->decimal 1/3)", "#f"),
        ("(number->decimal 1/6)", "#f"),
        (
            "(number->decimal 1/4611686018427387904)",
            "\"0.00000000000000000021684043449710088680149056017398834228515625\"",
        ),
    ]);
    fails(&[(
        "(number->decimal \"1\")",
        "number->decimal: expected a number",
    )]);
}

#[test]
fn a_rational_is_a_map_key_like_any_number() {
    check(&[
        (
            "(let ((m (make-map)))
               (map-set! m 0.5 'half) (map-set! m 1 'one) (map-set! m -3/2 'low)
               (map-set! m 1/3 'third) (map-set! m 2/4 'again)
               (list (map-count m) (map-ref m 1/2) (map-ref m (+ 1/2 1/2)) (map-keys m)))",
            "(4 again one (-3/2 1/3 1/2 1))",
        ),
        (
            "(let ((m (make-map))) (map-set! m 1/2 1) (map-delete! m 0.5) (map-has? m 1/2))",
            "#f",
        ),
    ]);
}

#[test]
fn a_rational_crosses_to_the_host_whole() {
    let mut p = package();
    let Ok(Data::Ratio(r)) = p.run("0.53") else {
        panic!("not a ratio");
    };
    assert_eq!((r.numerator(), r.denominator()), (53, 100));
    p.run("(define (twice x) (* 2 x))").unwrap();
    let half = Data::ratio(2, 4).unwrap();
    assert_eq!(p.call("twice", &[half]), Ok(Data::Int(1)));
    assert_eq!(Data::ratio(4, -2), Some(Data::Int(-2)));
    assert_eq!(Data::ratio(1, 0), None);
    assert_eq!(Data::ratio(1, i64::MIN), None);
    // As text or as a macro's literal, it is a number too.
    p.run("(define-syntax gain (syntax-rules () ((_ 0.5) 'half) ((_ x) x)))")
        .unwrap();
    assert_eq!(p.run("(gain 1/2)"), Ok(Data::Sym("half".into())));
    assert_eq!(show(&mut p, "(gain 0.25)"), "1/4");
}

// --- Against a model ---------------------------------------------------------

/// xorshift64*.
struct Gen(u64);

impl Gen {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Small half of the time, else near a limit or anywhere.
    fn int(&mut self) -> i64 {
        match self.next() % 8 {
            0..=3 => (self.next() % 41) as i64 - 20,
            4 => 1 << (self.next() % 63),
            5 => [i64::MAX, i64::MIN, i64::MAX - 1, i64::MIN + 1][(self.next() % 4) as usize],
            6 => (self.next() >> 32) as i64,
            _ => self.next() as i64,
        }
    }

    /// A numerator, and a denominator above 0.
    fn fraction(&mut self) -> (i64, i64) {
        (self.int(), self.int().checked_abs().unwrap_or(1).max(1))
    }
}

/// `n/d` in lowest terms, by trying `i128` arithmetic on the parts, or
/// `None` where the VM must raise an error.
fn reduced(n: i128, d: i128) -> Option<String> {
    if d == 0 {
        return None;
    }
    let (mut a, mut b) = (n.unsigned_abs(), d.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let g = a as i128 * d.signum();
    let (n, d) = (i64::try_from(n / g).ok()?, i64::try_from(d / g).ok()?);
    Some(if d == 1 {
        n.to_string()
    } else {
        format!("{n}/{d}")
    })
}

#[test]
fn every_operation_matches_the_definition() {
    let mut p = package();
    let mut g = Gen(0x0123_4567_89ab_cdef);
    let (mut fits, mut overflows) = (0, 0);
    for _ in 0..4_000 {
        let ((a, b), (c, d)) = (g.fraction(), g.fraction());
        let (an, bn, cn, dn) = (a as i128, b as i128, c as i128, d as i128);
        let (Some(x), Some(y)) = (reduced(an, bn), reduced(cn, dn)) else {
            continue;
        };
        // Both over one denominator.
        let (left, right, over) = (an * dn, cn * bn, bn * dn);
        let whole = left.checked_div(right);
        let rest = left.checked_rem(right);
        let floor_rest = rest.map(|r| {
            if r != 0 && (r < 0) != (right < 0) {
                r + right
            } else {
                r
            }
        });
        let integers = !x.contains('/') && !y.contains('/');
        for (op, want) in [
            ("+", reduced(left + right, over)),
            ("-", reduced(left - right, over)),
            ("*", reduced(an * cn, over)),
            ("/", reduced(left, right)),
            ("quotient", whole.and_then(|q| reduced(q, 1))),
            ("remainder", rest.and_then(|r| reduced(r, over))),
            ("modulo", floor_rest.and_then(|r| reduced(r, over))),
            ("min", reduced(left.min(right), over)),
            ("max", reduced(left.max(right), over)),
        ] {
            let src = format!("({op} {a}/{b} {c}/{d})");
            match (want, p.run(&src)) {
                (Some(want), Ok(got)) => {
                    assert_eq!(got.to_string(), want, "{src}");
                    fits += 1;
                }
                (None, Err(Error::Raised(_))) => overflows += 1,
                // Rust's own overflow, kept for integers.
                (Some(want), Err(Error::Raised(_)))
                    if integers && x == i64::MIN.to_string() && y == "-1" && want == "0" => {}
                (want, got) => panic!("{src}: {want:?}, VM {got:?}"),
            }
        }
        let src = format!("(list (< {x} {y}) (= {x} {y}) (> {x} {y}) (<= {x} {y}) (>= {x} {y}))");
        let order = left.cmp(&right);
        let want = [
            order == Ordering::Less,
            order == Ordering::Equal,
            order == Ordering::Greater,
            order != Ordering::Greater,
            order != Ordering::Less,
        ];
        let want = Data::List(want.map(Data::Bool).to_vec());
        assert_eq!(p.run(&src), Ok(want), "{src}");
    }
    assert!(fits > 10_000 && overflows > 1_000, "{fits} {overflows}");
}

#[test]
fn what_is_written_reads_back() {
    let mut p = package();
    p.run(
        "(define (back? x)
           (let ((decimal (number->decimal x)))
             (and (equal? x (string->number (number->string x)))
                  (equal? x (eval-in '() (repr x)))
                  (or (not decimal)
                      (and (equal? x (string->number decimal))
                           (equal? x (eval-in '() decimal)))))))",
    )
    .unwrap();
    let mut g = Gen(0x0dec_13a1);
    let mut decimals = 0;
    for i in 0..2_000 {
        let n = g.int();
        // Half with a denominator of 2s and 5s, so with a decimal.
        let d = if i % 2 == 0 {
            (1i64 << (g.next() % 20)) * 5i64.pow((g.next() % 18) as u32)
        } else {
            g.fraction().1
        };
        let Some(x) = Data::ratio(n, d) else { continue };
        let ends = p.run(&format!("(number->decimal {x})")).unwrap() != Data::Bool(false);
        assert!(ends || i % 2 == 1, "{x} has a decimal");
        decimals += usize::from(ends);
        assert_eq!(
            p.call("back?", std::slice::from_ref(&x)),
            Ok(Data::Bool(true)),
            "{x}"
        );
    }
    assert!(decimals > 1_000, "{decimals}");
}

// --- Limits ----------------------------------------------------------------------

#[test]
fn arithmetic_makes_garbage_that_is_collected() {
    let small = Limits {
        memory: 1 << 20,
        ..ashilla::DEFAULT_LIMITS
    };
    let host = Host::new(std::env::temp_dir());
    let mut p = Package::load_granted("small", &[], vec![], "", &host, small).unwrap();
    // 200,000 sums, of 64 bytes each: 12 MiB through a budget of 1.
    let src = "(let loop ((i 0) (x 1/3))
                 (if (= i 200000) x (loop (+ i 1) (- 1 x))))";
    assert_eq!(p.run(src), Ok(Data::ratio(1, 3).unwrap()));
    // Kept, they run into it.
    let keep = "(let loop ((l '()) (x 1/3)) (loop (cons x l) (- 1 x)))";
    assert_eq!(p.run(keep), Err(Error::OutOfMemory));
    assert_eq!(p.run("(+ 1/2 1/2)"), Ok(Data::Int(1)));
}

#[test]
fn a_long_sum_of_rationals_burns_fuel_for_its_work() {
    let mut p = package();
    p.run(
        "(define many (let loop ((i 0) (l '()))
           (if (= i 10000) l (loop (+ i 1) (cons 1/3 (cons -1/3 l))))))",
    )
    .unwrap();
    p.set_fuel(100_000);
    assert_eq!(p.run("(apply + many)"), Err(Error::OutOfFuel));
    p.set_fuel(2_000_000);
    assert_eq!(p.run("(apply + many)"), Ok(Data::Int(0)));
}

/// Reading can't be interrupted, so no text may be slow to read: not one
/// of the numbers that take the most work.
#[test]
fn numbers_made_to_be_slow_are_read_at_the_speed_of_text() {
    let long_decimal = "0.00000000000000000021684043449710088680149056017398834228515625 ";
    // Neighbours in Fibonacci's sequence: the most steps to a divisor.
    let slow_fraction = "7540113804746346429/4660046610375530309 ";
    for number in [long_decimal, slow_fraction] {
        let source = number.repeat((1 << 20) / number.len());
        let started = Instant::now();
        ashilla::read_only(&source).unwrap();
        let took = started.elapsed();
        println!("1 MiB of {number}: {took:?}");
        assert!(took < Duration::from_secs(2), "{number}: {took:?}");
    }
}

/// A name that looks like a number is still a name; the error for one that
/// means nothing says how to write the number.
#[test]
fn a_name_that_looks_like_a_number_says_how_to_write_it() {
    let zeros = format!(".{}1", "0".repeat(60));
    for (name, number) in [
        (".5", Some("0.5")),
        ("-.5", Some("-0.5")),
        ("+.5", Some("0.5")),
        ("5.", Some("5")),
        ("-5.", Some("-5")),
        ("1e3", Some("1000")),
        ("1E3", Some("1000")),
        ("1e+3", Some("1000")),
        ("1.5e3", Some("1500")),
        ("1.2345e2", Some("123.45")),
        ("5e-1", Some("0.5")),
        ("-12.50e-3", Some("-0.0125")),
        (".5e1", Some("5")),
        ("007.e0", Some("7")),
        ("0e0", Some("0")),
        // Not a number, or not one that can be written.
        ("x", None),
        ("...x", None),
        ("e3", None),
        ("1e", None),
        ("1e3x", None),
        ("1e1.5", None),
        ("1.2.3", None),
        ("5x", None),
        ("1/", None),
        ("-/2", None),
        ("1e19", None),
        ("1e-19", None),
        ("1e999999999", None),
        ("1e-2147483648", None),
        ("1e99999999999", None),
        ("99999999999999999999.", None),
        ("é.5", None),
        (&zeros, None),
    ] {
        let want = match number {
            Some(n) => format!("unbound variable: {name} (write {n})"),
            None => format!("unbound variable: {name}"),
        };
        let mut p = package();
        assert_eq!(p.run(name), Err(Error::Raised(want.clone())), "{name}");
        // The compiler says it for `eval-in`.
        let inside = format!("(try (eval-in '() \"{name}\") (lambda (e) e))");
        assert_eq!(p.run(&inside), Ok(Data::str(&want)), "{name}");
        // What it says to write is that number.
        if let Some(n) = number {
            p.run(n).unwrap();
        }
        // It is still a name one can use.
        let defined = format!("(define {name} 'mine) {name}");
        assert_eq!(p.run(&defined).unwrap().to_string(), "mine", "{name}");
    }
}
