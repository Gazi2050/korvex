# Korvex Language Specification

This document is the normative definition of Korvex. The implementation
must match it; where the implementation and this document disagree, that is
a bug in the implementation.

## 1. Lexical structure

- Source is UTF-8 text.
- Whitespace (space, tab, CR, LF) separates tokens and is otherwise ignored.
- Line comments start with `//` and run to end of line.
- Block comments are `/* ... */` and **nest**.
- Identifiers: `[A-Za-z_][A-Za-z0-9_]*`. Keywords cannot be identifiers.
- Keywords: `let const fn return if else for true false null break continue`.
- Integers are decimal sequences of digits, parsed as signed 64-bit
  (`i64`). A literal larger than `9223372036854775807` is a syntax error.
- Strings are double-quoted. Escapes: `\n \t \r \\ \" \0`. Any other escape
  or an unterminated string is a syntax error.

## 2. Grammar

```ebnf
program      = { statement } ;
statement    = letStmt | returnStmt | forStmt | breakStmt | continueStmt | exprStmt ;
letStmt      = ("let" | "const") IDENT [ ":" type ] "=" expression [ ";" ] ;
returnStmt   = "return" [ expression ] [ ";" ] ;
forStmt      = "for" "(" [ letStmt | expression [ ";" ] ] ";" [ expression ] ";" [ expression ] ")" block ;
breakStmt    = "break" [ ";" ] ;
continueStmt = "continue" [ ";" ] ;
exprStmt     = expression [ ";" ] ;
block        = "{" { statement } "}" ;

expression   = assignment ;
assignment   = logicOr [ ("=" | "+=" | "-=" | "*=" | "/=") assignment ] ;
logicOr      = logicAnd { "||" logicAnd } ;
logicAnd     = equality { "&&" equality } ;
equality     = comparison { ("==" | "!=") comparison } ;
comparison   = sum { ("<" | ">" | "<=" | ">=") sum } ;
sum          = product { ("+" | "-") product } ;
product      = unary { ("*" | "/") unary } ;
unary        = ("-" | "!") unary | postfix ;
postfix      = primary { "(" [ arguments ] ")" | "[" expression "]" | "." IDENT } ;
arguments    = expression { "," expression } [ "," ] ;
primary      = INT | STRING | "true" | "false" | "null" | IDENT
             | "(" expression ")"
             | "[" [ expression { "," expression } [ "," ] ] "]"
             | "{" [ pair { "," pair } [ "," ] ] "}"
             | "fn" "(" [ params ] ")" [ "->" type ] block
             | "if" "(" expression ")" block [ "else" ( ifExpr | block ) ] ;
pair         = (IDENT | STRING) ":" expression ;
params       = param { "," param } [ "," ] ;
param        = IDENT [ ":" type ] ;
type         = "any" | "int" | "string" | "bool" | "array" | "object" | "fn" | "null" ;
ifExpr       = "if" "(" expression ")" block [ "else" ( ifExpr | block ) ] ;
```

`fn name(params) { ... }` at statement level is sugar for
`let name = fn(params) { ... };`.

## 3. Values

Seven types: `null`, `bool`, `int` (i64), `string` (UTF-8), `array`,
`object`, `fn`. `any` is only an annotation meaning "no check".

- Arrays are ordered and heterogeneous.
- Objects map string keys to values and preserve insertion order when
  printed.

## 4. Semantics

1. **Scoping.** Lexical. Every block (`if`/`else` branch, `for` body,
   function body) creates a scope; a `for` initializer lives in the loop's
   own scope. Closures capture the environment where they were defined.
   At the top level of a file, `fn name()` declarations are global bindings:
   every top-level function can see every top-level function, including ones
   declared later, so mutual recursion works. Other top-level `let`/`const`
   bindings are lexical: they are visible only to code (including functions)
   declared after them. In the REPL, all top-level bindings persist as
   globals for the session and are visible to later inputs.
2. **Declarations.** `let` creates a mutable binding, `const` an immutable
   one. Assigning to a constant is an error (compile-time when statically
   known, runtime otherwise). Assigning to an undeclared name is a runtime
   error. The right-hand side of an assignment is evaluated exactly once.
3. **Shadowing.** A declaration in an inner scope shadows outer bindings
   with the same name.
4. **Arithmetic.** `-`, `*`, `/` require two `int`s. `+` is `int + int` or
   `string + string`, nothing else. Integer overflow, division by zero and
   `i64::MIN / -1` are runtime errors. Division truncates toward zero.
5. **Unary.** `-` requires `int`; `!` requires `bool`.
6. **Comparison.** `< > <= >=` require two `int`s.
7. **Equality.** `==`/`!=`: primitives by value; arrays and objects
   structurally; functions by identity; different types are never equal.
   Never fails, even for cyclic values (comparison is depth-limited).
8. **Logic.** `&&` and `||` require `bool` operands, short-circuit, and
   return the deciding operand (always a `bool`).
9. **Conditions.** `if`/`for` conditions must be `bool`; anything else is a
   runtime error.
10. **The loop.** `for (init?; cond?; post?) { body }` is the only loop.
    `init` may be a declaration. An empty `cond` means `true`. `post` runs
    after every iteration, including after `continue`. `break` exits the
    loop; `continue` jumps to `post` (or the condition when there is no
    post). Both are compile errors outside a loop.
11. **Functions.** Calling a value that is not a function is a runtime
    error. Arity must match exactly. Parameters are new bindings. A
    function returns the value of an executed `return`, or the value of its
    last expression statement, or `null`. `return` outside a function is a
    compile error; `return` inside a loop returns from the function.
12. **Indexing.** `array[int]` returns the element, or `null` when the
    index is negative or out of bounds. Indexing a non-array is a runtime
    error; a non-int index is a runtime error.
13. **Members.** `object.key` returns the value, or `null` when missing.
    Accessing a member on a non-object (including `null`) is a runtime
    error. Member and index assignment (`o.x = 1`, `a[0] = 1`) are syntax
    errors in v1.
14. **Builtins.** `log(...)` prints its arguments space-separated followed
    by a newline; `len(x)` returns the number of characters of a string or
    elements of an array. Both are ordinary global bindings and may be
    shadowed. Wrong arity or wrong type is a runtime error.
15. **`if` as an expression** yields the last expression value of the
    taken branch, or `null`.
16. **Type annotations** are optional. `let x: int`, parameters
    `fn f(a: int)`, and return types `fn f() -> int` are checked at
    runtime on binding, on every assignment, on parameter binding and on
    return (including implicit returns). Annotations propagate into
    captured variables. Obviously wrong literal initializers and returns
    are compile errors. Unknown type names are syntax errors. `array` and
    `object` checks are shallow.
17. **Duplicate object keys** in one literal are syntax errors.
18. **Effects.** The only effect is `log` writing to standard output. The
    language has no file or network access.

## 5. Limits

Programs exceeding these get a clean error, never a crash:

| Limit | Value | Error |
|---|---|---|
| Expression nesting | 128 | syntax error |
| Statement / block nesting | 128 depth units | syntax error ("statements nested too deeply") |
| Call depth | 10,000 | runtime error (stack overflow) |
| Equality / formatting depth | 1,000 | truncated / unequal |

Statement nesting is counted in depth units: every statement (including one
inside a block) costs one unit, and an `if` costs a second unit because it is
parsed both as a statement and as an expression. So roughly 64 nested `if`
statements fit, while 128 nested `for` loops do; each `else if` link costs one
unit.

## 6. Errors

- **syntax error** — lexing or parsing failed.
- **compile error** — the AST is invalid (constants, break/continue/return
  placement, static type mismatch, register limits).
- **runtime error** — execution failed (types, undefined names,
  arithmetic, limits).
- **bytecode error** — a `.kxb` file is corrupt or unsupported.

Errors are reported as `file:line:column: <kind>: <message>` with the
offending line, a caret, and a call trace.
