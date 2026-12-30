// SPDX-License-Identifier: MPL-2.0

//! Numbers: 64-bit integers and exact rationals, with no floating point.
//!
//! A rational has one form only: in lowest terms, with a denominator of
//! at least 2. One that comes out whole is an integer. So two equal numbers are the
//! same number, written the same way, and can be compared, hashed and
//! printed field by field.
//!
//! Every operation works in 128 bits, where the product of two 64-bit
//! numbers, or the sum of two such products, always fits. It answers
//! `None` only when the result, in lowest terms, doesn't fit in 64.

use std::cmp::Ordering;
use std::fmt;

/// An exact fraction that isn't an integer, in lowest terms. Its fields
/// are private, so there is no other kind: [`crate::Data::ratio`] makes
/// one, or an integer.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Ratio {
    num: i64,
    /// At least 2.
    den: i64,
}

impl Ratio {
    /// The numerator, which has the sign.
    pub fn numerator(&self) -> i64 {
        self.num
    }

    /// The denominator, at least 2.
    pub fn denominator(&self) -> i64 {
        self.den
    }
}

impl fmt::Display for Ratio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.num, self.den)
    }
}

/// Any number of the language.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Num {
    Int(i64),
    Ratio(Ratio),
}

/// Why a text isn't a number.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NotANumber {
    /// It isn't written as one.
    Other,
    OutOfRange,
    ZeroDenominator,
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl Num {
    /// `num / den` in lowest terms, if `den` isn't zero and it fits.
    /// Neither may be `i128::MIN`: no operation here gets that far.
    pub(crate) fn new(num: i128, den: i128) -> Option<Num> {
        if den == 0 {
            return None;
        }
        // It divides `den`, so it fits.
        let g = gcd(num.unsigned_abs(), den.unsigned_abs()) as i128;
        let g = if den < 0 { -g } else { g };
        let num = i64::try_from(num / g).ok()?;
        let den = i64::try_from(den / g).ok()?;
        Some(if den == 1 {
            Num::Int(num)
        } else {
            Num::Ratio(Ratio { num, den })
        })
    }

    /// The numerator and the denominator, which is 1 for an integer.
    fn parts(self) -> (i128, i128) {
        match self {
            Num::Int(n) => (n.into(), 1),
            Num::Ratio(r) => (r.num.into(), r.den.into()),
        }
    }

    pub(crate) fn is_zero(self) -> bool {
        self == Num::Int(0)
    }

    pub(crate) fn is_negative(self) -> bool {
        self.parts().0 < 0
    }

    pub(crate) fn add(self, other: Num) -> Option<Num> {
        if let (Num::Int(a), Num::Int(b)) = (self, other) {
            return a.checked_add(b).map(Num::Int);
        }
        let ((a, b), (c, d)) = (self.parts(), other.parts());
        Num::new(a * d + c * b, b * d)
    }

    pub(crate) fn sub(self, other: Num) -> Option<Num> {
        let ((a, b), (c, d)) = (self.parts(), other.parts());
        Num::new(a * d - c * b, b * d)
    }

    pub(crate) fn mul(self, other: Num) -> Option<Num> {
        if let (Num::Int(a), Num::Int(b)) = (self, other) {
            return a.checked_mul(b).map(Num::Int);
        }
        let ((a, b), (c, d)) = (self.parts(), other.parts());
        Num::new(a * c, b * d)
    }

    /// The exact quotient; `None` too if `other` is zero.
    pub(crate) fn div(self, other: Num) -> Option<Num> {
        let ((a, b), (c, d)) = (self.parts(), other.parts());
        Num::new(a * d, b * c)
    }

    /// How many times `other` goes into this, toward zero: an integer.
    /// `None` too if `other` is zero.
    pub(crate) fn quotient(self, other: Num) -> Option<Num> {
        let ((a, b), (c, d)) = (self.parts(), other.parts());
        let q = (a * d).checked_div(c * b)?;
        i64::try_from(q).ok().map(Num::Int)
    }

    /// What `quotient` leaves, with this number's sign.
    pub(crate) fn remainder(self, other: Num) -> Option<Num> {
        if let (Num::Int(a), Num::Int(b)) = (self, other) {
            return a.checked_rem(b).map(Num::Int);
        }
        let ((a, b), (c, d)) = (self.parts(), other.parts());
        Num::new((a * d).checked_rem(c * b)?, b * d)
    }

    /// The remainder, moved to `other`'s sign.
    pub(crate) fn modulo(self, other: Num) -> Option<Num> {
        if let (Num::Int(a), Num::Int(b)) = (self, other) {
            let r = a.checked_rem(b)?;
            let moves = r != 0 && (r < 0) != (b < 0);
            return Some(Num::Int(if moves { r + b } else { r }));
        }
        // In 128 bits to the end: this may fit where the remainder on the
        // way to it doesn't.
        let ((a, b), (c, d)) = (self.parts(), other.parts());
        let by = c * b;
        let r = (a * d).checked_rem(by)?;
        let moves = r != 0 && (r < 0) != (by < 0);
        Num::new(if moves { r + by } else { r }, b * d)
    }

    /// The number `text` writes: `42`, `-7`, `1/3`, `0.53`. A fraction
    /// has digits on both sides of its `/` or its point, and one sign, in
    /// front.
    pub(crate) fn parse(text: &str) -> Result<Num, NotANumber> {
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
        let (negative, body) = match text.as_bytes().first() {
            Some(b'-') => (true, &text[1..]),
            Some(b'+') => (false, &text[1..]),
            _ => (false, text),
        };
        let sign = if negative { -1 } else { 1 };
        let whole = |s: &str| match s.parse::<u64>() {
            Ok(n) => Ok(i128::from(n)),
            Err(_) => Err(NotANumber::OutOfRange),
        };
        let (num, den) = if digits(body) {
            (whole(body)?, 1)
        } else if let Some((n, d)) = body.split_once('/')
            && digits(n)
            && digits(d)
        {
            let d = whole(d)?;
            if d == 0 {
                return Err(NotANumber::ZeroDenominator);
            }
            (whole(n)?, d)
        } else if let Some((n, places)) = body.split_once('.')
            && digits(n)
            && digits(places)
        {
            let (a, b) = decimal_part(places).ok_or(NotANumber::OutOfRange)?;
            (whole(n)? * b + a, b)
        } else {
            return Err(NotANumber::Other);
        };
        Num::new(sign * num, den).ok_or(NotANumber::OutOfRange)
    }

    /// How to write the number that the name `text` was probably meant to
    /// be: `0.5` for `.5`, `5` for `5.`, `1000` for `1e3`. `None` for any
    /// other name, and for a number that doesn't fit or is long to write.
    pub(crate) fn meant(text: &str) -> Option<String> {
        const LONGEST: usize = 40;
        if text.len() > LONGEST {
            return None;
        }
        let (sign, body) = match text.strip_prefix('-') {
            Some(body) => ("-", body),
            None => ("", text.strip_prefix('+').unwrap_or(text)),
        };
        let (body, exponent) = match body.split_once(['e', 'E']) {
            Some((body, e)) => (body, e.parse::<i32>().ok()?),
            None => (body, 0),
        };
        let (whole, places) = body.split_once('.').unwrap_or((body, ""));
        let mut digits = format!("{whole}{places}");
        if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        // Where the point goes in `digits`, with zeros put in to reach it.
        let mut point = i32::try_from(whole.len()).ok()?.checked_add(exponent)?;
        if point.unsigned_abs() as usize > LONGEST {
            return None;
        }
        while point < 1 {
            digits.insert(0, '0');
            point += 1;
        }
        while digits.len() < point as usize {
            digits.push('0');
        }
        let (whole, places) = digits.split_at(point as usize);
        let whole = match whole.trim_start_matches('0') {
            "" => "0",
            whole => whole,
        };
        let places = places.trim_end_matches('0');
        let dot = if places.is_empty() { "" } else { "." };
        let written = format!("{sign}{whole}{dot}{places}");
        Num::parse(&written).is_ok().then_some(written)
    }

    /// Whether it can be written as a decimal that ends: whether only 2
    /// and 5 divide its denominator.
    pub(crate) fn has_decimal(self) -> bool {
        let mut den = self.parts().1;
        for p in [2, 5] {
            while den % p == 0 {
                den /= p;
            }
        }
        den == 1
    }

    /// Writes it as a decimal, all of it: at most 62 places. Only for one
    /// that ends (`has_decimal`).
    pub(crate) fn write_decimal(self, out: &mut impl fmt::Write) -> fmt::Result {
        let (num, den) = self.parts();
        if num < 0 {
            out.write_char('-')?;
        }
        let num = num.abs();
        write!(out, "{}", num / den)?;
        let mut rest = num % den;
        if rest > 0 {
            out.write_char('.')?;
        }
        while rest > 0 {
            write!(out, "{}", rest * 10 / den)?;
            rest = rest * 10 % den;
        }
        Ok(())
    }
}

/// `0.places`, as a numerator and a denominator in lowest terms, if they
/// fit. From the last digit to the first, so that every step is a fraction
/// with a denominator no larger than the result's: it stops being one that
/// fits only if the result doesn't, and within 63 digits of the last that
/// isn't 0. What a step can cancel divides 10, so none looks for a common
/// divisor: a long source is read no slower for its decimals.
fn decimal_part(places: &str) -> Option<(i128, i128)> {
    let (mut num, mut den) = (0i128, 1i128);
    for digit in places.trim_end_matches('0').bytes().rev() {
        num += i128::from(digit - b'0') * den;
        den *= 10;
        for p in [2, 5] {
            if num % p == 0 {
                num /= p;
                den /= p;
            }
        }
        if den > i64::MAX.into() {
            return None;
        }
    }
    Some((num, den))
}

impl PartialOrd for Num {
    fn partial_cmp(&self, other: &Num) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Num {
    fn cmp(&self, other: &Num) -> Ordering {
        let ((a, b), (c, d)) = (self.parts(), other.parts());
        (a * d).cmp(&(c * b))
    }
}

impl fmt::Display for Num {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Num::Int(n) => write!(f, "{n}"),
            Num::Ratio(r) => write!(f, "{r}"),
        }
    }
}
