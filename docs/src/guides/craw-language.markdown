# Craw language reference

Every example below was run against the current build through both `craw run`
(transpiler) and `craw repl` (interpreter); differences between the two are
called out inline where they exist. Anything not shown here — algebraic
effects, sum types, refinement/opaque types, row polymorphism, match types,
`given`/`using`, units of measure, uncertainty arithmetic, symbolic
differentiation, async/await, `comptime`, hygienic macros, and a handful of
syntax forms that parse but don't actually work — is aspirational and is not
documented here.

## 1. Basic types & literals

### Scalars

- `Int` (64-bit), `Float` (64-bit), `String` (UTF-8), `Bool` (`True`/`False`),
  `None`

```python
7 / 2          # 3.5   — `/` is always float division
7 // 2         # 3     — integer division (`÷` is the same thing)
-7 % 3         # -1    — remainder keeps the sign of the dividend, like Rust
2 ** 10        # 1024
str(5)         # "5"   — the only conversion builtin; there is no int()/float()
```

### Collections

- List: `[1, 2, 3]` (mutable)
- Tuple: `(1, 2, 3)` (immutable)
- Dict: `{"key": value}`
- Set: `{1, 2, 3}`, `s{1, 2, 3}` or `Set(1, 2, 3)` — Frozenset: `f{1, 2}` or
  `Frozenset(1, 2)` — Multiset: `m{1, 1, 2}` or `Multiset(1, 1, 2)`

Sets print in hash order (`s{3, 1, 2}`), and the order differs between the two
backends — don't rely on it.

### Arrays

- N-dimensional: `[1, 2; 3, 4]` — semicolons delimit rows, commas delimit
  columns. Index with `M[row, col]` (`M[1, 0]` → `3`); prints as `[1 2; 3 4]`.

### String literals

```python
f"result is {x * 2}"        # interpolation
f"hello {name}"

msg = """
hello
world
"""                          # triple-quoted — content is kept verbatim,
                              # including the leading/trailing newline; no
                              # automatic dedenting is applied

"a" + "b"                    # "ab"
"hi" * 2                     # "hihi"
```

> Format specs inside f-strings are not supported: `f"{x:.2f}"` prints the
> literal text `x:.2f`.
>
> `len()` on a string counts **bytes**, not characters (`len("héllo")` → `6`),
> while indexing and slicing (`s[1]` → `"é"`, `s[::-1]`) work per character.

### Numeric literals

```python
0xFF          # hex        -> 255
0o17          # octal      -> 15
0b1010        # binary     -> 10
1_000_000     # digit-group separators
1e9           # scientific notation -> 1000000000.0
1.5e-3        # -> 0.0015
```

---

## 2. Control flow

### Conditionals

```python
if cond:
    body
else:
    body
```

There is no `elif` (it parses as a call to an undefined macro and the
transpiler aborts) — nest an `if` inside the `else:` block instead. There is
also no `pass`: every block needs at least one real statement.

### Ternary

```python
y = if x > 0 then "pos" else "non-pos"
z = "yes" if x > 0 else "no"          # Python-style form works too
```

### Loops

```python
while cond:
    body

for item in collection:      # lists, tuples, strings (per character), dicts (keys)
    body

for i in 1..4:               # inclusive range literal: 1, 2, 3, 4
    body
for i in range(1, 5):        # exclusive upper bound: 1, 2, 3, 4
    body
range(0, 10, 3)              # [0, 3, 6, 9] — step; range literals have no step form
```

`break` and `continue` work. Augmented assignment (`x += 1`, `-=`, `*=`, and
`+=` on strings) works, and `;` separates statements on one line
(`a = 0; b = 1`). Iterating a dict yields its keys in unspecified order.

### Pattern matching

`match` is a statement, not an expression (`r = match x:` is a parse error),
and each `case` needs its own indented body on the following line(s) —
`case pattern: statement` all on one line is a parse error.

```python
match value:
    case Point(0, y):
        "on Y axis"           # data-class constructor pattern
    case (1, x, _):
        "tuple starts with 1"
    case [a, b]:
        "two-element list"
    case 0:
        "literal"             # ints, strings and None all match literally
    case None:
        "nothing"
    case n if n > 0:
        "positive number"     # guard clause
    case _:
        "default"
```

### View patterns

A view pattern runs a function on the matched value first, then matches the
*result* against a sub-pattern — the syntax is `(function) -> pattern`, not
`function(pattern)`:

```python
match n:
    case (abs) -> m if m < 1e-9:
        "near zero"
    case _:
        "not zero"
```

### String split patterns

A `"prefix" + name` pattern matches a string that starts with the prefix and
binds the rest:

```python
match s:
    case "id:" + rest:
        rest                  # "id:42" -> "42"
    case _:
        "none"
```

### Destructuring

Tuple and list destructuring work, in plain assignments, as `for` targets,
and in parameter lists:

```python
(a, b, c) = some_tuple
(a, b) = (b, a)                  # swap
[px, py] = [10.5, 20.5]
[head, *tail] = [1, 2, 3, 4, 5]  # head = 1, tail = [2, 3, 4, 5]

for (x, y) in points:
    plot(x, y)

def dist((x, y)) = sqrt(x * x + y * y)
```

`dict.items()` yields two-element *lists*, so destructure them with square
brackets: `for [k, v] in d.items():` works, `for (k, v) in d.items():` fails
with a match error.

> Struct/record-field destructuring (`{name, age} = person`, and
> `for {name, age} in records:`) is not implemented in either backend — it's
> a parse error.

### Comprehensions

```python
[n * n for n in range(5)]              # [0, 1, 4, 9, 16]
[n for n in range(10) if n % 2 == 0]   # [0, 2, 4, 6, 8]
[c for c in "xy"]                      # ["x", "y"]
```

Only **list** comprehensions exist. Dict and set comprehensions
(`{k: v for ...}`, `{x for ...}`) are parse errors. A parenthesised lazy
comprehension `(n * n for n in range(3))` works under `craw run` (drive it
with `next()`) but the interpreter rejects it.

---

## 3. Functions & closures

### Defining functions

The function keyword is `def`, **not** `fn` — `fn` is reserved for inline
Rust (see [Rust interop](#9-rust-interop)), and anything written after a bare
`fn` is spliced verbatim into the generated Rust source rather than parsed as
Craw. A `def` with a single-expression body uses `= expr`; a multi-line body
is an indented block and needs an explicit `return` (there's no implicit
last-expression return).

```python
def add(a, b) = a + b                # one-liner
def add(a, b) -> Int = a + b         # optional return-type annotation
def square(x: Int) -> Int = x * x    # optional parameter annotation

def greet(name):
    return "hello, " + name
```

Parameter and return annotations are optional. The compiler can infer and
specialize supported unannotated scalar functions for exact integer, float,
or boolean arguments. Calls outside a proven specialization use the dynamic
function. Recursion and nested `def`s work in both backends:

```python
def adder(n):
    return x => x + n
add5 = adder(5)
add5(1)                              # 6
```

### Lambdas

```python
add1 = x => x + 1        # canonical short form
mul = (a, b) => a * b    # multiple parameters
sq = lambda x: x * x     # single-expression only — no multi-line lambda body
```

### Implicit lambdas & partial application

```python
inc = (_ + 1)                 # implicit lambda — shorthand for x => x + 1
add_ten = add$(10)            # partial application: waits for the remaining args
partial_add = add$(_, 1)      # partial with a hole: x => add(x, 1)
```

> An implicit lambda only supports a single placeholder use. **Multiple
> `_`s in the same expression are not distinct positional holes** — every
> `_` is silently aliased to the same (first) argument, and any further
> arguments are discarded without an error. `(_ + _)` called with `(3, 4)`
> quietly returns `6` (`3 + 3`), not `7`. For a real two-argument function,
> use a named lambda instead: `(a, b) => a + b` or `lambda a, b: a + b`.
>
> **Always give an implicit lambda its own parentheses when it's an argument.**
> `xs |> filter((_ % 2 == 0))` works; `print(xs |> filter(_ % 2 == 0))` turns
> the *entire statement* into a lambda that is never called, so it prints
> nothing and reports no error.

### Piping

```python
data |> filter(over_18) |> map(get_name)
maybe |?> transform            # None-aware pipe: skips if LHS is None
[1, 2] |*> add                 # splat pipe: unpacks a *list* into the arguments
sq <| 4                        # backward pipe
1 |> add$(_, 10)               # pipe into a partial -> 11
```

`|*>` needs a list on the left; a tuple fails with `star pipe expects a list`.

Adjacent built-in `filter`, `map`, and `fmap` stages in an ordinary pipe
process each element through the chain and collect the results into a list.
Stage callbacks are resolved before traversal and invoked in element order.
Assign each stage to a separate variable when callbacks need to run one
complete stage at a time.

### Composition

```python
h = double ∘ inc               # h(x) == double(inc(x))
g = inc >> double              # forward: g(x) == double(inc(x))
k = double << inc              # backward: same as ∘
```

### Broadcasting

```python
[1, 2, 3] .+ [10, 20, 30]      # [11, 22, 33]
[1, 2, 3] .+ 10                # [11, 12, 13] — scalars broadcast
a .- b
a .* b
a ./ b
double.(nums)                  # broadcast call: apply a function element-wise
```

### Generators

```python
gen naturals():
    n = 0
    while True:
        yield n
        n = n + 1

g = naturals()
print([next(g) for _ in range(5)])   # [0, 1, 2, 3, 4]
```

Drive a generator with `next()`, or loop over a finite one with
`for x in gen():`. There's no "take"-style builtin: write a loop that calls
`next()` n times (see the generators lesson of the Craw tour, under Help > Language Tours).

Generator functions run on the caller's thread. They suspend at `yield`
and resume on the next request. A yielded mutable object retains its identity.
`safe_call(next, g)` returns `Err("StopIteration")` when `g` is exhausted.

Use `for ch in text.chars():` to traverse Unicode scalar values as one-character
strings. `text.bytes()` returns the UTF-8 bytes as integers. Both methods
return lists.

### Named & optional arguments, varargs

```python
def solve(a, b, tol=1e-9):
    return a + b + tol

solve(1.0, 2.0)                 # tol uses its default -> 3.000000001
solve(1.0, 2.0, 1e-6)           # positional override  -> 3.000001
```

```python
def sum3(*xs):
    return xs |> reduce((a, b) => a + b)

nums = [1, 2, 3]
sum3(*nums)                     # splat a collection into varargs -> 6
```

> Keyword arguments are **not matched by name**. `f(name=value)` at a call
> site parses, but the `name=` label is discarded and the value is bound
> positionally, in call order — `f(b=2, a=1)` binds `a=2, b=1` (first
> argument to first parameter, regardless of its label), not `a=1, b=2` as
> the label would suggest. Only rely on keyword syntax when arguments are
> already in declaration order.

### where clause

```python
def f(x, y) = x + y
result = f(a, b) where:
    a = 10                # may reference outer scope
    b = a * 2              # sequential evaluation: b may reference a
```

### Builtins and methods

Builtin functions that exist in both backends:

```python
print  len  str  sqrt  abs  sum  range  next  map  filter  reduce  enumerate
```

`reduce` takes either order: `reduce(f, xs)` or `xs |> reduce(f)`.
`enumerate(xs)` returns a list of `[index, item]` pairs.

**Not** builtins (they fail with an "undefined variable" / rustc error):
`int`, `float`, `sorted`, `max`, `min`, `zip`, `reversed`, `type`.

Methods (called with `.`; see [UFCS](#ufcs) for calling free functions this
way):

- Strings: `.upper()`, `.lower()`, `.strip()`, `.split(sep)`,
  `.replace(a, b)`, `.startswith(p)`, `.len()`; `", ".join(list)`
- Lists: `.append(x)`, `.pop()`, `.len()`; membership is `x in xs`. There is
  no `.sort()`, `.reverse()`, `.push()` or `.contains()`.
- Dicts: `.keys()`, `.values()`, `.items()`, `.get(k)`, `k in d`,
  `d[k] = v`, `len(d)`

---

## 4. Advanced indexing

```python
vals[1:3]                      # slice
vals[-1]                       # negative index
vals[::2]                      # step
vals[::-1]                     # reverse
vals[[True, False, True]]      # boolean mask
vals[[0, 2, 4]]                 # gather — select elements at given indices
"hello"[1:3]                   # strings slice the same way -> "el"
players[.height > 180]         # field mask: records whose field passes the test
```

### Gathering a field across a collection of records

```python
data Reading(t, value)
readings = [Reading(1, 10.0), Reading(2, 20.0)]
readings..value                # [10.0, 20.0]
```

---

## 5. Optional values & error handling

```python
user?.address?.city ?? "unknown"     # optional chaining + None-coalescing
```

### Result, Ok/Err, and `?`

```python
def half(n):
    if n % 2 == 0:
        return Ok(n / 2)
    else:
        return Err("odd number")

def compute(n):
    v = half(n)?              # propagates Err(...) to the caller
    return Ok(v + 1)

match compute(10):
    case Ok(v):
        print("ok:", v)       # ok: 6.0
    case Err(e):
        print("err:", e)
```

`Ok(...)`/`Err(...)` construction and matching (`case Ok(v):` / `case Err(e):`)
work correctly in both backends. The `?` postfix operator, which propagates an
`Err` up to the caller as shown above, is fully working under `craw run`. In
the interpreter, `?` on an `Err(...)` value still aborts the whole program
with a runtime panic instead of gracefully returning that `Err` from the
enclosing function — so a program using `?` for control flow (not just
constructing/matching `Ok`/`Err` directly) should be run with `craw`, not
`craw repl`.

---

## 6. Object orientation & types

### Immutable records

```python
data Person(name, age)
p = Person("Amy", 30)
print(p.name, p.age)
p = Person(p.name, 31)
print(p)                       # Person(Amy, 31)

data User(name, id=0)          # field defaults
User("a").id                   # 0
```

Record fields are read-only in compiled and interpreted programs. Use a
`class` for fields you want to reassign. A mutable value stored inside a
record, such as a list, keeps its usual mutation behavior. Both backends
support field defaults.

### Optional numeric arrays

```python
values: Array<Float> = [1.0, 2.0, 3.0]
counts: Array<Int> = [1, 2, 3]
values[0] = 4.0
```

These annotations select fixed-length, one-dimensional numeric storage.
Elements must have the declared type. Regular list literals and `range()`
produce lists.

> `struct`, `trait` and `impl` are broken. `struct` instantiation fails to
> compile (it reuses the dynamic `data`-class calling convention, which doesn't
> correspond to real Rust struct syntax), and a body-less `trait` method
> signature confuses the lexer's raw-Rust-`fn` capture into swallowing the
> following `impl` block entirely. `extend` (extension methods on existing
> types) isn't implemented either — it parses as an unrecognized macro block.
> Use `data` or `class` instead.

### Classes, properties and events

`class` gives mutable objects with methods, inheritance, **properties** and
**events** (C#/Delphi style). It runs identically under `craw repl` and
`craw run`.

```python
component Control:
    name = ""                        # field with a default
    event Click(sender)              # multicast event
    published property caption = "" # auto property (hidden backing field)
    property area:                   # custom accessors; get-only = read-only
        get:
            return self.w * self.h
        set(v):
            self.w = v
    def init(self, name):            # constructor
        self.name = name
    def press(self):
        self.Click(self)             # raise the event

class Button extends Control:
    def press(self):
        super.press()                # base-class method

b = Button("ok")
b.caption = "OK"                     # runs the setter / writes the backing field
b.Click += (s) => print("clicked", s.caption)   # subscribe; -= unsubscribes
b.press()
b.Click = handler                    # assignment replaces all handlers (None clears)
```

Every field must be declared in the class (there are no ad-hoc attributes).
`class Name(a, b)` declares fields `a`, `b` set from the constructor arguments
when there is no `init`. `component` marks a class for the IDE designer and
`published` marks a property for the object inspector. Reflection builtins:
`class_of`, `is_a`, `properties`, `events`, `get_property`, `set_property`,
`class_info`, `classes`. The editor services built on this (metadata, `.crawform` designer files,
debugger, refactoring) are described in [Craw in Final Forge](craw.markdown).

### UFCS

```python
def double(x) = x * 2
5.double()             # 10 — method lookup first, then free function
[1, 2].len()           # 2 — builtins work the same way
(a - b).abs()

data Box(fn)
b = Box(x => x + 1)
b.fn(10)                # 11 — a field that holds a callable is called directly
```

### Custom operators

Defining a `def` whose name is a backtick-quoted symbol makes that symbol
usable as an infix (two parameters) or prefix (one parameter) operator:

```python
def `⊕`(a, b) = a + b
def `√`(x) = sqrt(x)
1 ⊕ 2                    # 3
√64                      # 8.0
```

> **Both backends** run them (`craw repl` and `craw run`). The
> `operator ⊕(a, b) = ...` statement form is broken in both backends — use the
> backtick `def`.

Some Unicode operators are built in and work in both backends: `÷` (integer
division), `∑ [1, 2, 3]` (sum), `⊆` (subset), `∘` (composition).

---

## 7. Scoping & variables

```python
counter = 0
def incr():
    global counter
    counter = counter + 1
incr()
incr()
print(counter)          # 2
```

`global` works correctly in both backends. So does `nonlocal` (binding to an
*enclosing function's* scope, as opposed to module scope):

```python
def make_counter():
    n = 0
    def bump():
        nonlocal n
        n = n + 1
        return n
    return bump

c = make_counter()
print(c())               # 1
print(c())               # 2
```

### Operators

```python
val ?? default          # None-coalescing
a is b                   # reference/pointer equality; `x is None` works
user?.field               # optional chaining
a ≈ b                     # approximate equality — relative tolerance 1e-9
a and b                  # short-circuit logical and
a or b                   # short-circuit logical or
not a
a in xs                  # membership
a notin xs               # one word — `a not in xs` is a parse error
```

> The custom-tolerance form shown in some older notes, `a ≈[1e-6] b`, is not
> real syntax — it's a parse error.

---

## 8. Modules

Imports work like Python's. A file is a module, a directory is a package
(its own code, if any, lives in `__init__.craw`):

```text
project/
├── main.craw
├── geometry.craw
└── shapes/
    ├── __init__.craw
    └── circle.craw
```

```python
# geometry.craw
# Shapes and measurements.
data Point(x, y)

def area(w, h):
    return w * h

def _helper():             # a leading underscore: left out of `import *`
    return 42
```

```python
# shapes/circle.craw
from ..geometry import Point           # relative: from the package's parent

def origin():
    return Point(0, 0)
```

```python
# main.craw
import geometry                        # geometry.area(...)
import shapes.circle                   # binds `shapes`: shapes.circle.origin()
import shapes.circle as circle         # or bind the module itself
from geometry import area, Point as P  # bind names directly
from geometry import (                 # parenthesized lists may span lines
    area as rect_area,
)

print(geometry.area(3, 4))             # 12
print(area(1, 2), P(0, 0))
match circle.origin():
    case geometry.Point(x, y):         # a qualified pattern, as in Python
        print(x, y)
```

- `import a, b`, `import a.b as m`, `from m import x as y`,
  `from m import *` (the names in `__all__` if the module defines it,
  otherwise every name not starting with `_`), `from pkg import submodule`,
  and relative imports `from . import x` / `from ..pkg import y` all mean
  what they mean in Python.
- **Resolution.** Absolute imports search the program's root (the entry
  file's directory), then each directory in `CRAWPATH`. A module inside a
  package imports its siblings relatively (`from . import sibling`).
- **Each module runs once**, before the first file that imports it, in
  dependency order. Circular imports are an error (Python allows them;
  Craw doesn't).
- **Each module has its own namespace, types included**: two modules can
  both define `helper` or `Point`, and `case geometry.Point(...)` only
  matches geometry's. A type still prints as its plain name (`Point(0, 0)`).
  Templates and macros are expanded before the program runs, so they are
  shared by every module.
- **Rust items** are imported with Rust's own `use`
  (`use std::collections::HashMap`). The older `from std.collections import
  HashMap` still works for `std`, `core` and `alloc`, with an editor
  warning and a one-click fix to the `use` form.
- Unlike Python, a module isn't a value (`m = geometry` is an error), and
  imports must be at the top level of a file.

`craw run`, `craw build`, `craw transpile` and `craw repl` all link imports,
and `craw run` rebuilds when any imported module changes. Errors name the
file they come from:

```text
main.craw:3:22: error: module `geometry` has no top-level `volume`
main.craw:2:20: error: `shapes.square` is a module that isn't imported; add `import shapes.square`
b.craw:1:1: error: circular import: a.craw → b.craw → a.craw
```

In the editor, go to definition, hover, completion (`geometry.`,
`shapes.circle.`, `from geometry import `, `from ..`), signature help,
inlay hints, find references and rename all work across files, and broken
imports are flagged as you type.

---

## 9. Rust interop

`craw run` and `craw build` compile inline Rust and project Rust modules
into the generated program. `craw repl` and `craw dap` compile and cache a
native module when a program uses Rust interop. Craw statements continue
to run in the interpreter. Rust interop requires a Rust toolchain in either
mode.

### Inline Rust blocks

A `rust:` block used as an expression yields its final expression; a `rust:`
block used as a bare statement must consist of complete Rust statements
(every line `;`-terminated — a trailing bare expression is a rustc error).

```python
cores = rust:
    let t = std::thread::available_parallelism().unwrap().get();
    t as i64

rust:
    let greeting = "hi";
    println!("{greeting}");
```

The value a block or escape hands back must be a type the runtime can convert:
`i64`, `f64`, `bool`, `String`, `usize`, `Vec<_>` or `HashMap<String, _>`. An
untyped integer literal (`let t = 42;`) is inferred as `i32` and fails to
compile — write `let t: i64 = 42;` or `42i64`.

### Inline Rust expressions

```python
val = ®(40i64 + 2)          # 42
val = ⚙(2.5f64 * 2.0)       # 5.0
val = 🦀(String::from("hi"))
🦀 println!("from rust");   # line form: splices one Rust statement
```

### Top-level Rust items

Lines starting with `use`, `extern`, `let` or `fn` at column 0 are captured
verbatim as Rust. A top-level `let` is reachable from escapes:

```python
use std::collections::HashMap;
let LIMIT: i64 = 5;
print(®(LIMIT * 2))         # 10
```

A top-level `fn` is compiled and **can be called from Craw code** (`twice(21)`).
Its parameter and result types decide the conversion (see
[Rust files of the project](#rust-files-of-the-project) for the list). Inside inline
Rust of the same file the Rust function is reached as `__craw_rs_twice(...)`,
because the Craw name `twice` is the Craw-side binding.

### Rust files of the project

The `*.rs` files of a `rust/` folder (or `src/rust/`) next to the entry file, or next
to `craw.toml`, are **modules of the generated crate**: `craw build` declares each
`NAME.rs` as `#[path = "..."] pub mod NAME;` in the program it hands to `rustc`,
so `rustc` and rust-analyzer see one crate. Inline Rust names the items
(`®(helpers::checksum("hi") + 1)`), and the files may use the runtime
(`use crate::CrawValue;`). Craw code imports public functions and constants with
`from rust.NAME import a, b` (or `import *`):

```python
from rust.helpers import checksum, new_gauge, gauge_push, gauge_mean, word_counts, LIMIT

print(checksum("hello"))      # pub fn checksum(text: &str) -> i64
g = new_gauge()               # pub fn new_gauge() -> Gauge   (an opaque Rust value)
gauge_push(g, 2.0)            # pub fn gauge_push(g: &mut Gauge, v: f64)
print(gauge_mean(g))
print(word_counts("a b a")["a"])   # HashMap<String, i64> is a dict
```

Types: `i64` and the other integers, `f64`/`f32`, `bool`, `String` and `&str`,
`Vec<T>` and `&[T]`, `Option<T>` (`None`), `Result<T, E>` (an `Expected`),
`HashMap<String, V>`, tuples (results), `CrawValue`, and any other type is an
opaque handle that Craw passes from one Rust function to the next (`&T` and
`&mut T` borrow it). Generic, `async` and method items cannot be called and are
reported where they are imported. A matching `Array<Int>` or `Array<Float>`
can be borrowed as `&[i64]` or `&[f64]` for the duration of the call. Lists
are converted into owned Rust buffers for slice arguments.

The interpreter bridge preserves container aliases and synchronizes mutations
across calls. It sends changed graph nodes against an acknowledged snapshot.
For project dependencies and editor setup, see [Rust inside Craw](craw.markdown#rust-inside-craw).

`craw shadow main.craw [dir]` writes the crate that rust-analyzer reads
(`rust-project.json`, `rust-analyzer.toml`, `src/main.rs`; default
`.craw/shadow`). `craw lsp` keeps one up to date and proxies completion, hover,
signature help, definitions, references, rename, code actions, inlay hints,
semantic tokens and diagnostics for the text inside inline Rust to a
rust-analyzer running on it (settings `craw.rust.check`, `craw.rust.analyzerPath`,
`craw.rust.enable`); the `I0300` "not analyzed" note is gone. Errors that
`rustc` reports inside inline Rust are mapped to the Craw line and column by
`craw build`.

### Templates

`template` defines a compile-time, textual macro that a `name arg* : body`
invocation expands into inline before the rest of the program is compiled. It
exists so a Craw program can introduce its own block-style statements —
something like a `repeat N:` loop or an `unless` — without adding a new
keyword to the compiler.

```python
template repeat(count, body):
    i = 0
    while i < count:
        body
        i = i + 1

repeat 3:
    print("hello")               # prints "hello" three times
```

Each `body`/`else_body`-style parameter binds to the whole indented block passed
at the call site; referencing that parameter as a statement inline-expands the
block at that point in the template. A template can also be invoked with one or
more named branches, each contributing its own block:

```python
template when(cond, then_body, branch_kw, else_body):
    matched = cond
    if matched:
        then_body
    if not matched:
        else_body

when x > 0:
    print("positive")
otherwise:
    print("non-positive")
```

The branch keyword (`otherwise` above) is itself passed positionally to the
template — `when` declares a `branch_kw` parameter to receive it even though
this template doesn't use it — so a template's parameter list must account for
every argument, keyword, and body block a call site supplies, in order, or
transpilation fails with an arity-mismatch error naming the template.
Substitution is purely textual (parameters are not hygienic), so avoid template
parameter names that collide with names used at the call site.

### Macros

`macro` is the same textual expansion invoked with call syntax, `@name(args)`,
instead of a block header. It works in both backends:

```python
macro check(cond, msg):
    if not cond:
        print("FAIL:", msg)
    if cond:
        print("OK:", msg)

@check(1 < 2, "math")            # OK: math
```

`@name` on the line before a `def` is *not* a decorator — it's a call to a
macro named `name`, and fails if none is defined (so `@memo`, `@pure` etc. do
nothing useful).

---

## 10. Shell & scripting

```python
output = `echo hello`
```

Backtick expressions run a subprocess and return its stdout as a String.

> Transpiler only — the interpreter doesn't support shell/backtick
> expressions at all (`Interpreter does not yet support expression:
> Shell(...)`).

---

## 11. Operators reference

| Operator                    | Meaning                                    |
| ---------------------------- | ------------------------------------------- |
| `+` `-` `*` `/`              | Arithmetic (`/` is always float division)   |
| `//` `÷`                     | Integer division                            |
| `%`                          | Remainder (sign follows the dividend)       |
| `**`                         | Power (see precedence note below)           |
| `.+` `.-` `.*` `./`          | Element-wise (broadcasting)                 |
| `f.(xs)`                     | Broadcast call                              |
| `==` `!=` `<` `<=` `>` `>=`  | Comparison                                  |
| `≈`                          | Approximate equality (relative, 1e-9)       |
| `and` `or` `not`             | Logical (short-circuit)                     |
| `in` `notin`                 | Membership                                  |
| `??`                         | None-coalescing                             |
| `?.`                         | Optional chaining                           |
| `?` (postfix)                | `Err` propagation (transpiler only)         |
| `|>` `|?>` `|*>` `<|`        | Pipe / None-aware / splat / backward pipe   |
| `∘` `>>` `<<`                | Function composition                        |
| `f$(...)`                    | Partial application (`_` marks a hole)      |
| `a..b`                       | Inclusive range                             |
| `is`                         | Reference/pointer equality                  |
| `..field`                    | Gather a field across a collection          |
| `xs[.field > v]`             | Field mask                                  |
| `|` `&` `⊆`                  | Set union / intersection / subset           |
| `∑`                          | Sum (prefix)                                |

> **Precedence of `**`** differs from Python: it is left-associative and sits
> at the same level as `*`, so `2 ** 3 ** 2` is `64` (not `512`),
> `2 * 3 ** 2` is `36` (not `18`), and `-2 ** 2` is `4` (not `-4`).
> Parenthesise.


## See also

- [Command line](craw-cli.markdown): installing `craw`, running programs, runtime errors
- [Grammar](craw-grammar.markdown): the formal grammar
- [Diagnostic codes](craw-diagnostics.markdown): the codes the editor reports
- [The ui library](craw-ui-library.markdown): native windows and controls
