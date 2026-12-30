# Functions and values from the host: a survey, and three proposals

2026-12-30. Research: nothing here is decided, and nothing is built.

A program that embeds Ashilla can't add a function to it, nor hand a
program a value of its own kind. airsteel's front needed both, and had to
fake them. ae will want the same for its packages. This looks at how other
embeddable languages do it and what it cost them, and proposes three ways.

**What was read, and how far to trust it.**

- Manuals, headers, security advisories and some source, on 2026-12-30.
- The code in every section is a sketch. None of it was compiled or run.
- What is said of airsteel's front was run, at its `d6a1dff`, with Ashilla
  at `697f1fa`.
- What is said of Steel and Luau in ae comes from ae's own spikes.

**Words used here.** A *host function* is written in Rust and called from
Ashilla. An *opaque value* is made by the host; a program can hold it and
pass it on, and can't look inside or make one.

## 1. What the front has to fake

In a score, `(bars (times 2 line) (transpose -4 line))` is a pattern.
[`score.ashl`](https://github.com/alton-systems/airsteel/blob/main/front/src/score.ashl)
defines the three functions in Ashilla. Each writes its call down in
`state` and gives back `#(%pattern 3)`, a vector with the call's number:

```scheme
(define (%use function args)
  (let ((id (map-ref state '%uses 0)))
    (map-set! state '%uses (+ id 1))
    (%add (vector 'use function (list->vector args)))
    (vector '%pattern id)))
(define (times . args) (%use 'times args))
```

After each form,
[`eval.rs`](https://github.com/alton-systems/airsteel/blob/main/front/src/eval.rs)
takes the list of calls, checks each one, and does the work in Rust.

It works, and nothing here is a way out of the sandbox: a score has no
capability to misuse. But the disguise shows:

| Tried in a score | What happened |
|---|---|
| `(steps (vector '%pattern 0))` | accepted: anyone can make a pattern |
| `(vector-set! p 1 1)` | pattern `p` became another one, with no error |
| `(map-set! state '%items '())` after a track | the track was gone, with no error |
| `(try (times 0 "x...") (lambda (e) "o..."))` | not caught: the check comes after the form has run |

**What a host function wouldn't change.** `bars` can't join its patterns
when it is called. It doesn't know yet whether they are `steps` or
`notes`, which are written differently, nor always how many steps a bar
has. So in every proposal a pattern stays a description of what to do, and
`Pattern::expand` still does it at the end. What goes away is the numbering,
the tag, the list and the late checks.

## 2. What Ashilla has now

- **Builtins** are a fixed table of Rust functions (`src/builtins.rs`).
  Each burns fuel before its work, takes its temporaries from the heap, and
  never calls back into the VM.
- **The host adds nothing to it.** It lends an `Effects` for a call, whose
  methods are fixed: files, and buffers.
- **Two values are opaque already.** A capability is an index into the
  engine's own list. A procedure crosses to the host as a number that only
  works in the package it came from.
- **What crosses is copied**, as a tree of plain `Data`, and charged as it
  is copied.
- **Strings and numbers carry their place**, and an error can point at the
  value it is about. The host asks (`place`, `error_place`); a program
  can't.

And the rules that a proposal has to keep, or ask to change, from
[ADR 0025](https://github.com/alton-systems/ae/blob/main/docs/decisions/0025-ashilla-for-the-light-tier.md):

- Decision 2: only the host makes capabilities, no global holds one, and
  every effect goes through one host function, `Host::invoke`.
- Decision 3: fuel before the work, memory before the allocation, and
  nothing catches running out.
- Decision 7: every builtin is part of the security surface. Growing the
  language takes an ADR.
- Decision 9: hot work stays in Rust, as a host function "behind an effect
  like any other". **It doesn't foresee a host function with no effect**,
  such as `times`.
- The amendment on copies chose not to hand out references to a package's
  objects, "as Lua and Guile do, since every host would then manage how
  long they live".

## 3. How others do it

### Lua, and Luau

- **Declared:** a C function that takes the state and gives back how many
  results it left on the stack. Any host function can be a global.
- **Charged:** memory, if it goes through Lua's allocator. Work, no: the
  count hook [only runs while Lua code
  does](https://www.lua.org/manual/5.4/manual.html#lua_sethook), so one long
  C function is never stopped.
- **Opaque values:** a userdata is a block of memory in Lua's heap, with a
  metatable as its type. Each function has to check the type itself
  (`luaL_checkudata`). A light userdata is a bare pointer, with no type.
- **How they die:** a finalizer, `__gc`, at any point of the program. It can
  [bring the object back to
  life](https://www.lua.org/manual/5.4/manual.html#2.5.3).
- **Errors:** a `longjmp` out of the C function. `luaL_where` adds the file
  and the line of the caller, as text. Never the column, nor the argument's
  place.
- **Determinism:** `next` gives a table's keys in an order that is not
  specified.
- **What went wrong:** finalizers. [Luau removed
  `__gc`](https://luau.org/sandbox): a script that gets hold of one can call
  it on a live object and go on using what it freed, so every method must be
  safe on a dead object. Luau has destructors that only the host sees, run
  right before the memory is freed. It also warns that a rich host API makes
  both limits hard to keep: memory the host allocates isn't counted, and one
  slow C function can't be interrupted.
- **In ae's spike,** mlua panicked when a value reached the wrong VM.

### Guile

- **Declared:** a C function, `scm_c_define_gsubr`, with how many arguments
  it takes.
- **Charged:** not the work. [The
  sandbox](https://codeberg.org/guile/guile/src/branch/main/doc/ref/api-evaluation.texi)
  limits time and allocation, but the heap is only looked at after a
  collection. One large allocation is found after it is made, and the manual
  calls that a weakness of the sandbox.
- **Opaque values:** a [foreign
  object](https://codeberg.org/guile/guile/src/branch/main/doc/ref/libguile-foreign-objects.texi)
  has a type and slots. A slot holds a pointer or a Scheme value. The
  function checks the type.
- **How they die:** by collection, or with a finalizer, about which the
  manual says "it is best to avoid them". It gives three reasons:
  - they run at unexpected times, or never, and usually on another thread;
  - what they free is "invisible to the garbage collector", so the real use
    of memory is higher than it thinks;
  - an object can be finalized while C still works with its field.
- **Errors:** exceptions, thrown from C. Places weren't looked at.
- **Determinism:** its sandbox offers sets of pure bindings, and leaves the
  choice to the host.
- **What went wrong:** the first design. Smobs, whose authors wrote their own
  marking and freeing, are
  [legacy](https://codeberg.org/guile/guile/src/branch/main/doc/ref/api-smobs.texi)
  since foreign objects came.

### Janet

- **Declared:** a table of names, C functions and documentation. The newer
  macros also record the C file and line, for stack traces.
- **Charged:** no fuel and no memory limit were found. The host can interrupt
  the VM, which looks at loops and calls, so not inside a C function.
- **Opaque values:** an [abstract
  type](https://github.com/janet-lang/janet/blob/master/src/include/janet.h)
  is a table of up to 14 functions: free, mark, get, put, compare, hash,
  print, call and others.
- **How they die:** the collector calls `gc`. A value that holds Janet values
  must mark them (`gcmark`).
- **Errors:** `janet_panic` leaves the C function, as in Lua.
- **Determinism:** nothing found that promises it.
- **What went wrong:** memory the collector can't see. A type may only hint
  at it: `janet_gcpressure`, and later `janet_gclive`. The
  [changelog](https://github.com/janet-lang/janet/blob/master/CHANGELOG.md)
  also fixes possible stack corruption by abstract types that change the
  running fiber. And permission came late and is global: `sandbox` turns off
  a kind of effect for the whole VM, not for one piece of code.

### Rhai

- **Declared:** `engine.register_fn("add", |x: i64, y: i64| x + y)`. Types
  are taken from the Rust function. The easiest of all.
- **Charged:** hardly. [One call is one
  operation](https://rhai.rs/book/safety/max-operations.html), however much
  work it does. A function that builds something large should [ask for the
  limit itself](https://rhai.rs/book/rust/context.html), and the manual warns
  that it may [grow a map "without Rhai noticing until the very
  end"](https://rhai.rs/book/safety/max-map-size.html).
- **Opaque values:** any Rust type that is `Clone`. The [size
  check](https://github.com/rhaiscript/rhai/blob/main/src/eval/data_check.rs)
  counts arrays, maps, blobs and strings; a custom type counts as zero.
- **How they die:** Rust's `Drop`, when the last copy goes.
- **Errors:** a `Result`. The function can ask for the position of the call,
  not of an argument.
- **Determinism:** the optimizer [may run a function
  early](https://rhai.rs/book/engine/optimize/volatility.html) if its
  arguments are constant. A function that isn't pure must say so, and the
  default is that it is.
- **What went wrong:** defaults. Limits are off until the host sets them, and
  the wrong guess about purity changes what a script means.

### Steel

- **Declared:** `engine.register_fn("name", function)`, as in Rhai.
- **Charged:** no. ae's spike found no limit on memory or recursion, and one
  huge allocation aborts the process.
- **Opaque values:** any Rust type that implements `Custom`. The host can also
  lend a `&mut` for one call.
- **How they die:** reference counts, and a mark and sweep for cycles. A type
  can take part in dropping nested values one by one, so that a deep one
  doesn't overflow the stack.
- **Errors:** a `Result`. The VM adds the place of the call if the error has
  none.
- **Determinism:** nothing found that promises it.
- **What went wrong:** the lent `&mut` is a raw pointer with its lifetime
  erased, in a module that opens with ["here be
  dragons"](https://github.com/mattwparas/steel/blob/master/crates/steel-core/src/gc.rs).
  ae's spike found worse for us: a registered module is shared and writable
  by every engine on the thread, so one package could run code in another.

### WebAssembly's component model

- **Declared:** in an interface with types (WIT). A component states what it
  imports, and can call nothing else.
- **Charged:** by fuel, for the guest's own instructions. In Wasmtime, what a
  guest copies to the host is limited apart, for each call
  ([`set_hostcall_fuel`](https://docs.rs/wasmtime/latest/wasmtime/struct.Store.html#method.set_hostcall_fuel)).
- **Opaque values:** a [resource](https://github.com/WebAssembly/component-model/blob/main/design/mvp/Explainer.md)
  stays with whoever made it. The other side has a number, an index into its
  own table, so it can't be forged, and a use with the wrong type traps.
- **How they die:** by hand. `own` is given away or dropped; `borrow` lasts
  for one call, and the runtime checks that it was given back. No collector.
- **Errors:** a typed `result`, or a trap that ends everything. No places.
- **Determinism:** the best documented. Wasmtime's [page on
  it](https://github.com/bytecodealliance/wasmtime/blob/main/docs/examples-deterministic-wasm-execution.md)
  starts with the host: give no function that isn't deterministic. It also
  asks for fuel rather than a clock to stop a program.
- **What went wrong:** what the host holds for the guest.
  - [GHSA-852m-cvvp-9p4w](https://github.com/bytecodealliance/wasmtime/security/advisories/GHSA-852m-cvvp-9p4w):
    guests could make handles, and have the host copy and allocate, with no
    limit. The advice is that every embedder audits its own functions.
  - [GHSA-q554-3cjc-rx7p](https://github.com/bytecodealliance/wasmtime/security/advisories/GHSA-q554-3cjc-rx7p):
    the table of handles itself was charged to no limit.
  - [GHSA-5fhj-g3p3-pq9g](https://github.com/bytecodealliance/wasmtime/security/advisories/GHSA-5fhj-g3p3-pq9g):
    host references freed while in use. The fuzz target that should have
    found it "was mistakenly not performing any actual work".

### Side by side

| | Work of a host function | Memory of an opaque value | Its type | Its end | Place of an error |
|---|---|---|---|---|---|
| Lua | not counted | counted, in Lua's heap | each function checks | finalizer | line of the call |
| Luau | not counted | the host's isn't | each function checks | destructor, host only | not looked at |
| Guile | not counted | invisible if `malloc`ed | each function checks | finalizer, another thread | not looked at |
| Janet | not counted | a hint | each function checks | `gc` callback | C file and line |
| Rhai | one operation | counts as zero | by Rust's types | `Drop` | the call |
| Steel | not counted | not counted | by Rust's types | `Drop`, and a sweep | the call |
| Components | copies only | limited since 2026 | the runtime checks | by hand | none |

**Our reading:**

1. **None of these charges a host function for its work by itself.**
   No VM can measure Rust from outside. What a VM can do is make charging the
   only way to get anything, as Ashilla's heap does for builtins.
2. **Memory held for a program is where most went wrong**, and late.
3. **Finalizers that a program can see or time are regretted.** Destructors
   that only the host sees are not.
4. **None that we read about says where the wrong argument was written.**
   Ashilla can already: its strings and numbers know.
5. **None can stop a host function from doing I/O.** It is the host's code.
   Only what it is *given* can be limited.

### Where capabilities fit

A capability and an opaque value look alike: neither can be made or opened
by a program. They differ in what they mean.

- **A capability is authority.** It has a holder, a parent, a record, and can
  be revoked. Each use is logged.
- **An opaque value is data.** A pattern lets nobody do anything.

Mixing them up goes wrong in both directions. If a file handle is "just an
opaque value", authority travels with no record. If a pattern is a
capability, the log fills with music, and the word stops meaning anything.
So a proposal has to say which is which, and refuse a capability inside an
opaque value.

## 4. What stays forbidden, in every proposal

- **A host function never grants authority by itself.** Registering one gives
  a program a name, not a permission. It can't return a capability, nor put
  one inside a value. Those still come only from `grant`, `narrow` and
  `delegate`.
- **No I/O without a capability.** A function that reads or changes anything
  outside its arguments is an effect: it takes a capability and goes through
  `Host::invoke`. Rust can't enforce this on the host's own code, so it is a
  rule for review, as it is for builtins.
- **No calling back into the VM** from a host function. It is the rule that
  builtins keep today.
- **No catching** the interrupt, or running out of fuel or memory, not even by
  a host function that ignores the error: the VM looks again when it returns.
- **No finalizer that a program can see**, call or time.
- **No opaque value across packages.** Like a procedure, it works only where
  it was made. A mistake is an error, never a panic.
- **No looking inside.** It prints as `#<bars>`, with no address and no
  number, and isn't a key of a map. `equal?` says only whether two are the
  same one.
- **No changing one** after it is made. So there are no cycles, and nothing
  to keep in step.
- **No `unsafe`, no loading of libraries, no lent `&mut`.**
- **A program can't register anything**, and can't redefine what the host
  registered, only shadow it in its own module, as with builtins.

## 5. Three proposals

In all three, a score is written as today:

```scheme
(track "bass"
  (instrument "synth")
  (notes (bars (times 2 line) (transpose -4 line))))
```

and the four rows of section 1 change like this:

| | A. Constructors | B. Pure functions | C. One gate |
|---|---|---|---|
| Making a pattern by hand | impossible | impossible | impossible |
| Changing one | impossible | impossible | impossible |
| Erasing a track through `state` | still possible | still possible | impossible |
| `try` around `(times 0 "x")` | still not caught | caught | caught |

### A. Constructors: the VM writes the call down

The host gives names, and how many arguments each takes. Calling one runs no
Rust of the host's. It makes an opaque value that holds the name and the
arguments, and the host reads it when the program is done. It is what the
front does today, done by the VM.

```rust
let mut score = Package::new("score", &[], &host, LIMITS)?;
score.constructor("bars", 1..)?;
score.constructor("times", 2..=2)?;
score.constructor("transpose", 2..=2)?;
```

The value crosses as a new kind of data, `Data::Made`, with a serial number
that tells two uses apart:

```rust
/// A pattern as the front has it today, from what Ashilla made.
fn arg(package: &Package, data: &Data, path: &mut Vec<usize>) -> Result<Arg, Wrong> {
    let made = match data {
        Data::Str(text) => return Ok(Arg::text(text, package.place(path))),
        Data::Made(made) => made,
        other => return Err(not("a pattern", other, package.place(path))),
    };
    let mut part = |i: usize| {
        path.push(i);
        let arg = arg(package, &made.args[i], path);
        path.pop();
        arg
    };
    let recipe = match made.name.as_str() {
        "bars" => Recipe::Bars((0..made.args.len()).map(part).collect::<Result<_, _>>()?),
        "times" => Recipe::Times(count(&made.args[0])?, part(1)?),
        _ => Recipe::Transpose(semitones(&made.args[0])?, part(1)?),
    };
    Ok(Arg::made(made.serial, recipe))
}
```

`score.ashl` loses `%use` and the three functions. It keeps `%add` and
`%take`, for tracks and settings, since a track is something a score *does*,
not a value it gives.

- **Charged:** as a vector of the arguments, and one unit of fuel for each.
  No new rule.
- **Its end:** it is an object like any other. There is nothing to destroy.
- **Places:** `place` walks through it, as through a list.
- **Determinism:** nothing of the host's runs, so nothing can break it.
- **What it can't do:**
  - answer. There can be no `(pattern-steps p)`, nor any host function that
    computes something for a package of ae's;
  - refuse a wrong argument when it is called. Only their number is checked;
  - keep sharing. Results cross as a tree, so a value used in many places is
    copied for each, and charged. Today a number stands for it;
  - nest as deep. What crosses nests at most 64 deep, and a track takes a few
    of those; the front allows 64 functions.
- **In the language:** one kind of value. No new syntax and no new builtin.
- **In the fuzzers:** the package registers two or three constructors, and the
  generator calls them, nested and shared. It checks that none reaches the
  `reader` package, and that the copy stays within its charge.
- **In the ADR:** an amendment for the new kind of value. Decision 9 stays as
  it is, since no host function runs.

### B. Pure functions, and values in the heap

The host registers a Rust function. It gets the arguments and a `Call`, and
gives back plain data or an opaque value.

```rust
score.function("bars", 1.., bars)?;
score.function("times", 2..=2, times)?;
score.function("transpose", 2..=2, transpose)?;
```

**It is a `fn`, not a closure**, so nothing is captured with it: no file, no
`Host`, no counter. Short of a global of the host's own, it has its arguments
and nothing else. `Call` has no way to reach `Host` or `Effects`.

```rust
/// What one use of a function does. The patterns it was given are its parts.
enum Recipe {
    Bars,
    Times(u32),
    Transpose(i32),
}

fn times(call: &mut Call) -> Result<Answer, Refused> {
    let n = call.int(0).and_then(|n| u32::try_from(n).ok()).filter(|n| *n >= 1);
    let n = n.ok_or_else(|| call.refuse(0, "`times` takes a number from 1"))?;
    pattern(call, 1)?;
    call.make(size_of::<Recipe>(), 1.., || Recipe::Times(n))
}

fn transpose(call: &mut Call) -> Result<Answer, Refused> {
    let by = call.int(0).filter(|by| (-127..=127).contains(by));
    let by = by.ok_or_else(|| call.refuse(0, "`transpose` takes whole semitones"))?;
    pattern(call, 1)?;
    call.make(size_of::<Recipe>(), 1.., || Recipe::Transpose(by as i32))
}

fn bars(call: &mut Call) -> Result<Answer, Refused> {
    (0..call.len()).try_for_each(|i| pattern(call, i))?;
    call.make(size_of::<Recipe>(), 0.., || Recipe::Bars)
}

/// Argument `i` is a string, or what one of these three made.
fn pattern(call: &mut Call, i: usize) -> Result<(), Refused> {
    match call.str(i).is_some() || call.opaque::<Recipe>(i).is_some() {
        true => Ok(()),
        false => Err(call.refuse(i, "a pattern is a string, or made by a function")),
    }
}
```

- **Work:** `call.burn(n)` before it, as in a builtin. It also looks at the
  interrupt. Forgetting it is a bug the VM can't see; a call burns a little
  for each argument in any case.
- **Memory:** `call.make(bytes, parts, build)` charges first and only then
  runs `build`. The host says how many bytes, and a wrong number is a hole:
  Rhai's zero. Each host needs its own test against the real allocator.
- **Parts:** the arguments a value was made from (`1..` is all but the first)
  belong to the VM, not to the Rust value. This matters twice:
  - if a pattern held an `Rc` of another, the collector would give back the
    charge of one that is still alive;
  - and dropping a chain of a million would overflow Rust's stack, which
    aborts ae. The VM's sweep doesn't recurse.
- **Its end:** `Drop`, when the sweep frees it, or with the package. The host
  should put nothing in it whose `Drop` does anything but free memory.
- **Crossing:** no copy. `Data::Opaque` says only that there is one.
  `package.opaque::<Recipe>(&[0, 2])` lends it, and a longer path goes on into
  its parts, until the next call, as `place` does now. Sharing is kept, and
  nothing is pinned.
- **Places:** `call.refuse(0, ...)` is about argument 0, so `error_place`
  points at the `0` in `(times 0 "x")`, and `try` can catch it.
- **Determinism:** no captured state helps. A clock, or the order of a
  `HashMap`, is still possible and has to be caught in review. A check that
  calls each function twice and compares is cheap in tests.
- **What it can't do:** anything with memory of its own. `nth_use`, which use
  of a function it was, needs a counter. The VM can number the values it
  makes, as in A. And tracks still go through `state`.
- **In the language:** one kind of value, and names from the host in the base
  library. `eval-in` promises "nothing visible but the base library", so
  someone has to say if these are in it.
- **In the fuzzers:** the `eval` target registers functions of its own that
  make, nest, refuse, burn all the fuel, ask for too much, and ignore an
  error. They go into the generator in `tests/generate/`, since they aren't in
  `words.dict`. A counter proves that values were made: Wasmtime's empty
  target is the warning. New rows in `tests/real_heap.rs` and
  `tests/real_heap_peak.rs`, an attack for each rule of section 4, and the
  probe that calls every base procedure on a closure that holds a capability
  (`no_procedure_reaches_into_a_closure`) tries opaque values too.
- **In the ADR:** decision 9 has to allow a host function with no effect, and
  say what "pure" asks of it. Decision 7 has to say who reviews one: it isn't
  in the language, but it is in the trusted base of whoever embeds it.

### C. One gate: a host call through a capability

One builtin, `host-call`. The host defines an effect of its own, and grants a
capability for it. Everything else is a request, through `Host::invoke`, to
the `Effects` it lent.

```rust
const SCORE: Effect = Effect::Host("score.write");

let mut package = Package::new("score", &[SCORE], &host, LIMITS)?;
package.grant("score", host.host_cap(SCORE))?;
let (result, score) = host.lend(Score::default(), || package.run(source));
```

`score.ashl` gives the names, so a score doesn't change:

```scheme
(define score (map-ref caps 'score))
(define (bars . ps) (apply host-call score 'bars ps))
(define (times . args) (apply host-call score 'times args))
(define (transpose . args) (apply host-call score 'transpose args))
```

The lent value keeps the patterns, in a table. A program has only handles:

```rust
#[derive(Default)]
struct Score {
    made: Vec<Made>,
    tracks: Vec<RawTrack>,
}

impl Effects for Score {
    fn call(&mut self, call: &mut HostCall) -> Result<Answer, Refused> {
        // Before anything is allocated.
        call.charge(size_of::<Made>() + call.len() * size_of::<Arg>())?;
        let recipe = match call.op() {
            "bars" => Recipe::Bars(self.patterns(call)?),
            "times" => Recipe::Times(count(call, 0)?, self.pattern(call, 1)?),
            "transpose" => Recipe::Transpose(semitones(call, 0)?, self.pattern(call, 1)?),
            "track" => return self.track(call),
            op => return Err(call.unknown(op)),
        };
        let made = self.numbered(recipe);
        self.made.push(made);
        call.handle(self.made.len() - 1)
    }
}
```

- **Charged:** arguments are copied to the host and charged, as results are
  now. What the host keeps is only charged if it says so, with `call.charge`.
  **This is where Wasmtime went wrong**, so the VM should at least charge each
  handle and limit how many live at once.
- **Their end:** when the sweep finds a handle dead, its number goes on a list,
  and the host is told after the call, never during it. A host may ignore it
  and drop everything at the end, as the front would.
- **Crossing:** the host already has it all. `%add` and `%take` go away too,
  and with them the last thing a score could break through `state`.
- **Places:** the copy has to bring the place of each argument with it, since
  the work is done before `place` can be asked. An error is about an argument,
  as in B.
- **Determinism:** the host has state, so the same call can answer differently.
  That is right for an effect. For a pattern it is one more thing to review.
- **What it costs:**
  - a pure function needs a capability, against section 3's "a pattern is
    data". Today a score holds none, which is easy to explain;
  - each use is logged. The front allows 10,000 uses of its functions, and the
    log keeps 10,000 events;
  - `Host::invoke` holds the host's state while it works, so the lent code
    can't use `Host`. It would panic. That needs a design, or a clear rule;
  - `Effects` has seven methods, all for an editor's files and buffers. The front would have to
    refuse each one, or they need a default.
- **In the language:** one builtin, `host-call`, and a kind of value for
  handles. **It is the last builtin a host needs, and that cuts both ways:**
  after it, ae can grow what packages reach with no ADR here.
- **In the fuzzers:** `host-call` goes into `fuzz/words.dict`. The target lends
  a toy backend that makes handles, drops them, refuses and answers. New
  checks: a handle never works after its capability is revoked, nor in another
  package; and the host's table is no larger than what was charged.
- **In the ADR:** decision 2 stays, word for word. Decision 7 has to say that
  each operation behind `host-call` is reviewed as a builtin is. The
  `Effect` list becomes open, so `package.toml` in ae has to know its names.

### Compared

| | A. Constructors | B. Pure functions | C. One gate |
|---|---|---|---|
| Host code runs during the program | no | yes | yes |
| New in the language | a kind of value | a kind of value, names | a builtin, a kind of value |
| What the VM can't check | nothing new | the bytes declared, the fuel, purity | the same, and what the host keeps |
| Can answer a program | no | yes | yes |
| Can do an effect | no | no | yes |
| Program needs a capability | no | no | yes |
| The front loses | `%use`, the tag | `%use`, the tag, late checks | all of `score.ashl`'s bookkeeping |
| For ae's packages | descriptions of what to show | computing: matching, measuring, sorting | anything, with permission |

They aren't exclusive. A is B with the functions left out. C could come
later, or beside B, for what is really an effect. Doing nothing is possible
too: the front works, and its four oddities hurt only who writes them.

## 6. Open questions for Gabriel

1. **What will ae's packages ask for first?** If it is effects (agents,
   notifications, highlights), that points to C, or to more methods in
   `Effects`. If it is computing, to B. airsteel alone is served by A.
2. **May a function without an effect exist?** Decision 9 says "behind an
   effect like any other". A avoids the question, B needs a yes, and C is for a no.
3. **Is "pure" good enough as a promise?** Nothing in Rust stops a `fn` from
   reading a file. Is a rule and a review enough, as for builtins?
4. **Who answers for a wrong number of bytes?** A host that declares too few
   breaks the memory limit for itself. Is a test kit in Ashilla, which a host
   runs on its own functions, worth having?
5. **Should `try` catch what a host function refuses?** In A it can't.
6. **Does code in `eval-in` see the host's functions?** Seeing them gives no
   authority. Not seeing them keeps its promise simple.
7. **Are they for every package, or declared in `package.toml`**, as effects
   are? A name that is there or not depending on the host makes a package
   less portable.
8. **What about tracks?** Should `track` stay a record in `state`, which a
   score can erase, or is that reason enough for C?
9. **Two uses of one pattern:** the studio wants to know which use of `times`
   a note came from. Is a serial number from the VM enough, or does it have to
   count each function apart, with the uses that were thrown away, as now?
10. **Third-party packages** wait for decision 8. Does the outside review have
    to cover ae's own host functions too?
