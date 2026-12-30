---
name: ashilla
description: Write, run and fix Ashilla (.ashl files), the small Lisp that ae's packages, init.ashl and the >( line are written in. Use for its capabilities, buffer edits, state between calls, limits and error messages.
license: MPL-2.0
---

# Writing Ashilla

Ashilla looks like Scheme and is much smaller. If a name isn't in the list
below, it doesn't exist: write it yourself. Code reaches files and buffers
only through **capabilities**, values the host puts in the map `caps`.

## The loop

1. Find out what you get: which names are in `caps`, what the host calls,
   and with what. In ae, that is in
   [its guide](https://github.com/alton-systems/ae/blob/main/docs/ashilla.md).
2. Write small functions that take text and return data, and one at the
   end that reads, decides and edits.
3. Run it, from the root of Ashilla's repository. The REPL loads the files
   and evaluates each line you give it. Its `caps` has `buffer` (a buffer
   in memory), `fs` (files under the current directory) and `buffers`:

   ```sh
   printf '%s\n' '(trims "a  \nb")' '(trim)' | cargo run -q --example repl -- trim.ashl
   ```

4. Read the message, fix one thing, run again. An error has the name of
   the procedure that failed and what it got, but no line number: call the
   small functions one by one to find where. `(repr x)` shows any value.
5. Try what breaks things: an empty text, a last line with no line break,
   a character of several bytes, a buffer with nothing to change.

## A complete example

`trim.ashl`:

```scheme
;; Removes the spaces and tabs at the end of every line of the buffer.

(define (buf) (map-ref caps 'buffer))

(define (blank? byte) (or (= byte 32) (= byte 9)))

;; Where text[start, end) ends without its last blanks.
(define (text-end text start end)
  (cond ((= end start) start)
        ((blank? (string-ref text (- end 1))) (text-end text start (- end 1)))
        (else end)))

;; The changes that trim `text`, each (start end new-text).
(define (trims text)
  (let ((len (string-length text)))
    (let loop ((i 0) (start 0) (changes '()))
      (if (or (= i len) (= (string-ref text i) 10))    ; 10 is a newline
          (let* ((end (text-end text start i))
                 (changes (if (= end i) changes (cons (list end i "") changes))))
            (if (= i len) changes (loop (+ i 1) (+ i 1) changes)))
          (loop (+ i 1) start changes)))))

;; Trims the buffer, in one edit. Returns how many lines changed.
(define (trim)
  (let* ((read (buffer-read (buf)))                    ; (version text)
         (changes (trims (car (cdr read)))))
    (unless (null? changes)
      (buffer-edit (buf) (car read) changes))
    (length changes)))
```

What to copy from it:

- The capability is looked up when it is needed, by a function.
- A loop is a named `let` whose call is in tail position: any length, no
  stack.
- `buffer-edit` gets the version that was read, and all the changes at
  once, as byte offsets into **that** version: no adjusting for the
  changes before.

## All there is

Special forms: `quote if define set! lambda let` (and named `let`) `let*
letrec begin cond and or when unless define-syntax` (with `syntax-rules`,
at the top level) `try`. Procedures:

| | |
|---|---|
| Numbers | `+ - * / quotient remainder modulo min max abs = < > <= >= number->string string->number number->decimal` |
| Integers only | `bit-and bit-or bit-xor shift-left shift-right` |
| Tests | `null? pair? list? symbol? string? vector? map? procedure? boolean? number? integer? capability? not eq? equal?` |
| Lists | `cons car cdr list length reverse append list-ref map for-each filter fold` |
| Vectors | `make-vector vector vector-ref vector-set! vector-length vector-fill! list->vector vector->list` |
| Strings | `string-length string-ref substring string-append string=? string<? symbol->string string->symbol codes->string repr` |
| Maps | `make-map map-ref map-set! map-delete! map-has? map-keys map-count` |
| Control | `apply error raise eval-in` |
| With a capability | `read-file narrow buffer-read buffer-edit buffer-selections buffer-line-count buffer-line-of buffer-line buffer-open` |

A host may add **constructors**, procedures that only write their call down:
the value can be passed around, and not opened. Its guide says which.

`(fold f start list)` calls `(f so-far item)`. `(map-ref m key default)`.
`(try expr (lambda (e) ...))`, where `e` is the message or the raised value.

## Habits from other Lisps that fail

- **Only `#f` is false.** `'()` and `0` are true; `nil` and `t` don't
  exist. Test a list's end with `null?`.
- **No `cadr`, `assoc`, `member`, `do`, `let-values`, `call/cc`,
  `display`.** `(car (cdr x))`, a map, a named `let`, `try`, and the
  returned value.
- **No quasiquote.** Build lists with `list` and `cons`.
- **`map` and `for-each` take one list.**
- **A global never changes at run time**: `set!` is for locals. What must
  last between calls goes in the map `state`:
  `(map-set! state 'count (+ 1 (map-ref state 'count 0)))`.
- **`eq?` on strings is false** even when they are equal. Use `equal?` or
  `string=?`.
- **`(string-ref s i)` is a byte**, an integer; there are no characters.
  A space is 32, not `#\space`.
- **Macros are `syntax-rules` only**, and run no code: no `defmacro`.

## Habits from Rust that fail

- **`map-ref` has no `Option`.** A missing key is an error, unless you
  give a default.
- **No floats: `0.53` is exact**, the rational 53/100, and prints as
  `53/100`; `(number->decimal x)` gives `"0.53"`, or `#f` if the decimal
  never ends. Write `0.5`, not `.5` or `5e-1`, which are names.
- **`(/ 7 2)` is `7/2`**, not 3. `quotient` drops the rest, and is what
  gives an index.
- **Vectors don't grow.** Collect in a list with `cons`, then `reverse`.
- **No `return`, `break` or `?`.** The last expression is the value, a
  loop ends by not calling itself, and an error goes up by itself to the
  nearest `try`.
- **`let` is parallel**: a binding can't see the one before it. `let*`
  can, as Rust's does.
- **Overflow is an error** in every build, never a wrap; for a rational,
  when its numerator or denominator, in lowest terms, passes 64 bits.
- **Walking a whole text is slow**, dozens of times slower than Rust. Read
  the lines you need with `buffer-line-of`, `buffer-line` and
  `(buffer-read cap start end)`.

## Common errors

Each message is one the right-hand code gives; the test `tests/docs.rs`
checks them.

| Message | From | Fix |
|---|---|---|
| `unbound variable: cadr` | `(cadr '(1 2))` | It doesn't exist, or a `let` needs to be `let*`. |
| `unbound variable: .5 (write 0.5)` | `(+ .5 1)` | A digit on each side of the point, and no exponent. |
| `expected an integer, got 3/2` | `(vector-ref (vector 1 2 3) (/ 3 2))` | `quotient` for an index. |
| `rational overflow` | `(* 1/9223372036854775807 1/2)` | Use denominators that share factors. |
| `number out of range` | `0.12345678901234567891` | Fewer digits. |
| `not a procedure: 1` | `((+ 0 1))` | One pair of parentheses too many. |
| `() is not an expression; write '()` | `(cons 1 ())` | Quote it. |
| `a module's globals are immutable once it is loaded` | `(define n 1) (set! n 2)` | Keep it in `state`. |
| `define-syntax is only allowed at a module's top level` | `(let () (define-syntax m (syntax-rules () ((_) 1))) (m))` | Move it out. |
| `car: expected a pair, got ()` | `(car '())` | Ask `null?` first. |
| `map-ref: no key fs` | `(map-ref (make-map) 'fs)` | Give a default. For `caps`: the package didn't declare that effect. |
| `string-append: expected a string, got 1` | `(string-append "n: " 1)` | `number->string`. |
| `substring: 0..1 cuts a character` | `(substring "é" 0 1)` | Offsets are bytes: cut only where a character starts. |
| `lambda: expected 0 argument(s), got 1` | `(try (car '()) (lambda () 0))` | A handler takes the error. |
| `stale edit: it read version 7` | `(buffer-edit (map-ref caps 'buffer) 7 '())` | The buffer changed. Read again, compute again, and retry a few times. |
| `overlaps another or is out of range` | `(buffer-edit (map-ref caps 'buffer) 0 '((0 999 "")))` | Offsets are into the version read, not into the edited text. |
| `this capability doesn't allow that` | `(buffer-read (map-ref caps 'fs))` | The wrong capability for that procedure. |
| `outside the capability's directory` | `(read-file (map-ref caps 'fs) "../x")` | Paths are relative to it, and never leave it. |
| `only proper lists cross` | `(cons 1 2)` | Return a list, `(list 1 2)`, to the host. |

`out of fuel`, `out of memory` and `interrupted by the host` end the call,
and `try` doesn't see them. Look for a loop that never ends, a list that
grows without end, or a whole buffer read where a few lines would do.

Never work around a refusal. A capability you don't have is a decision of
whoever runs the package: declare the effect and say why.

## Where to read more

| For | Read |
|---|---|
| What each form and procedure does | [docs/language.md](../../docs/language.md) |
| Capabilities, narrowing, `eval-in` | "Capabilities" there |
| Selections, lines, retrying an edit | "Edit transactions" there |
| Commands, `init.ashl`, packages and their `package.toml` in ae | [ae's docs/ashilla.md](https://github.com/alton-systems/ae/blob/main/docs/ashilla.md) |
| A real package | [ae's `lines`](https://github.com/alton-systems/ae/tree/main/crates/ae/packages/lines) |
| Many small programs and what they give | [tests/language.rs](../../tests/language.rs) |
| Embedding it in a Rust program | [README.md](../../README.md), [examples/repl.rs](../../examples/repl.rs) |
