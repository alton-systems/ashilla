// SPDX-License-Identifier: MPL-2.0

//! Values and heap objects.

use std::collections::HashMap;
use std::rc::Rc;

pub(crate) use crate::heap::Handle;
use crate::heap::{Code, ENTRY, Sym};
use crate::number::{Num, Ratio};
use crate::place::{At, ShortAt};

/// A value. Copy, 16 bytes; everything larger lives in the heap.
///
/// `Cap(i)` is entry `i` of the engine's own capability list: an index
/// that means nothing in another engine, and that no operation in the
/// language can make from a number.
///
/// An integer, a rational or a string says where it was read, if it was
/// (`crate::place`). That is no part of the value: `==` ignores it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Value {
    Nil,
    Unspecified,
    Bool(bool),
    Int(i64, ShortAt),
    Sym(Sym),
    Builtin(u16),
    /// Entry `i` of the engine's own list of constructors, which the host
    /// named. Calling one makes an [`Obj::Made`].
    Constructor(u32),
    Cap(u32),
    Obj(Handle),
}

const _: () = assert!(size_of::<Value>() == 16);

impl Value {
    /// An integer that was computed: it has no place.
    pub(crate) fn int(n: i64) -> Value {
        Value::Int(n, ShortAt::NOWHERE)
    }
}

/// A heap object, as the VM reads it. Only the heap stores one, and
/// only the heap changes one in place (`crate::heap`).
pub(crate) enum Obj {
    Pair(Value, Value),
    /// A rational that isn't an integer. Immutable.
    Ratio(Ratio, At),
    /// Immutable text.
    Str(Rc<str>, At),
    Vector(Vec<Value>),
    Map(HashMap<Key, Value>),
    /// What a constructor made: which one, the arguments it was called with,
    /// and its number among all that this engine made. Immutable, and no
    /// operation in the language looks inside.
    Made {
        constructor: u32,
        serial: u64,
        args: Box<[Value]>,
    },
    /// Compiled code and the upvalues it captured, in the order its
    /// code names them (`Op::Upval`).
    Closure(Code, Box<[Handle]>),
    /// A variable a closure captured.
    Upval(Upval),
}

/// A captured variable, as in Lua 5.0 ("The Implementation of Lua
/// 5.0", section 5). While the function that declared it runs, the
/// variable lives in that function's window of the value stack, and
/// the upvalue points there (`Open`, an index into the stack). When
/// the function returns, the value moves into the upvalue (`Closed`).
/// Every closure that captures the variable shares the one upvalue, so
/// `set!` is seen by all of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Upval {
    Open(u32),
    Closed(Value),
}

/// What a map can be keyed by: values compared by content.
#[derive(Clone, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub(crate) enum Key {
    Bool(bool),
    Num(Num),
    Sym(Sym),
    Str(Rc<str>),
}

impl Key {
    pub(crate) fn bytes(&self) -> usize {
        ENTRY
            + match self {
                Key::Str(s) => s.len(),
                _ => 0,
            }
    }
}
