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
