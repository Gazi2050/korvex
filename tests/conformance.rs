//! Conformance suite: one case per language rule in the spec.

use korvex::source::Source;
use std::cell::RefCell;
use std::io::{self, Write};
use std::rc::Rc;

#[derive(Clone, Default)]
struct SharedOutput(Rc<RefCell<Vec<u8>>>);

impl Write for SharedOutput {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

enum Expect {
    Out(&'static str),
    Err(&'static str),
}

fn out(text: &'static str) -> Expect {
    Expect::Out(text)
}

fn err(text: &'static str) -> Expect {
    Expect::Err(text)
}

struct Case {
    name: &'static str,
    src: &'static str,
    expect: Expect,
}

fn cases() -> Vec<Case> {
    let c = |name, src, expect| Case { name, src, expect };
    vec![
        // Arithmetic and precedence
        c("arith_precedence", "log(1 + 2 * 3);", out("7\n")),
        c("arith_parens", "log((10 + 2) * 3 / 2);", out("18\n")),
        c("arith_neg", "log(-5 + 2, -(-3));", out("-3 3\n")),
        c("string_concat", "log(\"a\" + \"b\" + \"c\");", out("abc\n")),
        // Comparisons
        c(
            "comparisons",
            "log(1 < 2, 2 <= 2, 3 > 4, 4 >= 5);",
            out("true true false false\n"),
        ),
        c(
            "equality",
            "log(1 == 1, 1 != 1, \"x\" == \"x\", 1 == \"1\");",
            out("true false true false\n"),
        ),
        c(
            "structural_equality",
            "log([1, 2] == [1, 2], [1] == [2], { a: 1 } == { a: 1 });",
            out("true false true\n"),
        ),
        c(
            "function_identity",
            "fn f() { } log(f == f);",
            out("true\n"),
        ),
        // Logic
        c("logical_not", "log(!true, !false);", out("false true\n")),
        c(
            "logical_operands",
            "log(true && true, true && false, false || true, false || false);",
            out("true false true false\n"),
        ),
        c(
            "logical_and_right_operand",
            "true && 5;",
            err("runtime error: operator '&&' or '||' expects bool, got int"),
        ),
        c(
            "logical_or_right_operand",
            "false || 5;",
            err("runtime error: operator '&&' or '||' expects bool, got int"),
        ),
        c(
            "logical_short_circuit_skips_check",
            "log(false && 5, true || 5);",
            out("false true\n"),
        ),
        c(
            "short_circuit",
            "let n = 0; fn side() { n += 1; return true; } log(false && side(), n); log(true || side(), n);",
            out("false 0\ntrue 0\n"),
        ),
        // Conditionals
        c(
            "else_if_chain",
            "let x = 5; if (x > 10) { log(\"big\"); } else if (x > 3) { log(\"mid\"); } else { log(\"small\"); }",
            out("mid\n"),
        ),
        c(
            "if_is_an_expression",
            "let y = if (true) { 1; } else { 2; }; log(y);",
            out("1\n"),
        ),
        // Loops
        c(
            "for_classic",
            "for (let i = 0; i < 3; i += 1) { log(i); }",
            out("0\n1\n2\n"),
        ),
        c(
            "for_while_idiom",
            "let i = 0; for (; i < 3; ) { log(i); i += 1; }",
            out("0\n1\n2\n"),
        ),
        c(
            "for_infinite_break",
            "let i = 0; for (;;) { i += 1; if (i == 3) { break; } } log(i);",
            out("3\n"),
        ),
        c(
            "for_do_while_idiom",
            "let i = 0; for (;;) { log(i); i += 1; if (i == 2) { break; } }",
            out("0\n1\n"),
        ),
        c(
            "continue_runs_post",
            "for (let i = 0; i < 5; i += 1) { if (i == 2) { continue; } log(i); }",
            out("0\n1\n3\n4\n"),
        ),
        c(
            "nested_break",
            "for (let i = 0; i < 2; i += 1) { for (let j = 0; j < 5; j += 1) { if (j == 1) { break; } log(i, j); } }",
            out("0 0\n1 0\n"),
        ),
        // Fused counting loops (`IncJumpIfLtK`)
        c(
            "fused_counting_loop",
            "for (let i = 0; i < 4; i += 1) { log(i); }",
            out("0\n1\n2\n3\n"),
        ),
        c(
            "fused_continue",
            "for (let i = 0; i < 5; i += 1) { if (i == 2) { continue; } log(i); }",
            out("0\n1\n3\n4\n"),
        ),
        c(
            "fused_break",
            "for (let i = 0; i < 100; i += 1) { if (i == 3) { break; } log(i); }",
            out("0\n1\n2\n"),
        ),
        c(
            "fused_nested",
            "for (let i = 0; i < 2; i += 1) { for (let j = 0; j < 2; j += 1) { log(i, j); } }",
            out("0 0\n0 1\n1 0\n1 1\n"),
        ),
        c(
            "non_fused_variable_bound",
            "let n = 3; for (let i = 0; i < n; i += 1) { log(i); }",
            out("0\n1\n2\n"),
        ),
        c(
            "fused_bound_at_u16_max",
            "for (let i = 65533; i < 65535; i += 1) { log(i); }",
            out("65533\n65534\n"),
        ),
        c(
            "fused_bound_above_u16",
            "for (let i = 65535; i < 65536; i += 1) { log(i); }",
            out("65535\n"),
        ),
        c(
            "fused_large_bound",
            "for (let i = 999998; i < 1000000; i += 1) { log(i); }",
            out("999998\n999999\n"),
        ),
        c(
            "fused_overflow",
            "for (let i = 0; i < 10; i += 1) { i = 9223372036854775807; }",
            err("runtime error: integer overflow"),
        ),
        c(
            "fused_non_int",
            "for (let i = 0; i < 10; i += 1) { i = \"x\"; }",
            err("runtime error: operator '+=' expects int, got string"),
        ),
        c(
            "for_init_is_scoped",
            "for (let i = 0; i < 1; i += 1) { } log(i);",
            err("runtime error: undefined variable 'i'"),
        ),
        // Functions
        c(
            "functions_and_return",
            "fn max(a, b) { if (a > b) { return a; } return b; } log(max(3, 7));",
            out("7\n"),
        ),
        c(
            "implicit_last_expression",
            "fn double(n) { n * 2; } log(double(4));",
            out("8\n"),
        ),
        c(
            "recursion",
            "fn fib(n) { if (n < 2) { return n; } return fib(n - 1) + fib(n - 2); } log(fib(10));",
            out("55\n"),
        ),
        c(
            "closures",
            "fn counter() { let n = 0; return fn() { n += 1; return n; }; } let c = counter(); log(c(), c(), c());",
            out("1 2 3\n"),
        ),
        c(
            "closures_per_iteration",
            "let f0 = null; let f1 = null; for (let i = 0; i < 2; i += 1) { let n = i; if (i == 0) { f0 = fn() { return n; }; } else { f1 = fn() { return n; }; } } log(f0(), f1());",
            out("0 1\n"),
        ),
        // Containers
        c(
            "objects",
            "let o = { a: 1, b: { c: 2 } }; log(o.a, o.b.c, o.missing);",
            out("1 2 null\n"),
        ),
        c(
            "arrays",
            "let a = [1, [2, 3]]; log(a[0], a[1][1], a[9]);",
            out("1 3 null\n"),
        ),
        c(
            "null_literal",
            "let n = null; log(n, n == null, n != null);",
            out("null true false\n"),
        ),
        // Strings
        c(
            "string_escapes",
            r##"log("a\nb", "tab\there", "q\"q", "back\\slash");"##,
            out("a\nb tab\there q\"q back\\slash\n"),
        ),
        c("unicode_len", "log(len(\"héllo\"));", out("5\n")),
        // Comments and trailing commas
        c(
            "comments_and_trailing_commas",
            "/* block /* nested */ */ let a = [1, 2,]; let o = { x: 1, }; log(a[1], o.x); // done",
            out("2 1\n"),
        ),
        // Builtins
        c(
            "builtins",
            "log(\"hi\", 1, [true, null]); log(len(\"abc\"), len([1, 2]));",
            out("hi 1 [true, null]\n3 2\n"),
        ),
        // Constants and annotations (happy path)
        c("const_ok", "const PI = 3; log(PI);", out("3\n")),
        c(
            "typed_function",
            "fn add(a: int, b: int) -> int { return a + b; } let x: int = add(1, 2); log(x);",
            out("3\n"),
        ),
        c(
            "typed_fn_value",
            "let f: fn = fn() { return 1; }; log(f());",
            out("1\n"),
        ),
        c(
            "typed_containers",
            "let s: string = \"x\"; let b: bool = true; let a: array = [1]; let o: object = { k: 1 }; log(s, b, len(a), o.k);",
            out("x true 1 1\n"),
        ),
        c(
            "typed_closure_upvalue",
            "fn make() -> fn { let n: int = 0; return fn() -> int { n += 1; return n; }; } let c = make(); log(c(), c());",
            out("1 2\n"),
        ),
        // Runtime errors
        c("div_zero", "1 / 0;", err("runtime error: division by zero")),
        c(
            "overflow",
            "9223372036854775807 + 1;",
            err("runtime error: integer overflow"),
        ),
        c(
            "mixed_add",
            "1 + \"a\";",
            err("runtime error: cannot add int and string"),
        ),
        c(
            "compare_types",
            "let x = [1]; x < x;",
            err("runtime error: cannot compare array and array"),
        ),
        c(
            "undefined_var",
            "missing;",
            err("runtime error: undefined variable 'missing'"),
        ),
        c(
            "assign_undeclared",
            "missing = 1;",
            err("runtime error: assignment to undeclared variable"),
        ),
        c(
            "typed_assign_runtime",
            "let x: int = 1; x = \"s\";",
            err("runtime error: type error: expected int, got string"),
        ),
        c(
            "typed_param_runtime",
            "fn f(a: int) { return a; } f(\"s\");",
            err("runtime error: argument 1 of"),
        ),
        c(
            "typed_return_runtime",
            "fn f() -> int { let s = \"x\"; return s; } f();",
            err("runtime error: return type mismatch"),
        ),
        c(
            "non_bool_condition",
            "if (1) { }",
            err("runtime error: condition must be bool"),
        ),
        c(
            "index_type",
            "[1][\"a\"];",
            err("runtime error: array index must be int"),
        ),
        c(
            "index_non_array",
            "1[0];",
            err("runtime error: cannot index int"),
        ),
        c(
            "member_on_null",
            "null.x;",
            err("runtime error: cannot access member 'x' on null"),
        ),
        c(
            "len_wrong_type",
            "len(1);",
            err("runtime error: len() expects a string or array"),
        ),
        c(
            "call_non_function",
            "1();",
            err("runtime error: cannot call int"),
        ),
        c(
            "arity_mismatch",
            "fn f(a) { } f();",
            err("expects 1 argument"),
        ),
        // Compile-time errors
        c(
            "const_assign",
            "const c = 1; c = 2;",
            err("compile error: cannot assign to constant"),
        ),
        c(
            "local_const_assign",
            "fn f() { const c = 1; c = 2; }",
            err("compile error: cannot assign to constant"),
        ),
        c(
            "for_post_local_const",
            "for (const i = 0; i < 3; i += 1) { log(i); }",
            err("compile error: cannot assign to constant"),
        ),
        c(
            "for_post_captured_const",
            "const c = 0; fn f() { for (let j = 0; j < 3; c += 1) { j += 1; } return c; } log(f());",
            err("compile error: cannot assign to constant"),
        ),
        c(
            "type_mismatch_static",
            "let x: int = \"s\";",
            err("compile error: type mismatch"),
        ),
        c(
            "return_type_static",
            "fn f() -> int { return \"s\"; }",
            err("compile error: return type mismatch"),
        ),
        c(
            "break_outside_loop",
            "break;",
            err("compile error: 'break' outside of a loop"),
        ),
        c(
            "continue_outside_loop",
            "continue;",
            err("compile error: 'continue' outside of a loop"),
        ),
        c(
            "return_outside_function",
            "return 1;",
            err("compile error: 'return' outside of a function"),
        ),
        // Syntax errors
        c(
            "duplicate_key",
            "let o = { a: 1, a: 2 };",
            err("syntax error: duplicate object key"),
        ),
        c(
            "invalid_assign_target",
            "let o = { }; o.x = 1;",
            err("syntax error: invalid assignment target"),
        ),
        c(
            "unknown_type",
            "let x: float = 1;",
            err("syntax error: unknown type"),
        ),
        c(
            "bad_character",
            "1 & 2;",
            err("syntax error: unexpected character"),
        ),
        c(
            "unterminated_string",
            "log(\"abc);",
            err("syntax error: unterminated string"),
        ),
    ]
}

#[test]
fn conformance() {
    let cases = cases();
    assert!(
        cases.len() >= 40,
        "expected at least 40 cases, got {}",
        cases.len()
    );
    let mut failures = Vec::new();
    for case in cases {
        let output = SharedOutput::default();
        let result = korvex::run_source_with_output(case.name, case.src, Box::new(output.clone()));
        let text = String::from_utf8(output.0.borrow().clone()).unwrap_or_default();
        match (&case.expect, &result) {
            (Expect::Out(expected), Ok(_)) => {
                if text != *expected {
                    failures.push(format!(
                        "{}: expected output {:?}, got {:?}",
                        case.name, expected, text
                    ));
                }
            }
            (Expect::Out(expected), Err(error)) => failures.push(format!(
                "{}: expected output {:?}, got error: {}",
                case.name, expected, error.message
            )),
            (Expect::Err(expected), Err(error)) => {
                let source = Source::new(case.name, case.src);
                let rendered = error.render(&source);
                if !rendered.contains(expected) {
                    failures.push(format!(
                        "{}: expected error containing {:?}, got {:?}",
                        case.name, expected, rendered
                    ));
                }
            }
            (Expect::Err(expected), Ok(_)) => failures.push(format!(
                "{}: expected error containing {:?}, but it succeeded with output {:?}",
                case.name, expected, text
            )),
        }
    }
    assert!(
        failures.is_empty(),
        "{} conformance failure(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}
