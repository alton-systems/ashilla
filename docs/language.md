# The Ashilla language

*Moved from ae's [`docs/ashilla.md`](https://github.com/alton-systems/ae/blob/d6604f0/docs/ashilla.md)
on 2026-12-30, when Ashilla got its own repository. What ae adds as a host
(the `>(` line, `init.ashl`, its packages) stayed there.*

Ashilla is a small Lisp for extending a program from the inside. Source
files end in `.ashl`. It looks like Scheme, and if you have written some
Scheme or Clojure you can read it already. It is not trying to be a
general Lisp, though: it is a language for packages that live inside
another program (the **host**), can be stopped at any moment, and reach
the outside world only through what they were given.

This page is for people writing Ashilla. To embed it, see the
[README](../README.md); for why it is built this way, and the attacks it
was tested against, [the report](report.md). To try it:

```sh
cargo run --example repl
```

## A first look

```scheme
;; Count the lines of a buffer that are longer than `limit`.
(define (long-lines text limit)
  (let loop ((i 0) (start 0) (count 0))
    (cond ((= i (string-length text))
           (if (> (- i start) limit) (+ count 1) count))
          ((= (string-ref text i) 10)            ; a newline
           (loop (+ i 1) (+ i 1) (if (> (- i start) limit) (+ count 1) count)))
          (else (loop (+ i 1) start count)))))

(define (report)
  (let ((text (car (cdr (buffer-read (map-ref caps 'buffer))))))
    (long-lines text 80)))
```

Nothing here is unusual for a Lisp. What is particular to Ashilla is
`caps`: the package didn't open the buffer, it was handed a capability
for it.

## Data

| type | written | notes |
|---|---|---|
| booleans | `#t` `#f` (`#true` `#false`) | only `#f` is false: `0` and `'()` are true |
| integers | `42` `-7` | 64-bit. Overflow is an error, never a wrap or a bignum |
| rationals | `1/3` `0.53` `-0.5` | exact: `0.53` is 53/100; see "Numbers" |
| strings | `"line\n"` | immutable UTF-8, indexed by byte |
| symbols | `'name` | interned per package |
| the empty list | `'()` | |
| pairs and lists | `(cons 1 '())`, `'(1 2 3)` | dotted pairs too: `'(1 . 2)` |
| vectors | `#(1 2 3)`, `(make-vector 8 0)` | fixed length, mutable slots |
| maps | `(make-map)` | keys are booleans, numbers, symbols or strings, compared by content |
| procedures | `(lambda (x) x)`, `car` | |
| capabilities | (none) | only the host makes them; see below |
| made values | (none) | what a host's constructor returns; see below |

There are no floats, no characters and no bignums. A string is bytes:
`(string-ref s i)` returns the byte at `i` as an integer,
`(substring s start end)` refuses to cut a character in two, and
`(codes->string '(104 105))` builds a string from code points.

`eq?` is identity, but two equal numbers are always `eq?`; `equal?`
compares structure (lists, vectors, maps, strings). `repr` gives any value's written form as a string.

The base library: arithmetic (`+ - * / quotient remainder modulo min max
abs`), comparison (`= < > <= >=`), bits (`bit-and bit-or bit-xor
shift-left shift-right`), predicates (`null? pair? list? symbol?
string? vector? map? procedure? boolean? number? integer? capability?
not`),
lists (`cons car cdr list length reverse append list-ref map for-each
filter fold`), vectors (`make-vector vector vector-ref vector-set!
vector-length vector-fill! list->vector vector->list`), strings
(`string-length string-ref substring string-append string=? string<?
number->string number->decimal string->number symbol->string
string->symbol`), maps
(`make-map map-ref map-set! map-delete! map-has? map-keys
map-count`), and `apply`, `error`, `raise`, `eval-in`.

### Numbers

A number is an integer or an exact rational, and nothing is ever rounded:

```scheme
(= (+ 0.1 0.2) 0.3)          ; => #t
(/ 1 3)                      ; => 1/3
(* 3 (/ 1 3))                ; => 1
```

- **Written** as a fraction, `1/3`, or a decimal, `0.53`, which is the
  same number as `53/100`. Both need a digit on each side of the `/` or the
  point, and take one sign, in front. `.5`, `5.` and `1e3` are names, not
  numbers, and the error for one says what to write: `unbound variable: .5
  (write 0.5)`.
- **One form each.** A rational is kept in lowest terms, with the sign on
  the numerator, and one equal to an integer is that integer: `2/4` is
  `1/2`, and `4/2` and `2.0` are `2`. `integer?` tells which it is;
  `number?` is true of both.
- **`/` is exact**, for integers too: `(/ 1 2)` is `1/2`, and `(/ x)` is
  1/x. To divide and drop the rest, use `quotient`.
- **`quotient`, `remainder` and `modulo` take rationals.** `quotient` says
  how many times the second goes into the first, toward zero, always as an
  integer; the others, what is left, with the sign of the first
  (`remainder`) or of the second (`modulo`). For a time in bars, the bar is
  `(quotient 7/2 1)`, which is 3, and the place in it `(modulo 7/2 1)`,
  which is `1/2`.
- **What counts or indexes is an integer**: bits, a vector's length, a
  position in a list or a string.
- **Overflow is an error.** The numerator and the denominator, in lowest
  terms, are 64-bit each. A result that doesn't fit is never rounded, nor
  is a sum on the way to one, in `(+ a b c)`. Adding fractions of
  unrelated denominators gets there soon: 1/2, 1/3, 1/5 and so on through
  the primes do with the sixteenth.
- **Printed as a fraction**: `repr` and `number->string` give `"53/100"`,
  which every rational has, and which says it is exact. `(number->decimal
  0.53)` gives `"0.53"`, and `#f` for one whose decimal never ends, like
  `1/3`. `string->number` reads both back, and gives `#f` for what isn't a
  number or doesn't fit.

A rational takes 64 bytes of the package's memory, where an integer takes
none of its own, and arithmetic on it burns more fuel.

### Where a value was written

A string or a number read from source remembers where, for the program that
embeds Ashilla: an editor can go from a value to its text, and point at the
one an error is about. Code can't see it, and it changes nothing: two equal
values are equal wherever they were written. Passing a value on keeps its
place; computing one, even an equal one, gives a value with none. The
[README](../README.md#where-a-value-was-written) has the functions a host
calls. Of calls, only a constructor's has a place.

### Constructors from the host

A host may give a package procedures of its own, called **constructors**. One
only writes its call down: it runs nothing, and returns a new value that
holds its name and its arguments. A host for music might give `times`:

```scheme fragment
(define twice (times 2 "x . o ."))       ; prints as #<times>
(list twice twice (times 2 "x . o ."))   ; the first two are the same one
```

- **It can't be opened or changed.** There is no way back to the arguments,
  and no other way to make one. It isn't a key of a map. `eq?` and `equal?`
  say only whether two are the same one: two calls never are.
- **Only the number of arguments is checked when it is called.** Whether they
  make sense, the host says later, when the call has ended. So `try` catches
  `times: expected 2 argument(s), got 1`, and not a `times` of a wrong
  pattern.
- **An argument that can change still can.** A vector or a map given to one
  isn't copied until the result crosses to the host.
- **It is a name like one of the base library's.** A module may define it
  again for itself. `eval-in` doesn't show it, unless it is in the bindings.
- **It stays in its package.** It gives no authority, and doesn't cross to
  another.

It takes the memory of a vector of its arguments, and a unit of fuel for each.
The host can also ask which calls a run made and where each was written, to
point at one whose value was lost. That record takes 16 bytes for each call,
even when its value is gone, until the host calls the package again.

## Special forms

`quote` (and `'x`), `if`, `define`, `set!`, `lambda`, `let`, named
`let`, `let*`, `letrec` (and `letrec*`), `begin`, `cond` (with
`else`), `and`, `or`, `when`, `unless`, `define-syntax`, and `try`.
Square brackets read like parentheses. Comments are `;` to the end of
the line, or `#| ... |#`.

Every call in tail position is a proper tail call, mutual recursion
included, so a loop is a function that calls itself:

```scheme
(define (sum-to n)
  (let loop ((i 0) (acc 0))
    (if (> i n) acc (loop (+ i 1) (+ acc i)))))
```

Recursion that isn't in tail position works too, to whatever depth the
package's memory allows; there is no fixed stack limit.

**Errors.** `(error "message" irritant ...)` raises an error with a
message, `(raise value)` raises any value. `(try expr handler)` runs
`expr`, and if it raises, calls `handler` with the message string or
the raised value:

```scheme
(try (car '()) (lambda (e) 'empty))          ; => empty
(try (raise 'not-found) (lambda (e) e))      ; => not-found
```

Running out of fuel or memory, and the host's interrupt, are not
errors in this sense: `try` can't catch them. They end the whole call.

**Macros** are `syntax-rules`, defined at a module's top level, and
hygienic: a name the template introduces can't capture the user's
variables, and the user's variables can't capture the template's.

```scheme
(define-syntax swap!
  (syntax-rules ()
    ((_ a b) (let ((tmp a)) (set! a b) (set! b tmp)))))
```

A macro is a template. Expanding it runs no code, so there is nothing
at compile time a package could use to do something it couldn't do
at run time. There is no quasiquote.

## Modules, state and reloading

A package's source is a module: its top-level `define`s are the
module's globals. The host loads a chunk of source as a new version of
the module, and can replace the whole module with a new one, while the
package is in use. A function redefined this way changes for every
caller, including closures saved earlier, which look globals up by
name.

So that a version is something the host swaps as a whole, globals
can't be changed at run time: `(set! some-global ...)` is a compile
error. A package keeps what must survive between calls, and between
versions, in `state`, a map every chunk receives:

```scheme
(define (bump)
  (map-set! state 'count (+ 1 (map-ref state 'count 0)))
  (map-ref state 'count))
```

`set!` works on local variables, including ones a closure captured.

## Capabilities

A package can do nothing outside itself on its own. There is no
`open`, no `require`, no environment variable, no way to name a file
or a buffer and reach it. Every effect goes through a **capability**:
an opaque value the host made, which stands for one permission (read
files under one directory, edit one buffer). The only builtins that
reach the host take one as their first argument:

```scheme fragment
(read-file cap "notes/todo.txt")         ; a file under cap's directory
(narrow cap "notes")                     ; a new capability, narrower
(buffer-read cap)                        ; => (version text)
(buffer-read cap start end)              ; => (version text), of those bytes
(buffer-selections cap)                  ; => (version ((anchor head) ...))
(buffer-line-count cap)                  ; => (version count)
(buffer-line-of cap at)                  ; => (version line)
(buffer-line cap line)                   ; => (version start content-end end)
(buffer-edit cap version changes)        ; see "Edit transactions"
(buffer-edit cap version changes selections)
(buffer-open cap name text)              ; shows text in *name*
```

**Receiving.** A package declares the effects it needs, such as
`fs.read` or `buffer.edit`. The host grants a capability for an effect
the package declared, possibly narrower than the whole of it, and
names it in `caps`, a map every chunk's top level receives:

```scheme
(define (fs) (map-ref caps 'fs))
```

Nothing in the language can make a capability: there is no
constructor, an integer is not one, and printing one shows only
`#<capability>`. A value that merely looks like one is refused by the
host.

**Narrowing.** `(narrow cap "dir")` returns a new capability for a
subdirectory. It can't be widened back: `..`, absolute paths and
symbolic links that lead out are all refused, and narrowing a
narrowed one only goes further in. Use it to hand on less than you
hold.

**Passing on.** Inside a package a capability is an ordinary value:
pass it to a function, keep it in `state`, close over it. To run code
with only some of your authority, give it to `eval-in`, which compiles
a string with nothing visible but the base library and the bindings
you list:

```scheme fragment
(eval-in (list (cons 'docs (narrow (fs) "docs")))
         "(read-file docs \"index.txt\")")
```

That code can't see your globals, your locals, `caps` or `state`;
only `docs`.

A capability can do only what its effect allows, and the program that
embeds Ashilla may ask for more: it approves each use before performing
it, by a policy of its own. Every use, allowed or refused, is recorded.

**Opening a buffer.** `(buffer-open cap "outline" text)`, with a
capability for `buffer.open`, shows `text` in a read-only buffer: a new
one, or the one the same package opened before, brought up to date. The
capability reaches only the package's own buffers. A package says what,
never where: the function takes no place. What a name may be, how much
fits and where it shows are the host's to decide.

Between packages, capabilities don't travel by themselves. Only plain
data crosses from one package to another; a capability crosses only
when the host passes it on, and only to a package that declared its
effect. The host records every grant, narrowing, hand-over and use
(and keeps the newest 10,000 of them), and when it revokes a capability,
everything narrowed or passed on from it stops working too.

## Limits

Each package runs under limits the host sets, and none of them can be
caught or lifted from inside:

- **Memory.** Each package has its own budget (64 MiB by default),
  and everything it makes is charged to it before it is allocated:
  values, symbols, compiled code, the call stack, the compiler's
  work. Going over it ends the call with "out of memory"; nothing is
  allocated past it, and other packages aren't affected. A file or a
  buffer that wouldn't fit is refused before it is read.
- **Fuel.** Each call from the host gets a number of instructions
  (a billion by default), and builtins burn fuel in proportion to
  their work. Compiling and macro expansion burn it too.
- **The interrupt.** The host can stop a call at any time, from
  another thread, such as when a command takes too long. The VM
  notices within 64 instructions, about a microsecond.
- **What crosses to the host is charged too.** The host gets a copy, with
  each shared part copied once for each place it is in: a list that holds
  another twice, 22 times over, is 22 small lists here and 4 million items
  there. The copy burns fuel and has to fit in the memory the package has
  left, or the call ends with the same errors. It is the host's once it is
  handed over, and the package gets the room back.
- **Shapes.** Source can nest at most 200 deep, a call written in the
  source takes at most 65,535 arguments and a function at most 65,535
  variables, and data handed to the host nests at most 64 deep.

After any of these, the package is still usable; only the call ended.

## Edit transactions

A package edits a buffer in a transaction with an author, against the
version it read.

```scheme
(define (buf) (map-ref caps 'buffer))

;; Put `text` at the start of the buffer.
(define (prepend text)
  (let* ((snapshot (buffer-read (buf)))
         (version (car snapshot)))
    (buffer-edit (buf) version (list (list 0 0 text)))))
```

- `buffer-read` returns `(version text)`. Given a byte range,
  `(buffer-read cap start end)`, it returns that part of the text only;
  a range out of the text, or cutting a character, is an error.
- **Lines.** A line ends after a `"\n"`, and the `"\r"` before it, if
  there is one, is part of its break; the last line has none, and is
  empty when the text ends in a break. `(buffer-line-count cap)`
  returns `(version count)`. `(buffer-line-of cap at)` returns
  `(version line)`, the line (from 0) byte `at` is in. `(buffer-line
  cap line)` returns `(version start content-end end)`: where the line
  starts, where its content ends before its break, and where it ends
  after it. A host with an index of lines answers from it, so they can
  cost the same in a long buffer as in a short one: a command that works
  on a few lines should read those, not the whole text. They are reads,
  like `buffer-read`.
- `buffer-selections` returns `(version selections)`: the buffer's
  selections in that version, each `(anchor head)` in bytes, the
  primary first and the rest in the order they come in the text. A
  cursor with nothing selected has its anchor at its head. It is a
  read, like `buffer-read`: the `buffer` capability allows it, and it
  needs no effect of its own.
- `buffer-edit` takes the version the package read and a list of
  changes, each `(start end text)`: replace bytes `start` to `end` of
  that version with `text`. It returns the buffer's new version.
- `buffer-edit` may take a fourth argument: where the selections land,
  in the same shape `buffer-selections` gives them, as bytes into the
  new version. Selections out of range, or cutting a character, refuse the
  whole edit. Without it, the host decides where the cursors go.
- **All or nothing.** The changes apply together, or not at all: if
  any overlaps another, is out of range or cuts a character, the
  buffer doesn't change.
- **Against the version read.** If the buffer changed since, the edit
  is refused as stale. Reading again and retrying is the package's
  job:

  ```scheme
  (define (append-line text)
    (let retry ((tries 0))
      (let* ((s (buffer-read (buf)))
             (end (string-length (car (cdr s)))))
        (try (buffer-edit (buf) (car s) (list (list end end text)))
             (lambda (e) (if (< tries 3) (retry (+ tries 1)) (raise e)))))))
  ```

- **The author is who holds the capability.** The host records the
  edit as made by the package that holds the capability it went
  through, not by anything the package says. A package that was handed
  a capability by another edits as itself.

One `buffer-edit` is one entry in the buffer's history, however many
changes it carries.
