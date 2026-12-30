// SPDX-License-Identifier: MPL-2.0

//! A package as the host sees it: one engine, its limits, and the
//! values that cross between it and the host.

use std::ops::{Bound, RangeBounds};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::Error;
use crate::heap::{Buf, Charge, ENTRY, HEADER, SLOT};
use crate::host::{CapId, Effect, Host};
use crate::number::{Num, Ratio};
use crate::place::{At, Place};
use crate::value::{Key, Obj, Value};
use crate::vm::{Machine, fatal};

/// A package's budgets.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Bytes: its heap, its call stack, its symbols and capabilities.
    pub memory: usize,
    /// Instructions (and builtin work) per call from the host,
    /// compiling included.
    pub fuel: u64,
}

pub const DEFAULT_LIMITS: Limits = Limits {
    memory: 64 << 20,
    fuel: 1_000_000_000,
};

/// A value outside a package: plain data the host can read, copy and
/// hand to another package, or a reference that only works in the
/// package it came from.
#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    Unspecified,
    Nil,
    Bool(bool),
    Int(i64),
    /// A fraction that isn't an integer; [`Data::ratio`] makes one.
    Ratio(Ratio),
    Str(String),
    Sym(String),
    List(Vec<Data>),
    Vector(Vec<Data>),
    /// Entries in the map's key order.
    Map(Vec<(Data, Data)>),
    Cap(CapRef),
    Procedure(Opaque),
    /// What a constructor of the host's made ([`Package::constructor`]). It
    /// can't be passed to a package, not even back to its own.
    Made(Box<Made>),
}

/// A call of a constructor, as the package wrote it down.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    /// The constructor's name.
    pub name: String,
    /// What it was called with. Only their number was checked.
    pub args: Vec<Data>,
    /// The call's number among those of this package, which grows with each.
    /// Two copies of one value have the same one, and two calls never do.
    pub serial: u64,
}

/// A call of a constructor in the last run, whatever became of the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Making<'a> {
    /// The constructor's name.
    pub name: &'a str,
    /// The value's number, as in [`Made::serial`].
    pub serial: u64,
    /// Where the call was written, parentheses included. For one that a macro
    /// made, that is the macro's use; for one that `map`, `apply` or
    /// `eval-in` made, the call of that. `None` if the host called it.
    pub place: Option<Place>,
}

impl Data {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Data::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Data::Int(n) => Some(*n),
            _ => None,
        }
    }

    /// `num / den`, exactly: in lowest terms, and an integer if it is
    /// one. `None` if `den` is zero, or if it doesn't fit.
    pub fn ratio(num: i64, den: i64) -> Option<Data> {
        Num::new(num.into(), den.into()).map(Data::from)
    }

    pub fn str(s: &str) -> Data {
        Data::Str(s.to_string())
    }
}

impl From<Num> for Data {
    fn from(n: Num) -> Data {
        match n {
            Num::Int(n) => Data::Int(n),
            Num::Ratio(r) => Data::Ratio(r),
        }
    }
}

/// The written form, as `repr` gives it inside a package. A list
/// from the host is always proper, so no dot.
impl std::fmt::Display for Data {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let items = |f: &mut std::fmt::Formatter<'_>, xs: &[Data]| {
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    f.write_str(" ")?;
                }
                write!(f, "{x}")?;
            }
            Ok(())
        };
        match self {
            Data::Unspecified => f.write_str("#<unspecified>"),
            Data::Nil => f.write_str("()"),
            Data::Bool(true) => f.write_str("#t"),
            Data::Bool(false) => f.write_str("#f"),
            Data::Int(n) => write!(f, "{n}"),
            Data::Ratio(r) => write!(f, "{r}"),
            Data::Sym(s) => f.write_str(s),
            Data::Str(s) => {
                f.write_str("\"")?;
                for c in s.chars() {
                    match c {
                        '"' => f.write_str("\\\"")?,
                        '\\' => f.write_str("\\\\")?,
                        '\n' => f.write_str("\\n")?,
                        '\t' => f.write_str("\\t")?,
                        '\r' => f.write_str("\\r")?,
                        '\0' => f.write_str("\\0")?,
                        c => write!(f, "{c}")?,
                    }
                }
                f.write_str("\"")
            }
            Data::List(xs) => {
                f.write_str("(")?;
                items(f, xs)?;
                f.write_str(")")
            }
            Data::Vector(xs) => {
                f.write_str("#(")?;
                items(f, xs)?;
                f.write_str(")")
            }
            Data::Map(entries) => write!(f, "#<map of {}>", entries.len()),
            Data::Cap(_) => f.write_str("#<capability>"),
            Data::Procedure(_) => f.write_str("#<procedure>"),
            Data::Made(made) => write!(f, "#<{}>", made.name),
        }
    }
}

/// A capability held by one package. Its fields are private: the host
/// can't forge one either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapRef {
    package: u64,
    local: u32,
}

/// A procedure of one package, which the host holds and can call back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opaque {
    package: u64,
    root: u32,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub struct Package {
    name: String,
    id: u64,
    effects: Vec<Effect>,
    limits: Limits,
    m: Machine,
    version: u64,
    /// Started on the first budgeted call, and kept: one thread for
    /// the engine's life, not one per call.
    watchdog: Option<Watchdog>,
}

impl Drop for Package {
    fn drop(&mut self) {
        self.m.host.unregister(&self.name);
    }
}

impl Package {
    /// An engine with the base library and nothing else: no module, no
    /// capability.
    pub fn new(name: &str, effects: &[Effect], host: &Host, limits: Limits) -> Result<Self, Error> {
        host.register(name).map_err(Error::Host)?;
        let stop = Arc::new(AtomicBool::new(false));
        let m = match Machine::new(name, host.clone(), limits.memory, stop) {
            Ok(m) => m,
            Err(e) => {
                host.unregister(name);
                return Err(e);
            }
        };
        Ok(Package {
            name: name.to_string(),
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            effects: effects.to_vec(),
            limits,
            m,
            version: 0,
            watchdog: None,
        })
    }

    /// Loads `source`, granting the whole capability for each effect
    /// the package declared (`fs` for `fs.read`).
    pub fn load(name: &str, effects: &[Effect], source: &str, host: &Host) -> Result<Self, Error> {
        let grants = effects
            .iter()
            .filter(|e| **e == Effect::FsRead)
            .map(|_| ("fs", host.fs_cap()))
            .collect();
        Self::load_granted(name, effects, grants, source, host, DEFAULT_LIMITS)
    }

    /// Loads `source` with the capabilities the host chose: possibly
    /// narrowed, possibly none for an effect the package declared.
    pub fn load_granted(
        name: &str,
        effects: &[Effect],
        grants: Vec<(&str, CapId)>,
        source: &str,
        host: &Host,
        limits: Limits,
    ) -> Result<Self, Error> {
        let mut p = Package::new(name, effects, host, limits)?;
        for (cap_name, cap) in grants {
            p.grant(cap_name, cap)?;
        }
        p.run(source)?;
        Ok(p)
    }

    /// Gives the package a capability derived from the host's `cap`,
    /// under `name` in its `caps`.
    pub fn grant(&mut self, name: &str, cap: CapId) -> Result<(), Error> {
        let id = self
            .m
            .host
            .grant(cap, &self.name, &self.effects)
            .map_err(Error::Host)?;
        self.m.add_named_cap(name, id)?;
        Ok(())
    }

    /// Gives the package a procedure called `name` that takes `args`
    /// arguments (`2..=2`, `1..`) and only writes the call down. It returns a
    /// new value that the package can pass around, and neither open nor
    /// change; the host gets it as a [`Made`], in a result. No code of the
    /// host's runs, and no authority comes with it.
    ///
    /// Call it before the source that uses it runs. The name is there after
    /// a reload too. A module may define the same name for itself, as it may
    /// one of the base library's; code in `eval-in` doesn't see it.
    pub fn constructor(&mut self, name: &str, args: impl RangeBounds<usize>) -> Result<(), Error> {
        let least = match args.start_bound() {
            Bound::Included(n) => *n,
            Bound::Excluded(n) => n.saturating_add(1),
            Bound::Unbounded => 0,
        };
        let (least, most) = match args.end_bound() {
            Bound::Included(n) => (least, Some(*n)),
            // `..0` holds nothing, and neither does this.
            Bound::Excluded(0) => (1, Some(0)),
            Bound::Excluded(n) => (least, Some(n - 1)),
            Bound::Unbounded => (least, None),
        };
        self.m.add_constructor(name, least, most)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn declares(&self, effect: Effect) -> bool {
        self.effects.contains(&effect)
    }

    /// The host's records for the capabilities this package holds.
    pub fn held(&self) -> Vec<CapId> {
        self.m.heap.caps().to_vec()
    }

    /// Runs a chunk of source: a new version of the package's module,
    /// with the current definitions plus the chunk's. The chunk's top
    /// level gets the package's capabilities as `caps` and its state
    /// as `state`. If it fails, the version before stays.
    ///
    /// Its result is copied for the host, and the copy has to fit in what is
    /// left of the package's memory and fuel. If only that fails, the chunk
    /// has run, and the new version stays.
    pub fn run(&mut self, source: &str) -> Result<Data, Error> {
        self.begin()?;
        let v = self.m.chunk(source, false)?;
        self.version += 1;
        self.out(v)
    }

    /// Replaces the package's module with `source`: only what it
    /// defines, and the same state. If it fails, the old version stays.
    pub fn reload(&mut self, source: &str) -> Result<Data, Error> {
        self.begin()?;
        let v = self.m.chunk(source, true)?;
        self.version += 1;
        self.out(v)
    }

    /// How many versions of the module have loaded.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The number of the last source given to `run` or `reload`, from 1,
    /// whether or not it ran: the `source` of a [`Place`] in it.
    pub fn source(&self) -> u32 {
        self.m.source
    }

    /// Where a string or a number of the last result was written: the
    /// one at `path`, a position in each list, vector or map on the way to
    /// it, as they are in the [`Data`] (in a map, the value of that entry; in
    /// what a constructor made, the argument).
    /// `&[]` is the result itself.
    ///
    /// A value keeps its place through `define`, `let`, calls and lists.
    /// `None` for one that was computed, that the host passed in, or that
    /// `eval-in` read; for a key of a map; and for anything else that isn't
    /// a string or a number. Places count the first 16 million sources, and
    /// the first 16 MiB of each.
    pub fn place(&self, path: &[usize]) -> Option<Place> {
        let mut v = self.m.result;
        for i in path {
            v = self.child(v, *i)?;
        }
        self.m.at(v).place()
    }

    /// Item `i` of a list or a vector, the value of entry `i` of a map, or
    /// argument `i` of a constructor.
    fn child(&self, mut v: Value, i: usize) -> Option<Value> {
        let get = |v| match v {
            Value::Obj(h) => self.m.heap.get(h),
            _ => None,
        };
        match get(v)? {
            Obj::Vector(xs) => xs.get(i).copied(),
            Obj::Made { args, .. } => args.get(i).copied(),
            Obj::Map(map) => {
                let mut entries: Vec<(&Key, &Value)> = map.iter().collect();
                entries.sort_by_key(|(k, _)| *k);
                entries.get(i).map(|(_, v)| **v)
            }
            Obj::Pair(..) => {
                for _ in 0..i {
                    let Obj::Pair(_, rest) = get(v)? else {
                        return None;
                    };
                    v = *rest;
                }
                match get(v)? {
                    Obj::Pair(first, _) => Some(*first),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// What the constructors made in the last `run`, `reload` or call, in
    /// order, whether or not it is in the result; if that failed, what they
    /// had made by then. The package keeps this record, charged, until the
    /// host calls it again: 16 bytes for each, kept or not.
    pub fn made(&self) -> impl ExactSizeIterator<Item = Making<'_>> {
        let first = self.m.first_made();
        let making = self.m.making.iter().enumerate();
        making.map(move |(i, (constructor, at))| Making {
            name: self.m.constructor_name(*constructor),
            serial: first + i as u64,
            place: at.place(),
        })
    }

    /// Where the string or number that the last call's error is about was
    /// written: the argument a procedure refused, the first such value
    /// given to `error`, or the one given to `raise`. `None` if the call
    /// didn't raise an error, or if its value has no place.
    pub fn error_place(&self) -> Option<Place> {
        self.m.error_at.place()
    }

    /// Calls a global procedure, as the host would to run a command.
    pub fn call(&mut self, function: &str, args: &[Data]) -> Result<Data, Error> {
        self.begin()?;
        let f = self
            .m
            .lookup(function)
            .ok_or_else(|| Error::Raised(format!("unbound variable: {function}")))?;
        let args = self.data_in(args)?;
        let v = self.m.apply(f, &args)?;
        self.out(v)
    }

    /// A global procedure, to call again with [`Package::call_value`].
    pub fn function(&mut self, name: &str) -> Result<Data, Error> {
        self.begin()?;
        let f = self
            .m
            .lookup(name)
            .ok_or_else(|| Error::Raised(format!("unbound variable: {name}")))?;
        self.out(f)
    }

    pub fn call_value(&mut self, f: &Data, args: &[Data]) -> Result<Data, Error> {
        self.begin()?;
        let mut values = self.data_in(std::slice::from_ref(f))?;
        values.extend(self.data_in(args)?);
        let v = self.m.apply(values[0], &values[1..])?;
        self.out(v)
    }

    fn begin(&mut self) -> Result<(), Error> {
        self.m.result = Value::Nil;
        self.m.error_at = At::NOWHERE;
        self.m.making.clear();
        self.m.making.shrink(0);
        if self.m.stop.load(Ordering::SeqCst) {
            return Err(Error::Interrupted);
        }
        self.m.fuel = self.limits.fuel;
        Ok(())
    }

    pub fn set_fuel(&mut self, fuel: u64) {
        self.limits.fuel = fuel;
    }

    pub fn fuel(&self) -> u64 {
        self.limits.fuel
    }

    /// Bytes charged against the budget now.
    pub fn memory_used(&self) -> usize {
        self.m.heap.total()
    }

    pub fn memory_limit(&self) -> usize {
        self.m.heap.limit()
    }

    /// Changes the budget. A package whose state fills its budget can't
    /// run anything, not even code that would empty it: the host can
    /// raise the budget for that, as here, or drop the package.
    pub fn set_memory_limit(&mut self, bytes: usize) {
        self.m.heap.set_limit(bytes);
    }

    pub fn collect_garbage(&mut self) {
        self.m.collect();
    }

    /// Collect at every instruction that allocated.
    pub fn gc_stress(&mut self, on: bool) {
        self.m.heap.stress = on;
    }

    pub fn collections(&self) -> usize {
        self.m.heap.collections
    }

    pub fn objects(&self) -> usize {
        self.m.heap.objects()
    }

    /// Every name the base library defines.
    pub fn base_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .m
            .base
            .iter()
            .enumerate()
            .filter(|(_, v)| !matches!(v, None | Some(Value::Constructor(_))))
            .filter_map(|(slot, _)| self.m.slots.names.get(slot))
            .map(|s| self.m.heap.name(*s).to_string())
            .collect();
        names.sort();
        names
    }

    pub fn interrupt_handle(&self) -> Interrupt {
        Interrupt {
            stop: self.m.stop.clone(),
        }
    }

    /// Runs `f` with a watchdog that interrupts the package after
    /// `budget`. The interrupt is cleared when `f` returns.
    pub fn with_budget<R>(
        &mut self,
        budget: Duration,
        f: impl FnOnce(&mut Self) -> R,
    ) -> Budgeted<R> {
        let interrupt = self.interrupt_handle();
        self.watchdog
            .get_or_insert_with(|| Watchdog::new(interrupt.clone()))
            .start(budget);
        let started = Instant::now();
        let value = f(self);
        let elapsed = started.elapsed();
        let fired_at = self.watchdog.as_ref().and_then(Watchdog::stop);
        interrupt.disarm();
        Budgeted {
            value,
            elapsed,
            interrupt_latency: fired_at.map(|t| t.elapsed()),
        }
    }

    fn out(&mut self, v: Value) -> Result<Data, Error> {
        // Rooted here, it and all it holds outlive a collection that makes
        // room for the copy.
        self.m.result = v;
        let result = self.copy(v);
        if result.is_err() {
            self.m.result = Value::Nil;
        }
        result
    }

    /// `v` as data for the host. If it can't be, nothing stays pinned.
    fn copy(&mut self, v: Value) -> Result<Data, Error> {
        let pinned = self.m.pinned.len();
        let charge = self.m.heap.copy_charge();
        let mut copy = Copy {
            m: &mut self.m,
            package: self.id,
            charge,
        };
        let result = copy.value(v, 0);
        if result.is_err() {
            self.m.pinned.truncate(pinned);
            self.m.pinned.shrink(pinned);
        }
        result
    }

    fn data_in(&mut self, args: &[Data]) -> Result<Vec<Value>, Error> {
        let mut bytes = 0usize;
        for d in args {
            bytes = bytes.saturating_add(data_bytes(d, 0)?);
        }
        self.m.ensure(bytes).map_err(fatal)?;
        args.iter().map(|d| self.build(d)).collect()
    }

    fn build(&mut self, d: &Data) -> Result<Value, Error> {
        Ok(match d {
            Data::Unspecified => Value::Unspecified,
            Data::Nil => Value::Nil,
            Data::Bool(b) => Value::Bool(*b),
            Data::Int(n) => Value::int(*n),
            Data::Ratio(r) => Value::Obj(self.m.heap.ratio(*r, At::NOWHERE)?),
            Data::Sym(s) => Value::Sym(self.m.heap.intern(s)?),
            Data::Str(s) => Value::Obj(self.m.heap.string(s.as_str(), At::NOWHERE)?),
            Data::List(items) => {
                let values = items
                    .iter()
                    .map(|x| self.build(x))
                    .collect::<Result<Vec<_>, _>>()?;
                let mut v = Value::Nil;
                for x in values.into_iter().rev() {
                    v = Value::Obj(self.m.heap.pair(x, v)?);
                }
                v
            }
            Data::Vector(items) => {
                let values = items
                    .iter()
                    .map(|x| self.build(x))
                    .collect::<Result<Vec<_>, _>>()?;
                Value::Obj(self.m.heap.vector_of(&values)?)
            }
            Data::Map(entries) => {
                // Nothing collects while data is built, so the new map
                // needs no rooting.
                let map = self.m.heap.map()?;
                for (k, v) in entries {
                    let key = self.build(k)?;
                    let key = self.m.key(key, "a map from the host").map_err(fatal)?;
                    let value = self.build(v)?;
                    self.m.heap.map_set(map, key, value)?;
                }
                Value::Obj(map)
            }
            Data::Cap(c) => {
                if c.package != self.id || c.local as usize >= self.m.heap.caps().len() {
                    return Err(Error::Host(
                        "a capability of another package: only the host's delegate passes one"
                            .into(),
                    ));
                }
                Value::Cap(c.local)
            }
            Data::Procedure(o) => {
                if o.package != self.id {
                    return Err(Error::Host(
                        "a procedure of another package: only plain data crosses".into(),
                    ));
                }
                self.m
                    .pinned
                    .get(o.root as usize)
                    .copied()
                    .ok_or_else(|| Error::Host("not a procedure the host holds".into()))?
            }
            Data::Made(_) => {
                return Err(Error::Host(format!(
                    "{d} can't go into a package: it only comes out of one"
                )));
            }
        })
    }
}

/// What a value from the host is charged.
fn data_bytes(d: &Data, depth: usize) -> Result<usize, Error> {
    if depth > 64 {
        return Err(Error::Host("data nested too deep".into()));
    }
    let children = |items: &[Data]| -> Result<usize, Error> {
        items
            .iter()
            .map(|x| data_bytes(x, depth + 1))
            .try_fold(0usize, |a, b| Ok(a.saturating_add(b?)))
    };
    Ok(match d {
        Data::Ratio(_) => HEADER,
        Data::Str(s) => HEADER + s.len(),
        Data::List(items) => HEADER * items.len() + children(items)?,
        Data::Vector(items) => HEADER + SLOT * items.len() + children(items)?,
        Data::Map(entries) => {
            let mut n = HEADER;
            for (k, v) in entries {
                n = n
                    .saturating_add(ENTRY)
                    .saturating_add(data_bytes(k, depth + 1)?)
                    .saturating_add(data_bytes(v, depth + 1)?);
            }
            n
        }
        _ => 0,
    })
}

/// A copy of a value as data for the host, being made.
///
/// `Data` is a tree, so what the package shares is copied once for each way
/// to reach it: a list of a few objects can be a copy of any size. So the
/// copy is charged as it grows, before each part is allocated, and burns
/// fuel for each part, as if the package had made it. The charge is given
/// back when the copy is handed over: then it is the host's.
struct Copy<'a> {
    m: &'a mut Machine,
    package: u64,
    charge: Charge,
}

impl Copy<'_> {
    /// Fuel for the next piece of work, unless the host has interrupted.
    fn step(&mut self, fuel: u64) -> Result<(), Error> {
        if self.m.stop.load(Ordering::Relaxed) {
            return Err(Error::Interrupted);
        }
        self.m.burn(fuel).map_err(fatal)
    }

    /// Charges the copy for `n` things of `bytes` each, collecting if it
    /// must to make room.
    fn grow(&mut self, n: usize, bytes: usize) -> Result<(), Error> {
        self.m.ensure(n.saturating_mul(bytes)).map_err(fatal)?;
        Ok(self.charge.add(n, bytes)?)
    }

    fn text(&mut self, s: &str) -> Result<String, Error> {
        self.step(s.len() as u64 / 16)?;
        self.grow(1, s.len())?;
        Ok(s.to_string())
    }

    /// Room for `n` items, charged.
    fn items<T>(&mut self, n: usize) -> Result<Vec<T>, Error> {
        self.grow(n, size_of::<T>())?;
        Ok(Vec::with_capacity(n))
    }

    /// How many items the list `v` has.
    fn length(&mut self, mut v: Value) -> Result<usize, Error> {
        let limit = self.m.heap.objects();
        let mut n = 0;
        while v != Value::Nil {
            self.step(1)?;
            let Some((_, rest)) = self.pair(v) else {
                return Err(Error::Host("only proper lists cross".into()));
            };
            v = rest;
            n += 1;
            if n > limit {
                return Err(Error::Host("too deep, or a cycle".into()));
            }
        }
        Ok(n)
    }

    fn pair(&self, v: Value) -> Option<(Value, Value)> {
        match v {
            Value::Obj(h) => match self.m.heap.get(h) {
                Some(Obj::Pair(a, d)) => Some((*a, *d)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Procedures are pinned, so the host can call them back; nesting
    /// deeper than 64 (or a cycle) is refused.
    fn value(&mut self, v: Value, depth: usize) -> Result<Data, Error> {
        if depth > 64 {
            return Err(Error::Host("too deep, or a cycle".into()));
        }
        self.step(1)?;
        let h = match v {
            Value::Unspecified => return Ok(Data::Unspecified),
            Value::Nil => return Ok(Data::Nil),
            Value::Bool(b) => return Ok(Data::Bool(b)),
            Value::Int(n, _) => return Ok(Data::Int(n)),
            Value::Sym(s) => {
                let name = self.m.heap.name_rc(s);
                return Ok(Data::Sym(self.text(&name)?));
            }
            Value::Cap(local) => {
                return Ok(Data::Cap(CapRef {
                    package: self.package,
                    local,
                }));
            }
            Value::Builtin(_) | Value::Constructor(_) => return self.procedure(v),
            Value::Obj(h) => h,
        };
        match self.m.heap.get(h) {
            Some(Obj::Ratio(r, _)) => Ok(Data::Ratio(*r)),
            Some(Obj::Str(s, _)) => {
                let s = s.clone();
                Ok(Data::Str(self.text(&s)?))
            }
            Some(Obj::Closure(..)) => self.procedure(v),
            Some(Obj::Pair(..)) => {
                let n = self.length(v)?;
                let mut items = self.items(n)?;
                let mut rest = v;
                while let Some((x, next)) = self.pair(rest) {
                    items.push(self.value(x, depth + 1)?);
                    rest = next;
                }
                Ok(Data::List(items))
            }
            Some(Obj::Vector(xs)) => {
                let n = xs.len();
                let mut items = self.items(n)?;
                for i in 0..n {
                    let Some(Obj::Vector(xs)) = self.m.heap.get(h) else {
                        return Err(Error::Internal("a vector went away".into()));
                    };
                    items.push(self.value(xs[i], depth + 1)?);
                }
                Ok(Data::Vector(items))
            }
            Some(Obj::Made {
                constructor,
                serial,
                args,
            }) => {
                let (constructor, serial, n) = (*constructor, *serial, args.len());
                self.grow(1, size_of::<Made>())?;
                let name = self.m.constructor_name(constructor).clone();
                let name = self.text(&name)?;
                let mut items = self.items(n)?;
                for i in 0..n {
                    let Some(Obj::Made { args, .. }) = self.m.heap.get(h) else {
                        return Err(Error::Internal("a made value went away".into()));
                    };
                    items.push(self.value(args[i], depth + 1)?);
                }
                Ok(Data::Made(Box::new(Made {
                    name,
                    args: items,
                    serial,
                })))
            }
            Some(Obj::Map(map)) => {
                let n = map.len();
                self.step(n as u64)?;
                self.m
                    .ensure(n.saturating_mul(size_of::<(Key, Value)>()))
                    .map_err(fatal)?;
                let mut entries: Buf<(Key, Value)> = self.m.heap.buf();
                if let Some(Obj::Map(map)) = self.m.heap.get(h) {
                    entries.reserve(n)?;
                    for (k, v) in map {
                        entries.push((k.clone(), *v))?;
                    }
                }
                entries.sort_by(|a, b| a.0.cmp(&b.0));
                let mut items = self.items(n)?;
                for (k, v) in entries.drain() {
                    let k = match k {
                        Key::Bool(b) => Data::Bool(b),
                        Key::Num(n) => Data::from(n),
                        Key::Sym(s) => {
                            let name = self.m.heap.name_rc(s);
                            Data::Sym(self.text(&name)?)
                        }
                        Key::Str(s) => Data::Str(self.text(&s)?),
                    };
                    items.push((k, self.value(v, depth + 1)?));
                }
                Ok(Data::Map(items))
            }
            Some(Obj::Upval(..)) | None => Err(Error::Internal("not a value".into())),
        }
    }

    fn procedure(&mut self, v: Value) -> Result<Data, Error> {
        self.m.ensure(SLOT).map_err(fatal)?;
        self.m.pinned.push(v)?;
        Ok(Data::Procedure(Opaque {
            package: self.package,
            root: self.m.pinned.len() as u32 - 1,
        }))
    }
}

/// The host's rule for a capability one package hands another: it
/// crosses only through here, only if `from` really holds it, and only
/// into a package that declared its effect. The host records it, and
/// `to` gets a record of its own, derived from `from`'s, so revoking
/// `from`'s revokes it too.
pub fn delegate(from: &Package, cap: &Data, to: &mut Package) -> Result<Data, String> {
    let Data::Cap(c) = cap else {
        return Err(format!("not a capability: {}", kind(cap)));
    };
    if c.package != from.id {
        return Err(format!("not a capability {} holds", from.name));
    }
    let id = from
        .m
        .heap
        .caps()
        .get(c.local as usize)
        .copied()
        .ok_or("not a capability the host made")?;
    let new = from
        .m
        .host
        .delegate(id, &from.name, &to.name, &to.effects)?;
    let Value::Cap(local) = to.m.add_cap(new).map_err(|e| e.to_string())? else {
        return Err("not a capability".into());
    };
    Ok(Data::Cap(CapRef {
        package: to.id,
        local,
    }))
}

/// The host's rule for anything else that crosses between packages:
/// plain data, copied. Capabilities, procedures and what a constructor made
/// are refused.
pub fn transfer(value: &Data) -> Result<Data, String> {
    fn check(d: &Data, depth: usize) -> Result<(), String> {
        if depth > 64 {
            return Err("too deep".into());
        }
        match d {
            Data::Cap(_) | Data::Procedure(_) | Data::Made(_) => Err(format!(
                "only plain data crosses between packages, not a {}",
                kind(d)
            )),
            Data::List(xs) | Data::Vector(xs) => xs.iter().try_for_each(|x| check(x, depth + 1)),
            Data::Map(entries) => entries.iter().try_for_each(|(k, v)| {
                check(k, depth + 1)?;
                check(v, depth + 1)
            }),
            _ => Ok(()),
        }
    }
    check(value, 0)?;
    Ok(value.clone())
}

fn kind(d: &Data) -> &'static str {
    match d {
        Data::Cap(_) => "capability",
        Data::Procedure(_) => "procedure",
        Data::Made(_) => "constructed value",
        Data::Map(_) => "map",
        Data::List(_) => "list",
        Data::Vector(_) => "vector",
        Data::Str(_) => "string",
        _ => "value",
    }
}

/// A package's interrupt: a flag the VM checks once every 64
/// instructions, and before every call from the host. Once armed it stays armed until the host disarms it; nothing in the
/// language can see it or clear it.
#[derive(Clone)]
pub struct Interrupt {
    stop: Arc<AtomicBool>,
}

impl Interrupt {
    pub fn arm(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    pub fn disarm(&self) {
        self.stop.store(false, Ordering::SeqCst);
    }

    pub fn is_armed(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

/// The result of [`Package::with_budget`].
pub struct Budgeted<R> {
    pub value: R,
    pub elapsed: Duration,
    /// From the moment the watchdog armed the interrupt to just after
    /// the call returned. `None` if the call finished inside its budget.
    pub interrupt_latency: Option<Duration>,
}

/// A thread that arms a package's interrupt when a call runs past its
/// deadline. It waits for the next deadline between calls, so starting
/// and stopping one costs a lock, not a thread; it ends when dropped.
pub struct Watchdog {
    clock: Arc<(Mutex<Clock>, Condvar)>,
    handle: Option<thread::JoinHandle<()>>,
}

#[derive(Default)]
struct Clock {
    deadline: Option<Instant>,
    fired: Option<Instant>,
    closed: bool,
    /// Until when the thread sleeps: `None` while it waits to be woken.
    sleeping_until: Option<Instant>,
}

fn lock(clock: &Mutex<Clock>) -> MutexGuard<'_, Clock> {
    clock
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Watchdog {
    pub fn new(interrupt: Interrupt) -> Self {
        let clock = Arc::new((Mutex::new(Clock::default()), Condvar::new()));
        let shared = clock.clone();
        let handle = thread::Builder::new()
            .name("ashilla-watchdog".into())
            .spawn(move || {
                let (clock, wake) = &*shared;
                let mut c = lock(clock);
                while !c.closed {
                    c.sleeping_until = c.deadline;
                    c = match c.deadline {
                        None => wake.wait(c).unwrap_or_else(|p| p.into_inner()),
                        Some(deadline) => {
                            let now = Instant::now();
                            if now >= deadline {
                                // Under the lock: once `stop` returns,
                                // this call's deadline can't fire.
                                interrupt.arm();
                                c.fired = Some(now);
                                c.deadline = None;
                                c
                            } else {
                                wake.wait_timeout(c, deadline - now)
                                    .map(|(c, _)| c)
                                    .unwrap_or_else(|p| p.into_inner().0)
                            }
                        }
                    };
                }
            })
            .expect("the system made no thread for the watchdog");
        Watchdog {
            clock,
            handle: Some(handle),
        }
    }

    /// Arms the interrupt `budget` from now, unless stopped first.
    pub fn start(&self, budget: Duration) {
        let (clock, wake) = &*self.clock;
        let mut c = lock(clock);
        c.deadline = Instant::now().checked_add(budget);
        c.fired = None;
        // A thread asleep until an earlier time wakes then and sleeps
        // again until this deadline: calls in a row don't wake it.
        if c.sleeping_until
            .is_none_or(|until| Some(until) > c.deadline)
        {
            wake.notify_one();
        }
    }

    /// Stops the clock; when it fired, if it did.
    pub fn stop(&self) -> Option<Instant> {
        let mut c = lock(&self.clock.0);
        c.deadline = None;
        c.fired.take()
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        lock(&self.clock.0).closed = true;
        self.clock.1.notify_one();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
