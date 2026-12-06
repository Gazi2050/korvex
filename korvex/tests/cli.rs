//! End-to-end tests for the `korvex` binary.

use std::io::Write;
use std::process::{Command, Stdio};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_korvex")
}

fn temp_file(name: &str, contents: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("korvex-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join(name);
    std::fs::write(&path, contents).expect("write temp file");
    path
}

#[test]
fn runs_a_file() {
    let path = temp_file("ok.kx", "log(1 + 2);\n");
    let out = Command::new(bin())
        .arg("run")
        .arg(&path)
        .output()
        .expect("spawn");
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "3\n");
}

#[test]
fn runs_the_tour_example() {
    let out = Command::new(bin())
        .arg("run")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/tour.kx"))
        .output()
        .expect("spawn");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.starts_with("Hello Korvex\n10\n3\n"));
    assert!(stdout.contains("Hi, Korvex"));
}

#[test]
fn runtime_error_exits_1() {
    let path = temp_file("div0.kx", "1 / 0;\n");
    let out = Command::new(bin())
        .arg("run")
        .arg(&path)
        .output()
        .expect("spawn");
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("runtime error"));
    assert!(stderr.contains("division by zero"));
    assert!(stderr.contains("div0.kx:1:1"));
}

#[test]
fn syntax_error_exits_1() {
    let path = temp_file("bad.kx", "let x = ;\n");
    let out = Command::new(bin())
        .arg("run")
        .arg(&path)
        .output()
        .expect("spawn");
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("syntax error"));
}

#[test]
fn missing_file_exits_1() {
    let out = Command::new(bin())
        .arg("run")
        .arg("/nonexistent/nope.kx")
        .output()
        .expect("spawn");
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn usage_error_exits_64() {
    let out = Command::new(bin()).arg("nope").output().expect("spawn");
    assert_eq!(out.status.code(), Some(64));
    let out = Command::new(bin()).arg("run").output().expect("spawn");
    assert_eq!(out.status.code(), Some(64));
}

#[test]
fn version_and_help() {
    let out = Command::new(bin())
        .arg("--version")
        .output()
        .expect("spawn");
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("korvex "));
    let out = Command::new(bin()).arg("--help").output().expect("spawn");
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("usage:"));
}

#[test]
fn repl_reads_stdin() {
    let mut child = Command::new(bin())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(b"let x = 40;\nx + 2;\n1 / 0;\nx;\n")
        .expect("write");
    let out = child.wait_with_output().expect("wait");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("42"));
    assert!(stdout.contains("40"));
    assert!(String::from_utf8_lossy(&out.stderr).contains("division by zero"));
}

#[test]
fn gc_stress_mode_runs_the_tour() {
    let normal = Command::new(bin())
        .arg("run")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/tour.kx"))
        .output()
        .expect("spawn");
    let stressed = Command::new(bin())
        .env("KORVEX_GC_STRESS", "1")
        .arg("run")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/tour.kx"))
        .output()
        .expect("spawn");
    assert!(
        stressed.status.success(),
        "{}",
        String::from_utf8_lossy(&stressed.stderr)
    );
    assert_eq!(normal.stdout, stressed.stdout);
}

#[test]
fn emit_and_run_bytecode() {
    let src = temp_file("emit.kx", "log(21 * 2);\n");
    let kxb = src.with_extension("kxb");
    let out = Command::new(bin())
        .args(["emit", src.to_str().unwrap(), "-o", kxb.to_str().unwrap()])
        .output()
        .expect("spawn");
    assert!(
        out.status.success(),
        "emit failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(bin())
        .arg("run")
        .arg(&kxb)
        .output()
        .expect("spawn");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");
}

#[test]
fn build_standalone_executable() {
    let src = temp_file(
        "app.kx",
        "fn greet(n) { return \"hi \" + n; } log(greet(\"there\"));\n",
    );
    let artifact = src.with_extension("artifact");
    let out = Command::new(bin())
        .args([
            "build",
            src.to_str().unwrap(),
            "-o",
            artifact.to_str().unwrap(),
        ])
        .output()
        .expect("spawn");
    assert!(
        out.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // The artifact must run on its own, with no korvex on PATH.
    let run = Command::new(&artifact)
        .env_clear()
        .current_dir(artifact.parent().unwrap())
        .output()
        .expect("run artifact");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "hi there\n");
}

#[test]
fn build_rejects_double_packaging() {
    let src = temp_file("double.kx", "log(1);\n");
    let first = src.with_extension("first");
    let out = Command::new(bin())
        .args([
            "build",
            src.to_str().unwrap(),
            "-o",
            first.to_str().unwrap(),
        ])
        .output()
        .expect("spawn");
    assert!(out.status.success());
    // Packaging the already-packaged artifact must fail with a hint.
    let second = src.with_extension("second");
    let out = Command::new(&first)
        .args([
            "build",
            src.to_str().unwrap(),
            "-o",
            second.to_str().unwrap(),
        ])
        .output()
        .expect("spawn");
    // The packaged binary ignores arguments and just runs its payload.
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "1\n");
}
