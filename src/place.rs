// SPDX-License-Identifier: MPL-2.0

//! Where a string or a number was written. The reader gives each one it
//! reads its place, and the value carries it wherever it goes. Only the
//! host can ask for it (`Package::place`, `Package::error_place`): nothing
//! in the language reads a place or makes one, and two values that differ
//! only in their places are equal.
//!
//! A place is kept inside the value, in bytes that were padding, and not in
//! a table beside the heap: there is nothing more to charge, to collect, or
//! to keep in step when the host reloads a package at every keystroke.

/// The bytes a string or a number was read from, its quotes included:
/// `start..end` of the source that was number `source` of its package
/// ([`Package::source`](crate::Package::source)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub source: u32,
    pub start: usize,
    pub end: usize,
}

/// How far a place counts, in sources and in bytes of one: 24 bits.
const LIMIT: usize = 1 << 24;

/// A place, or none. Any two are equal, so that whatever holds one can
/// derive `PartialEq` and still compare only its value.
#[derive(Clone, Copy, Debug)]
pub(crate) struct At {
    /// Zero if there is no place.
    source: u32,
    start: u32,
    end: u32,
}

impl PartialEq for At {
    fn eq(&self, _: &At) -> bool {
        true
    }
}

impl At {
    pub(crate) const NOWHERE: At = At {
        source: 0,
        start: 0,
        end: 0,
    };

    /// `start..end` of a source; nowhere if the source is number 0, or if
    /// either is past what a place counts.
    pub(crate) fn new(source: u32, start: usize, end: usize) -> At {
        if source == 0 || source as usize >= LIMIT || end >= LIMIT {
            return At::NOWHERE;
        }
        At {
            source,
            start: start as u32,
            end: end as u32,
        }
    }

    pub(crate) fn place(self) -> Option<Place> {
        (self.source != 0).then_some(Place {
            source: self.source,
            start: self.start as usize,
            end: self.end as usize,
        })
    }

    /// The first of the two that is a place.
    pub(crate) fn or(self, other: At) -> At {
        if self.source != 0 { self } else { other }
    }
}

/// An [`At`] in the 7 bytes an integer leaves free in a `Value`: 3 for the
/// source, 3 for the start and 1 for the length.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShortAt([u8; 7]);

impl PartialEq for ShortAt {
    fn eq(&self, _: &ShortAt) -> bool {
        true
    }
}

impl ShortAt {
    pub(crate) const NOWHERE: ShortAt = ShortAt([0; 7]);
}

impl From<At> for ShortAt {
    /// An integer written with more than 255 digits (zeros, then) has no
    /// place.
    fn from(at: At) -> ShortAt {
        let Ok(len) = u8::try_from(at.end - at.start) else {
            return ShortAt::NOWHERE;
        };
        let [s0, s1, s2, _] = at.source.to_le_bytes();
        let [b0, b1, b2, _] = at.start.to_le_bytes();
        ShortAt([s0, s1, s2, b0, b1, b2, len])
    }
}

impl From<ShortAt> for At {
    fn from(ShortAt([s0, s1, s2, b0, b1, b2, len]): ShortAt) -> At {
        let start = u32::from_le_bytes([b0, b1, b2, 0]);
        At {
            source: u32::from_le_bytes([s0, s1, s2, 0]),
            start,
            end: start + u32::from(len),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_place_is_the_same_place() {
        for (source, start, end) in [
            (1, 0, 1),
            (0xabcdef, 0x123456, 0x123458),
            ((LIMIT - 1) as u32, LIMIT - 256, LIMIT - 1),
        ] {
            let at = At::new(source, start, end);
            assert_eq!(at.place(), Some(Place { source, start, end }));
            assert_eq!(At::from(ShortAt::from(at)).place(), at.place());
        }
    }

    #[test]
    fn past_what_a_place_counts_there_is_none() {
        for at in [
            At::new(0, 1, 2),
            At::new(LIMIT as u32, 1, 2),
            At::new(u32::MAX, 1, 2),
            At::new(1, LIMIT - 1, LIMIT),
            At::from(ShortAt::from(At::new(1, 0, 256))),
            At::from(ShortAt::NOWHERE),
        ] {
            assert_eq!(at.place(), None);
        }
    }
}
