// SPDX-License-Identifier: MPL-2.0

//! Generated source: forms of any kind, and calls of the buffer
//! functions in the shape of each. `fuzz_smoke.rs` makes it from random
//! numbers; the `eval` fuzz target (`fuzz/`), which includes this file,
//! from libFuzzer's bytes, so that a change to a byte changes a choice
//! and not a letter.

use std::sync::LazyLock;

use ashilla::{Data, Made, Package, Place, read_only, transfer};

/// Where the choices come from.
pub enum Gen<'a> {
    Random(u64),
    /// One byte each; the first of everything once they run out, which
    /// ends whatever was being made.
    #[allow(dead_code)]
    Bytes(&'a [u8]),
}

impl Gen<'_> {
    #[allow(dead_code)]
    pub fn random(seed: u64) -> Self {
        Gen::Random(seed)
    }

    pub fn next(&mut self) -> u64 {
        match self {
            Gen::Random(x) => {
                *x ^= *x >> 12;
                *x ^= *x << 25;
                *x ^= *x >> 27;
                x.wrapping_mul(0x2545_F491_4F6C_DD1D)
            }
            Gen::Bytes(bytes) => match bytes.split_first() {
                Some((first, rest)) => {
                    *bytes = rest;
                    u64::from(*first)
                }
                None => 0,
            },
        }
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// The functions of the base library, which the libFuzzer targets take
/// as their dictionary too.
pub fn builtins() -> &'static [&'static str] {
    static WORDS: LazyLock<Vec<&str>> = LazyLock::new(|| {
        include_str!("../../fuzz/words.dict")
            .lines()
            .filter_map(|l| l.strip_prefix('"')?.strip_suffix('"'))
            .collect()
    });
    &WORDS
}

/// Gives `p` the constructors that [`form`] and [`shared`] call.
pub fn add_constructors(p: &mut Package) {
    p.constructor("made-of-any", ..).unwrap();
    p.constructor("made-of-one", 1..=1).unwrap();
    p.constructor("made-of-two", 2..=2).unwrap();
}

const ATOMS: &[&str] = &[
    "made-of-any",
    "made-of-one",
    "(made-of-any)",
    "0",
    "1",
    "-1",
    "9223372036854775807",
    "1/2",
    "-0.25",
    "1/9223372036854775807",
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

pub fn pick<'a>(g: &mut Gen, from: &[&'a str]) -> &'a str {
    from[g.below(from.len())]
}

/// A number as the reader may find it: a fraction, a decimal, or what
/// only looks like one. Its parts are small, at the limit of 64 bits, or
/// past it.
pub fn number(g: &mut Gen) -> String {
    const PARTS: &[&str] = &[
        "0",
        "1",
        "2",
        "3",
        "10",
        "00625",
        "4611686018427387904",
        "7540113804746346429",
        "9223372036854775807",
        "9223372036854775808",
        "99999999999999999999999",
        "",
    ];
    let sign = pick(g, &["", "", "-", "+"]);
    let point = pick(g, &["/", "."]);
    let (a, b) = (pick(g, PARTS), pick(g, PARTS));
    format!("{sign}{a}{point}{b}")
}

/// Whether every rational in `d` is in its one form: in lowest terms, and
/// no integer.
pub fn numbers_are_reduced(d: &Data) -> bool {
    match d {
        Data::Ratio(r) => {
            let (mut a, mut b) = (r.numerator().unsigned_abs(), r.denominator() as u64);
            while b != 0 {
                (a, b) = (b, a % b);
            }
            r.denominator() > 1 && a == 1
        }
        Data::List(xs) | Data::Vector(xs) => xs.iter().all(numbers_are_reduced),
        Data::Made(made) => made.args.iter().all(numbers_are_reduced),
        Data::Map(entries) => entries
            .iter()
            .all(|(k, v)| numbers_are_reduced(k) && numbers_are_reduced(v)),
        _ => true,
    }
}

/// Panics unless every place the package gives, in its last result (`value`)
/// or for its last error, is that of the literal: the text there, read
/// again by `reader`, a package of its own, is the same value. `sources` are
/// the ones given to the package, in order. How many places there were.
pub fn places_are_right(
    p: &Package,
    value: Option<&Data>,
    sources: &[String],
    reader: &mut Package,
) -> usize {
    let mut places: Vec<(Place, Option<&Data>)> =
        p.error_place().map(|a| (a, None)).into_iter().collect();
    if let Some(value) = value {
        // Enough of a large result: finding one takes a walk of its list.
        let mut left = 200;
        gather(p, value, &mut Vec::new(), &mut left, &mut places);
    }
    for (place, value) in &places {
        let text = &sources[place.source as usize - 1][place.start..place.end];
        let read = reader.run(text).unwrap_or_else(|e| panic!("{text:?}: {e}"));
        assert!(
            matches!(read, Data::Int(_) | Data::Ratio(_) | Data::Str(_)),
            "{text:?}"
        );
        assert!(
            value.is_none_or(|v| *v == read),
            "{text:?} is not {value:?}"
        );
    }
    places.len()
}

fn gather<'a>(
    p: &Package,
    value: &'a Data,
    path: &mut Vec<usize>,
    left: &mut usize,
    out: &mut Vec<(Place, Option<&'a Data>)>,
) {
    if *left == 0 {
        return;
    }
    *left -= 1;
    if let Some(place) = p.place(path) {
        out.push((place, Some(value)));
    }
    let inside: Vec<&Data> = match value {
        Data::List(xs) | Data::Vector(xs) => xs.iter().take(*left).collect(),
        Data::Made(made) => made.args.iter().take(*left).collect(),
        Data::Map(entries) => entries.iter().take(*left).map(|(_, v)| v).collect(),
        _ => return,
    };
    for (i, x) in inside.into_iter().enumerate() {
        path.push(i);
        gather(p, x, path, left, out);
        path.pop();
    }
}

/// Panics unless what constructors made in `value`, a result, stays out of
/// `other`, another package, and each has a number of its own. How many
/// there were.
pub fn made_values_stay_apart(value: &Data, other: &mut Package) -> usize {
    let mut made = Vec::new();
    gather_made(value, &mut made);
    if !made.is_empty() {
        assert!(transfer(value).is_err(), "{value} crossed");
        let entered = other.call("list", std::slice::from_ref(value));
        assert!(entered.is_err(), "{value} went in as {entered:?}");
    }
    made.sort_by_key(|m| m.serial);
    for two in made.windows(2) {
        // As they are written: each copy of a procedure is a pin of its own.
        let same = two[0].name == two[1].name && shown(two[0]) == shown(two[1]);
        assert!(two[0].serial != two[1].serial || same, "{two:?}");
    }
    made.len()
}

fn shown(made: &Made) -> Vec<String> {
    made.args.iter().map(Data::to_string).collect()
}

/// Panics unless every call of a constructor in the last run is at a list in
/// the source, and every one in its result, `value`, is among them, or older.
/// How many calls had a place.
pub fn constructor_calls_are_right(p: &Package, value: Option<&Data>, sources: &[String]) -> usize {
    let mut placed = 0;
    // Enough of a loop's.
    for call in p.made().take(200) {
        if let Some(place) = call.place {
            let text = &sources[place.source as usize - 1][place.start..place.end];
            assert!(
                text.starts_with(['(', '[']) && text.ends_with([')', ']']),
                "{text:?}"
            );
            assert_eq!(read_only(text), Ok(1), "{text:?}");
            placed += 1;
        }
    }
    let mut made = Vec::new();
    if let Some(value) = value {
        gather_made(value, &mut made);
    }
    let first = p.made().next().map(|call| call.serial);
    for m in made {
        if let Some(i) = first.and_then(|first| m.serial.checked_sub(first)) {
            let call = p.made().nth(i as usize).expect("a call for the value");
            assert_eq!((call.name, call.serial), (&m.name[..], m.serial));
        }
    }
    placed
}

/// Up to 200 of them: enough of a large result.
fn gather_made<'a>(d: &'a Data, out: &mut Vec<&'a Made>) {
    if out.len() == 200 {
        return;
    }
    match d {
        Data::Made(made) => {
            out.push(made);
            made.args.iter().for_each(|x| gather_made(x, out));
        }
        Data::List(xs) | Data::Vector(xs) => xs.iter().for_each(|x| gather_made(x, out)),
        Data::Map(entries) => entries.iter().for_each(|(_, v)| gather_made(v, out)),
        _ => {}
    }
}

/// Panics if the copy of a result that the host was given takes more than
/// the package had left for it. The package still holds the result, so what
/// it is charged now is what it was charged beside the copy.
pub fn copy_is_within_its_charge(p: &Package, copy: &Data) {
    let (bytes, left) = (bytes_inside(copy), p.memory_limit() - p.memory_used());
    assert!(
        bytes <= left,
        "a copy of {bytes} bytes, where {left} were left"
    );
}

/// The bytes `d` holds on the host's side, besides its own `Data`.
pub fn bytes_inside(d: &Data) -> usize {
    match d {
        Data::Str(s) | Data::Sym(s) => s.capacity(),
        Data::Made(made) => {
            size_of::<Made>()
                + made.name.capacity()
                + made.args.capacity() * size_of::<Data>()
                + made.args.iter().map(bytes_inside).sum::<usize>()
        }
        Data::List(xs) | Data::Vector(xs) => {
            xs.capacity() * size_of::<Data>() + xs.iter().map(bytes_inside).sum::<usize>()
        }
        Data::Map(entries) => {
            entries.capacity() * size_of::<(Data, Data)>()
                + entries
                    .iter()
                    .map(|(k, v)| bytes_inside(k) + bytes_inside(v))
                    .sum::<usize>()
        }
        _ => 0,
    }
}

/// A value that holds the one before it twice, again and again: a few
/// objects for the package, and any number for the host.
pub fn shared(g: &mut Gen) -> String {
    let twice = pick(
        g,
        &[
            "(list v v)",
            "(vector v v)",
            "(cons v (list v))",
            "(let ((m (make-map))) (map-set! m 'a v) (map-set! m \"b\" v) m)",
            "(list v (vector v \"text\" car))",
            "(made-of-two v v)",
            "(made-of-any v (list v) \"text\")",
        ],
    );
    let start = match g.below(4) {
        0 => "car".to_string(),
        1 => "\"text\"".to_string(),
        2 => form(g, 2),
        _ => format!("'{}", pick(g, ATOMS)),
    };
    let times = g.below(40);
    format!("(let loop ((i 0) (v {start})) (if (< i {times}) (loop (+ i 1) {twice}) v))")
}

/// A balanced form: mostly well formed, so it reaches the compiler and
/// the VM.
pub fn form(g: &mut Gen, depth: usize) -> String {
    if depth == 0 || g.below(3) == 0 {
        return match g.below(6) {
            0 | 1 => pick(g, builtins()).to_string(),
            2 => number(g),
            _ => pick(g, ATOMS).to_string(),
        };
    }
    let head = match g.below(3) {
        0 => pick(g, HEADS).to_string(),
        1 => pick(g, builtins()).to_string(),
        _ => form(g, depth - 1),
    };
    let args: Vec<String> = (0..g.below(4)).map(|_| form(g, depth - 1)).collect();
    format!("({head} {})", args.join(" "))
}

/// A call of a constructor, mostly with as many arguments as it takes, each
/// a form or another such call.
pub fn constructor_call(g: &mut Gen, depth: usize) -> String {
    let (name, takes) = match g.below(3) {
        0 => ("made-of-any", g.below(4)),
        1 => ("made-of-one", 1),
        _ => ("made-of-two", 2),
    };
    let takes = if g.below(10) == 0 { g.below(4) } else { takes };
    let args: Vec<String> = (0..takes)
        .map(|_| match g.below(3) {
            0 if depth > 0 => constructor_call(g, depth - 1),
            1 => form(g, 2),
            _ => form(g, 0),
        })
        .collect();
    format!("({name} {})", args.join(" "))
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
pub fn buffer_call(g: &mut Gen, name: &str) -> String {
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
