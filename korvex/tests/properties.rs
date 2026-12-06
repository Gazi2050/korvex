//! Property-style tests: random inputs must never panic any stage.

use korvex::compiler::Compiler;
use korvex::lexer::Lexer;
use korvex::parser::Parser;
use korvex::serial;
use korvex::source::Source;

/// Deterministic xorshift PRNG (no external dependencies).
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

const TOKENS: &[&str] = &[
    "let", "const", "x", "y", "f", "=", "1", "2", "42", "0", "+", "-", "*", "/", "==", "!=",
    "<", ">", "<=", ">=", "(", ")", "{", "}", "[", "]", ",", ";", ":", ".", "if", "else",
    "for", "fn", "return", "true", "false", "null", "&&", "||", "!", "\"s\"", "break",
    "continue", "->", "int", "string", "bool", "any", "log", "len", "+=", "-=", "/*", "*/",
    "//",
];

fn random_program(rng: &mut Rng, max_tokens: usize) -> String {
    let count = rng.below(max_tokens) + 1;
    let mut out = String::new();
    for _ in 0..count {
        out.push_str(TOKENS[rng.below(TOKENS.len())]);
        out.push(' ');
    }
    out
}

#[test]
fn random_programs_never_panic() {
    let mut rng = Rng::new(0x5eed);
    for _ in 0..3000 {
        let text = random_program(&mut rng, 40);
        let source = Source::new("fuzz.kx", &text);
        let Ok(tokens) = Lexer::new(&source).tokenize() else {
            continue;
        };
        let Ok(program) = Parser::new(tokens).parse_program() else {
            continue;
        };
        let Ok(module) = Compiler::compile(&program, &source) else {
            continue;
        };
        let bytes = serial::serialize(&module);
        let decoded = serial::deserialize(&bytes).expect("round trip");
        assert_eq!(module.functions.len(), decoded.functions.len());
    }
}

#[test]
fn random_bytes_never_panic_the_deserializer() {
    let mut rng = Rng::new(0xdead_beef);
    for _ in 0..3000 {
        let len = rng.below(64);
        let bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        let _ = serial::deserialize(&bytes);
    }
    // Random bytes behind a valid magic must still not panic.
    for _ in 0..1000 {
        let len = rng.below(96);
        let mut bytes = b"KXB1\x01\x00".to_vec();
        bytes.extend((0..len).map(|_| rng.next() as u8));
        let _ = serial::deserialize(&bytes);
    }
}

#[test]
fn random_unicode_source_never_panics() {
    let mut rng = Rng::new(0x1234_5678);
    for _ in 0..2000 {
        let len = rng.below(48);
        let text: String = (0..len)
            .map(|_| {
                let pool = ['a', '1', '"', '\\', '\n', 'é', '中', '🦀', ' ', '/', '*'];
                pool[rng.below(pool.len())]
            })
            .collect();
        let source = Source::new("unicode.kx", &text);
        let _ = Lexer::new(&source).tokenize();
        for offset in 0..=text.len() {
            let _ = source.line_col(offset);
        }
    }
}
