//! Command-line interface.

use crate::package;
use crate::repl;
use crate::serial;
use crate::source::Source;
use crate::vm::Vm;
use std::io::Write;
use std::path::{Path, PathBuf};

const HELP: &str = "\
korvex - a fast, lightweight, safe interpreted language

usage:
  korvex                     start the interactive REPL
  korvex run <file>          run a .kx source file or .kxb bytecode file
  korvex emit <file.kx>      compile to bytecode (-o <out.kxb>)
  korvex build <file.kx>     package a standalone executable (-o <out>)
                             [--vm-bin <path-to-vm-binary>]
  korvex --version           print the version
  korvex --help              print this help
";

/// Exit codes: 0 success, 1 program error, 64 usage error.
pub fn main() -> i32 {
    // A packaged executable carries its program inside itself. A footer that
    // is present but invalid is an error, not a reason to fall back to the
    // REPL: a corrupted artifact must not silently run stdin instead.
    if let Ok(exe) = std::env::current_exe() {
        match package::read_payload(&exe) {
            package::Payload::Valid(payload) => return run_bytecode(&payload),
            package::Payload::Invalid(reason) => {
                eprintln!(
                    "error: the Korvex payload in this executable is corrupted ({reason}); refusing to start"
                );
                return 1;
            }
            package::Payload::None => {}
        }
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => repl::run(),
        Some("run") => match args.get(1) {
            Some(path) => run_path(path),
            None => usage("'run' needs a file path"),
        },
        Some("emit") => match args.get(1) {
            Some(path) => emit(path, &args[2..]),
            None => usage("'emit' needs a file path"),
        },
        Some("build") => match args.get(1) {
            Some(path) => build(path, &args[2..]),
            None => usage("'build' needs a file path"),
        },
        Some("--version" | "-V") => {
            println!("korvex {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("--help" | "-h") => {
            print!("{HELP}");
            0
        }
        Some(other) => usage(&format!("unknown command '{other}'")),
    }
}

fn usage(message: &str) -> i32 {
    eprintln!("error: {message}");
    eprintln!("{HELP}");
    64
}

fn run_bytecode(bytes: &[u8]) -> i32 {
    match serial::deserialize(bytes) {
        Ok(module) => {
            let source = Source::new("<bytecode>", "");
            match Vm::run(&module, &source) {
                Ok(_) => 0,
                Err(error) => {
                    eprintln!("{}", error.render_plain());
                    1
                }
            }
        }
        Err(error) => {
            eprintln!("{}", error.render_plain());
            1
        }
    }
}

fn run_path(path: &str) -> i32 {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!("error: cannot read '{path}': {err}");
            return 1;
        }
    };
    if bytes.starts_with(serial::MAGIC) {
        return run_bytecode(&bytes);
    }
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(_) => {
            eprintln!("error: '{path}' is neither Korvex source nor bytecode");
            return 1;
        }
    };
    let source = Source::new(path, &text);
    match crate::run_source(path, &text) {
        Ok(_) => 0,
        Err(error) => {
            let mut stderr = std::io::stderr();
            let _ = writeln!(stderr, "{}", error.render(&source));
            1
        }
    }
}

/// Parsed options shared by `emit` and `build`.
struct Options {
    out: Option<PathBuf>,
    vm_bin: Option<PathBuf>,
}

fn parse_options(args: &[String]) -> Result<Options, i32> {
    let mut options = Options {
        out: None,
        vm_bin: None,
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--out" => match args.get(i + 1) {
                Some(value) => {
                    options.out = Some(PathBuf::from(value));
                    i += 2;
                }
                None => return Err(usage("'-o' needs a value")),
            },
            "--vm-bin" => match args.get(i + 1) {
                Some(value) => {
                    options.vm_bin = Some(PathBuf::from(value));
                    i += 2;
                }
                None => return Err(usage("'--vm-bin' needs a value")),
            },
            other => return Err(usage(&format!("unknown option '{other}'"))),
        }
    }
    Ok(options)
}

fn default_output(input: &str, extension: &str) -> PathBuf {
    let path = Path::new(input);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("out");
    let mut out = PathBuf::from(stem);
    if !extension.is_empty() {
        out.set_extension(extension);
    }
    out
}

/// Refuse output paths that would clobber the input file or follow a symlink.
///
/// These checks happen before the write, so a concurrent rename in an
/// attacker-writable directory can still race us (TOCTOU). Closing that window
/// would need `O_NOFOLLOW`/`openat`; the residual race is accepted.
fn check_output(input: &str, output: &Path) -> Result<(), i32> {
    if same_file(Path::new(input), output) {
        eprintln!(
            "error: output path '{}' is the input file; pass -o <different path>",
            output.display()
        );
        return Err(1);
    }
    if std::fs::symlink_metadata(output).is_ok_and(|meta| meta.file_type().is_symlink()) {
        eprintln!(
            "error: refusing to write through symlink '{}'; pass a regular file path",
            output.display()
        );
        return Err(1);
    }
    // Canonical paths do not unify hardlinks, so compare inodes too. Only
    // Unix exposes them; elsewhere the path checks above are all we have.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(input_meta), Ok(output_meta)) =
            (std::fs::metadata(input), std::fs::metadata(output))
            && (input_meta.dev(), input_meta.ino()) == (output_meta.dev(), output_meta.ino())
        {
            eprintln!(
                "error: output path '{}' is the input file; pass -o <different path>",
                output.display()
            );
            return Err(1);
        }
    }
    Ok(())
}

/// Whether two paths resolve to the same file. The output may not exist yet,
/// in which case its parent directory is resolved instead.
fn same_file(a: &Path, b: &Path) -> bool {
    fn resolve(path: &Path) -> Option<PathBuf> {
        if path.exists() {
            return std::fs::canonicalize(path).ok();
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let name = path.file_name()?;
        std::fs::canonicalize(parent).ok().map(|dir| dir.join(name))
    }
    matches!((resolve(a), resolve(b)), (Some(a), Some(b)) if a == b)
}

fn compile_file(path: &str) -> Result<crate::bytecode::Module, i32> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("error: cannot read '{path}': {err}");
            return Err(1);
        }
    };
    let source = Source::new(path, &text);
    match crate::compile_source(path, &text) {
        Ok(module) => Ok(module),
        Err(error) => {
            eprintln!("{}", error.render(&source));
            Err(1)
        }
    }
}

fn emit(path: &str, args: &[String]) -> i32 {
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(code) => return code,
    };
    let module = match compile_file(path) {
        Ok(module) => module,
        Err(code) => return code,
    };
    let out = options.out.unwrap_or_else(|| default_output(path, "kxb"));
    if let Err(code) = check_output(path, &out) {
        return code;
    }
    let bytes = serial::serialize(&module);
    match std::fs::write(&out, bytes) {
        Ok(()) => {
            println!("wrote {}", out.display());
            0
        }
        Err(err) => {
            eprintln!("error: cannot write '{}': {err}", out.display());
            1
        }
    }
}

fn build(path: &str, args: &[String]) -> i32 {
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(code) => return code,
    };
    let module = match compile_file(path) {
        Ok(module) => module,
        Err(code) => return code,
    };
    let bytecode = serial::serialize(&module);

    let explicit_vm_bin = options.vm_bin.is_some();
    let vm_path = match options.vm_bin {
        Some(path) => path,
        None => match std::env::current_exe() {
            Ok(path) => path,
            Err(err) => {
                eprintln!("error: cannot locate the running binary: {err}");
                return 1;
            }
        },
    };
    if !explicit_vm_bin && matches!(package::read_payload(&vm_path), package::Payload::Valid(_)) {
        eprintln!(
            "error: the running binary is already packaged; pass --vm-bin <clean korvex binary>"
        );
        return 1;
    }
    let vm_bytes = match std::fs::read(&vm_path) {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!(
                "error: cannot read VM binary '{}': {err}",
                vm_path.display()
            );
            return 1;
        }
    };
    let image = package::with_payload(vm_bytes, &bytecode);
    let out = options.out.unwrap_or_else(|| default_output(path, ""));
    if let Err(code) = check_output(path, &out) {
        return code;
    }
    if let Err(err) = std::fs::write(&out, image) {
        eprintln!("error: cannot write '{}': {err}", out.display());
        return 1;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(err) = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755)) {
            eprintln!("error: cannot make '{}' executable: {err}", out.display());
            return 1;
        }
    }
    println!("built {}", out.display());
    0
}
