//! Adversarial integration tests.
//!
//! Safety goal: no panics, no leaks, no unsafety on any input. Everything here
//! goes through the public API only: `run_source_with_output`, `serial`,
//! `package`, and the `korvex` binary itself.
//!
//! No new dependencies: randomness comes from a small deterministic xorshift.

use std::cell::RefCell;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;

use korvex::bytecode::{FunctionProto, Instr, Module, Op};
use korvex::source::{Source, Span};
use korvex::vm::Vm;
use korvex::{package, serial};

// ----------------------------------------------------------------------
// Helpers
// ----------------------------------------------------------------------

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_korvex")
}

/// Deterministic xorshift PRNG (no external crates).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[derive(Clone, Default)]
struct Captured(Rc<RefCell<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Captured {
    fn text(&self) -> String {
        String::from_utf8(self.0.borrow().clone()).expect("VM output is UTF-8")
    }
}

/// Run a program through the public API, returning (ok, error message, output).
fn run_captured(src: &str) -> (bool, String, String) {
    let out = Captured::default();
    let result = korvex::run_source_with_output("<security>", src, Box::new(out.clone()));
    match result {
        Ok(_) => (true, String::new(), out.text()),
        Err(error) => (false, error.message, out.text()),
    }
}

/// A unique temp directory per test (tests run in parallel in one process).
fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("korvex-security-{}-{label}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write_file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("write temp file");
    path
}

fn assert_no_panic(out: &std::process::Output) {
    for (stream, bytes) in [("stdout", &out.stdout), ("stderr", &out.stderr)] {
        let text = String::from_utf8_lossy(bytes);
        assert!(
            !text.contains("panicked at"),
            "Rust panic leaked to {stream}: {text}"
        );
    }
}

fn korvex(args: &[&str]) -> std::process::Output {
    Command::new(bin())
        .args(args)
        .output()
        .expect("spawn korvex")
}

// A valid `.kxb` header: magic plus version 1.
const HEADER: &[u8] = b"KXB1\x01\x00";

/// The smallest valid module: one function with no name, params, constants,
/// upvalues or code. Handwritten so the test does not depend on the compiler.
fn minimal_module() -> Vec<u8> {
    let mut bytes = HEADER.to_vec();
    bytes.extend_from_slice(&1u32.to_le_bytes()); // function count
    bytes.extend_from_slice(&0u32.to_le_bytes()); // name length
    bytes.push(0); // arity
    bytes.push(1); // max registers
    bytes.push(0); // return type: Any
    bytes.extend_from_slice(&0u32.to_le_bytes()); // param types
    bytes.extend_from_slice(&0u32.to_le_bytes()); // constants
    bytes.extend_from_slice(&0u32.to_le_bytes()); // upvalues
    bytes.extend_from_slice(&0u32.to_le_bytes()); // code
    bytes
}

// ----------------------------------------------------------------------
// 1. Malformed `.kxb`
// ----------------------------------------------------------------------

#[test]
fn malformed_bytecode_is_rejected() {
    // Sanity anchor: the handcrafted minimal module really is valid,
    // otherwise the truncation loop below would prove nothing.
    assert!(serial::deserialize(&minimal_module()).is_ok());

    // Empty input.
    assert!(serial::deserialize(b"").is_err());

    // Wrong magic.
    assert!(serial::deserialize(b"NOPE\x01\x00").is_err());
    assert!(serial::deserialize(b"KXB2\x01\x00").is_err());

    // Wrong version.
    let mut wrong_version = HEADER.to_vec();
    wrong_version[4] = 2;
    assert!(serial::deserialize(&wrong_version).is_err());

    // Truncated at every possible byte length.
    let module = minimal_module();
    for cut in 0..module.len() {
        assert!(
            serial::deserialize(&module[..cut]).is_err(),
            "truncation at {cut} byte(s) was accepted"
        );
    }

    // A valid header followed by huge declared counts must error out
    // (never allocate the declared amount).
    for extra in [0usize, 64] {
        for count in [u32::MAX, u32::MAX / 2, 1 << 30] {
            let mut bytes = HEADER.to_vec();
            bytes.extend_from_slice(&count.to_le_bytes());
            bytes.extend(std::iter::repeat_n(0u8, extra));
            assert!(
                serial::deserialize(&bytes).is_err(),
                "function count {count} with {extra} trailing byte(s) was accepted"
            );
        }
    }

    // Huge declared counts inside a function: string length, params,
    // constants, upvalues and code. All must be bounded by the input size.
    let huge_u32 = u32::MAX.to_le_bytes();
    let cases: Vec<Vec<u8>> = {
        let mut v = Vec::new();

        // Absurd function name length.
        let mut b = HEADER.to_vec();
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&huge_u32);
        v.push(b);

        // Absurd param count.
        let mut b = HEADER.to_vec();
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&[0, 1, 0]);
        b.extend_from_slice(&huge_u32);
        v.push(b);

        // Absurd constant count.
        let mut b = HEADER.to_vec();
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&[0, 1, 0]);
        b.extend_from_slice(&0u32.to_le_bytes()); // params
        b.extend_from_slice(&huge_u32);
        v.push(b);

        // Absurd upvalue count.
        let mut b = HEADER.to_vec();
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&[0, 1, 0]);
        b.extend_from_slice(&0u32.to_le_bytes()); // params
        b.extend_from_slice(&0u32.to_le_bytes()); // constants
        b.extend_from_slice(&huge_u32);
        v.push(b);

        // Absurd code count.
        let mut b = HEADER.to_vec();
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&[0, 1, 0]);
        b.extend_from_slice(&0u32.to_le_bytes()); // params
        b.extend_from_slice(&0u32.to_le_bytes()); // constants
        b.extend_from_slice(&0u32.to_le_bytes()); // upvalues
        b.extend_from_slice(&huge_u32);
        v.push(b);

        v
    };
    for (i, bytes) in cases.iter().enumerate() {
        assert!(
            serial::deserialize(bytes).is_err(),
            "huge-count case {i} was accepted"
        );
    }

    // Trailing garbage after an otherwise valid module is rejected too.
    let mut trailing = minimal_module();
    trailing.push(0);
    assert!(serial::deserialize(&trailing).is_err());
}

#[test]
fn random_bytes_behind_valid_magic_never_panic() {
    let mut rng = Rng::new(0x5ec0_7717);
    for _ in 0..2000 {
        let len = rng.below(128);
        let mut bytes = HEADER.to_vec();
        bytes.extend((0..len).map(|_| rng.next() as u8));
        // Must never panic. A random tail may theoretically decode to a
        // valid module, so only success's invariant is checked.
        if let Ok(module) = serial::deserialize(&bytes) {
            assert!(
                !module.functions.is_empty(),
                "decoded module has no functions"
            );
        }
    }
    // Completely random inputs, with no magic at all.
    for _ in 0..1000 {
        let len = rng.below(64);
        let bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        let _ = serial::deserialize(&bytes);
    }
}

/// Build a one-function module from raw ops, bypassing the compiler.
fn module_with(code: Vec<Op>, max_registers: u8) -> Module {
    let mut proto = FunctionProto::empty("main");
    proto.max_registers = max_registers;
    proto.code = code
        .into_iter()
        .map(|op| Instr {
            op,
            span: Span::new(0, 0),
        })
        .collect();
    Module {
        functions: vec![Rc::new(proto)],
    }
}

#[test]
fn extreme_register_operands_do_not_panic() {
    // `dst + 1 + i`, `dst + 1 + i * 2` and `first + i` overflow `u8` when the
    // base register is 255. Debug builds panic on that; the VM must instead
    // return a normal Result. This runs in the ordinary (debug) test profile.
    let cases = [
        vec![Op::NewArray(u8::MAX, 2), Op::Halt],
        vec![Op::Log(u8::MAX, 2), Op::Halt],
        vec![Op::NewObject(u8::MAX, 1), Op::Halt],
    ];
    let source = Source::new("<crafted>", "");
    for code in cases {
        let module = module_with(code, u8::MAX);
        let mut vm = Vm::with_output(Box::new(io::sink()));
        // Any Ok/Err is fine: returning at all is the assertion.
        let _ = vm.run_module(&module, &source);
    }
}

// ----------------------------------------------------------------------
// 2. Packaged-binary footer abuse
// ----------------------------------------------------------------------

fn footer(checksum: u32, payload_len: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&checksum.to_le_bytes());
    bytes.extend_from_slice(&payload_len.to_le_bytes());
    bytes.extend_from_slice(&package::VERSION.to_le_bytes());
    bytes.extend_from_slice(package::MAGIC);
    bytes
}

#[test]
fn packaged_footer_abuse_is_rejected() {
    let dir = temp_dir("package");
    let path = |name: &str, bytes: &[u8]| write_file(&dir, name, bytes);

    // Positive control: a well-formed package round-trips.
    let image = package::with_payload(b"VM IMAGE".to_vec(), b"payload bytes");
    let valid = path("valid.bin", &image);
    assert_eq!(
        package::read_payload(&valid),
        package::Payload::Valid(b"payload bytes".to_vec())
    );

    // Truncated footer: shorter than the footer itself (no magic present).
    let short = path("short.bin", b"KORVEX");
    assert_eq!(package::read_payload(&short), package::Payload::None);

    // Footer cut by one byte: the magic no longer sits at the end.
    let cut = path("cut.bin", &image[..image.len() - 1]);
    assert_eq!(package::read_payload(&cut), package::Payload::None);

    // Valid magic but an absurd declared payload length.
    let mut absurd = b"VM".to_vec();
    absurd.extend_from_slice(&footer(0, u64::MAX));
    let absurd = path("absurd.bin", &absurd);
    assert!(matches!(
        package::read_payload(&absurd),
        package::Payload::Invalid(_)
    ));

    // Payload length larger than the file.
    let mut too_long = b"VM".to_vec();
    too_long.extend_from_slice(&footer(0, 1000));
    let too_long = path("too-long.bin", &too_long);
    assert!(matches!(
        package::read_payload(&too_long),
        package::Payload::Invalid(_)
    ));

    // Bad checksum: correct structure, corrupted checksum byte.
    let mut bad_checksum = package::with_payload(b"VM".to_vec(), b"data");
    let footer_start = bad_checksum.len() - package::FOOTER_LEN as usize;
    bad_checksum[footer_start] ^= 0xFF;
    let bad_checksum = path("bad-checksum.bin", &bad_checksum);
    assert!(matches!(
        package::read_payload(&bad_checksum),
        package::Payload::Invalid(_)
    ));

    // Corrupted payload byte with an intact footer: checksum mismatch.
    let mut bad_payload = package::with_payload(b"VM".to_vec(), b"data");
    bad_payload[2] ^= 0xFF; // first payload byte
    let bad_payload = path("bad-payload.bin", &bad_payload);
    assert!(matches!(
        package::read_payload(&bad_payload),
        package::Payload::Invalid(_)
    ));

    // Valid magic but unsupported version.
    let mut bad_version = b"VM".to_vec();
    let mut f = footer(0, 0);
    f[12..14].copy_from_slice(&99u16.to_le_bytes());
    bad_version.extend_from_slice(&f);
    let bad_version = path("bad-version.bin", &bad_version);
    assert!(matches!(
        package::read_payload(&bad_version),
        package::Payload::Invalid(_)
    ));

    // A plain file that merely contains the magic somewhere is not a package.
    let plain = path("plain.bin", b"not a package KORVEXBC at all");
    assert_eq!(package::read_payload(&plain), package::Payload::None);

    let _ = std::fs::remove_dir_all(&dir);
}

// ----------------------------------------------------------------------
// 3. CLI hardening
// ----------------------------------------------------------------------

#[test]
fn cli_usage_errors_exit_64() {
    let dir = temp_dir("cli-usage");
    let src = write_file(&dir, "ok.kx", b"log(1);\n");
    let src = src.to_str().unwrap();

    let cases: &[&[&str]] = &[
        &["frobnicate"],             // unknown command
        &["run"],                    // run without a path
        &["emit"],                   // emit without a path
        &["build"],                  // build without a path
        &["emit", src, "--bogus"],   // emit with an unknown flag
        &["build", src, "--bogus"],  // build with an unknown flag
        &["emit", src, "-o"],        // flag without a value
        &["build", src, "--vm-bin"], // flag without a value
    ];
    for args in cases {
        let out = korvex(args);
        assert_eq!(
            out.status.code(),
            Some(64),
            "expected usage exit 64 for {args:?}, got {:?} (stderr: {})",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_no_panic(&out);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_file_errors_exit_1() {
    let dir = temp_dir("cli-files");

    // Missing file.
    let out = korvex(&["run", "/nonexistent/definitely-not-here.kx"]);
    assert_eq!(out.status.code(), Some(1));
    assert_no_panic(&out);

    // A directory is not a program.
    let out = korvex(&["run", dir.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert_no_panic(&out);

    // Non-UTF-8 file that is not bytecode.
    let binary = write_file(&dir, "junk.bin", &[0xFF, 0xFE, 0x00, 0x01]);
    let out = korvex(&["run", binary.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert_no_panic(&out);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_corrupt_bytecode_exits_1_with_bytecode_error() {
    let dir = temp_dir("cli-kxb");

    // Starts with the bytecode magic, then declares an absurd function count.
    let mut corrupt = HEADER.to_vec();
    corrupt.extend_from_slice(&u32::MAX.to_le_bytes());
    let corrupt = write_file(&dir, "corrupt.kxb", &corrupt);

    let out = korvex(&["run", corrupt.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("bytecode error"),
        "stderr should mention a bytecode error: {stderr}"
    );
    assert_no_panic(&out);

    // Truncated bytecode.
    let truncated = write_file(&dir, "truncated.kxb", &minimal_module()[..8]);
    let out = korvex(&["run", truncated.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("bytecode error"));
    assert_no_panic(&out);

    let _ = std::fs::remove_dir_all(&dir);
}

// ----------------------------------------------------------------------
// 4. Hostile language inputs
// ----------------------------------------------------------------------

#[test]
fn deep_expression_nesting_hits_parser_limit() {
    let depth = 1000;
    let src = format!("{}1{};", "(".repeat(depth), ")".repeat(depth));
    let (ok, error, _) = run_captured(&src);
    assert!(!ok, "deeply nested expression unexpectedly ran");
    assert!(
        error.contains("too deeply"),
        "expected the parser depth limit, got: {error}"
    );
}

#[test]
fn infinite_recursion_hits_call_depth_limit() {
    let (ok, error, _) = run_captured("fn f() { return f(); } f();");
    assert!(!ok, "infinite recursion unexpectedly succeeded");
    assert!(
        error.contains("stack overflow") || error.contains("too many nested calls"),
        "expected the call depth limit, got: {error}"
    );
}

#[test]
fn self_referential_values_format_and_compare_without_hanging() {
    // The closure captures `arr`, and `arr` holds the closure: a real heap
    // cycle. Formatting and equality must terminate on it.
    let src = "\
fn make() {
  let g = fn() { return arr; };
  let arr = [g];
  return [arr, g];
}
let pair = make();
log(pair == pair);
log(pair);
log([pair] == [pair]);
log({ k: pair } == { k: pair });
";
    let (ok, error, out) = run_captured(src);
    assert!(ok, "self-referential program failed: {error}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 4, "unexpected output: {out}");
    assert_eq!(lines[0], "true");
    assert_eq!(lines[2], "true");
    assert_eq!(lines[3], "true");
}

#[test]
fn deeply_nested_values_format_and_compare() {
    // Just under the parser's own depth limit, so the value formatter and
    // structural equality recurse deeply without any cycle to shortcut them.
    let depth = 100;
    let nested = format!("{}1{}", "[".repeat(depth), "]".repeat(depth));
    let src =
        format!("let a = {nested};\nlet b = {nested};\nlog(a == b);\nlog([a] == [b]);\nlog(a);\n");
    let (ok, error, out) = run_captured(&src);
    assert!(ok, "deeply nested values failed: {error}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "true");
    assert_eq!(lines[1], "true");
    assert!(lines[2].starts_with('[') && lines[2].ends_with(']'));
}

#[test]
fn hundred_thousand_character_string_runs() {
    let src = format!("let s = \"{}\"; log(len(s));", "a".repeat(100_000));
    let (ok, error, out) = run_captured(&src);
    assert!(ok, "100k-character string failed: {error}");
    assert_eq!(out, "100000\n");
}

#[test]
fn five_hundred_sequential_statements_run() {
    let mut src = String::from("let x = 0;\n");
    for i in 0..500 {
        src.push_str(&format!("x += {i};\n"));
    }
    src.push_str("log(x);\n");
    let (ok, error, out) = run_captured(&src);
    assert!(ok, "500 sequential statements failed: {error}");
    let expected: i64 = (0..500).sum();
    assert_eq!(out, format!("{expected}\n"));
}

// ----------------------------------------------------------------------
// 5. REPL robustness
// ----------------------------------------------------------------------

fn run_repl(stdin: &[u8]) -> std::process::Output {
    let mut child = Command::new(bin())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn repl");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin)
        .expect("write to repl");
    // Dropping the child's stdin closes it, so the REPL sees EOF.
    child.wait_with_output().expect("wait for repl")
}

fn assert_repl_clean_exit(out: &std::process::Output) {
    assert_eq!(out.status.code(), Some(0), "REPL must exit 0 on EOF");
    assert_no_panic(out);
}

#[test]
fn repl_survives_garbage_lines() {
    let garbage = b"\"unterminated\n{ { {\n}}}\n99999999999999999999999999999999999999\n))))\nfn f( {\n:not-a-command\n[1, 2,,]\n";
    assert_repl_clean_exit(&run_repl(garbage));
}

#[test]
fn repl_survives_invalid_utf8() {
    // Invalid UTF-8 on stdin must end the session cleanly, not panic.
    let garbage = b"let x = 1;\n\xFF\xFE\x00garbage\n";
    assert_repl_clean_exit(&run_repl(garbage));
}
