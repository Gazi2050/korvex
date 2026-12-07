#![forbid(unsafe_code)]

fn main() {
    let code = korvex::cli::main();
    std::process::exit(code);
}
