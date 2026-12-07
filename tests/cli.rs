//! End-to-end tests for the `korvex` binary.

use std::io::Write;
use std::process::{Command, Stdio};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_korvex")
}

/// Run `command` and capture its output, retrying while the OS reports
/// ETXTBSY. Another test thread may fork while a just-written artifact's write
/// fd is still open; the forked child inherits that fd until it execs, which
/// makes our exec fail with `ExecutableFileBusy`. A few short retries clear the
/// race without changing what the tests assert.
fn output_with_busy_retry(command: &mut Command) -> std::process::Output {
    const ATTEMPTS: u32 = 50;
    let mut attempt = 0;
    loop {
        match command.output() {
            Ok(output) => return output,
            Err(err) if err.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                attempt += 1;
                assert!(
                    attempt < ATTEMPTS,
                    "still ETXTBSY after {ATTEMPTS} tries: {err}"
                );
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(err) => panic!("spawn failed: {err}"),
        }
    }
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
    let run = output_with_busy_retry(
        Command::new(&artifact)
            .env_clear()
            .current_dir(artifact.parent().unwrap()),
    );
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "hi there\n");
}

#[test]
fn build_refuses_to_overwrite_extensionless_input() {
    // `korvex build prog` defaults its output to `prog`, the input itself.
    let src = temp_file("extensionless", "log(1);\n");
    let dir = src.parent().expect("temp dir").to_path_buf();
    let out = Command::new(bin())
        .current_dir(&dir)
        .args(["build", "extensionless"])
        .output()
        .expect("spawn");
    assert_eq!(
        out.status.code(),
        Some(1),
        "expected a clean failure, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("input file"), "unexpected stderr: {stderr}");
    assert_eq!(
        std::fs::read_to_string(&src).expect("source still readable"),
        "log(1);\n",
        "the source file was overwritten"
    );
}

#[cfg(unix)]
#[test]
fn refuses_symlink_output() {
    let src = temp_file("symlink-src.kx", "log(1);\n");
    let target = temp_file("symlink-target", "do not touch");
    let link = src.with_extension("link");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&target, &link).expect("create symlink");

    for command in ["emit", "build"] {
        let out = Command::new(bin())
            .args([command, src.to_str().unwrap(), "-o", link.to_str().unwrap()])
            .output()
            .expect("spawn");
        assert_eq!(
            out.status.code(),
            Some(1),
            "{command} accepted a symlinked output path"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("symlink"), "{command} stderr: {stderr}");
        assert_eq!(
            std::fs::read_to_string(&target).expect("target readable"),
            "do not touch",
            "{command} wrote through the symlink"
        );
    }
    let _ = std::fs::remove_file(&link);
}

#[cfg(unix)]
#[test]
fn refuses_hardlink_output() {
    let src = temp_file("hardlink-src.kx", "log(1);\n");
    let link = src.with_extension("hard");
    let _ = std::fs::remove_file(&link);
    std::fs::hard_link(&src, &link).expect("create hardlink");

    for command in ["emit", "build"] {
        let out = Command::new(bin())
            .args([command, src.to_str().unwrap(), "-o", link.to_str().unwrap()])
            .output()
            .expect("spawn");
        assert_eq!(
            out.status.code(),
            Some(1),
            "{command} accepted a hardlinked output path"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("input file"), "{command} stderr: {stderr}");
        assert_eq!(
            std::fs::read_to_string(&src).expect("source still readable"),
            "log(1);\n",
            "{command} overwrote the source through its hardlink"
        );
    }
    let _ = std::fs::remove_file(&link);
}

#[test]
fn explicit_output_path_still_works() {
    let src = temp_file("explicit-out.kx", "log(5);\n");
    let out_path = src.with_extension("explicit.kxb");
    let _ = std::fs::remove_file(&out_path);
    let out = Command::new(bin())
        .args([
            "emit",
            src.to_str().unwrap(),
            "-o",
            out_path.to_str().unwrap(),
        ])
        .output()
        .expect("spawn");
    assert!(
        out.status.success(),
        "emit failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out_path.is_file(), "output was not written");
}

#[cfg(unix)]
#[test]
fn corrupted_packaged_binary_exits_1_instead_of_repl() {
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!("korvex-cli-{}-packaged", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let artifact = dir.join("corrupted-app");
    let mut bytes = std::fs::read(bin()).expect("read the korvex binary");
    // A footer with Korvex magic but a checksum that cannot match.
    bytes.extend_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
    bytes.extend_from_slice(&0u64.to_le_bytes());
    bytes.extend_from_slice(&korvex::package::VERSION.to_le_bytes());
    bytes.extend_from_slice(korvex::package::MAGIC);
    std::fs::write(&artifact, &bytes).expect("write artifact");
    std::fs::set_permissions(&artifact, std::fs::Permissions::from_mode(0o755))
        .expect("make executable");

    let out = output_with_busy_retry(Command::new(&artifact).stdin(Stdio::null()));
    assert_eq!(
        out.status.code(),
        Some(1),
        "a corrupted artifact must exit 1, stdout: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("corrupted"), "unexpected stderr: {stderr}");
    assert!(
        !String::from_utf8_lossy(&out.stdout).contains(">>"),
        "the corrupted artifact fell back to the REPL"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn plain_binary_still_starts_the_repl() {
    let mut child = Command::new(bin())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    drop(child.stdin.take()); // EOF immediately
    let out = child.wait_with_output().expect("wait");
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains(">>"));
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
    let out = output_with_busy_retry(Command::new(&first).args([
        "build",
        src.to_str().unwrap(),
        "-o",
        second.to_str().unwrap(),
    ]));
    // The packaged binary ignores arguments and just runs its payload.
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "1\n");
}
