//! Errors with spans and optional runtime stack traces.

use crate::source::{Source, Span};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Lex,
    Parse,
    Compile,
    Runtime,
    Load,
}

impl ErrorKind {
    pub fn label(self) -> &'static str {
        match self {
            ErrorKind::Lex => "syntax error",
            ErrorKind::Parse => "syntax error",
            ErrorKind::Compile => "compile error",
            ErrorKind::Runtime => "runtime error",
            ErrorKind::Load => "bytecode error",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceFrame {
    pub function: String,
    pub span: Option<Span>,
}

#[derive(Debug, Clone)]
pub struct Error {
    pub kind: ErrorKind,
    pub message: String,
    pub span: Option<Span>,
    pub trace: Vec<TraceFrame>,
}

impl Error {
    pub fn new(kind: ErrorKind, message: impl Into<String>, span: Option<Span>) -> Self {
        Self {
            kind,
            message: message.into(),
            span,
            trace: Vec::new(),
        }
    }

    pub fn lex(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorKind::Lex, message, Some(span))
    }

    pub fn parse(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorKind::Parse, message, Some(span))
    }

    pub fn compile(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorKind::Compile, message, Some(span))
    }

    pub fn runtime(message: impl Into<String>, span: Option<Span>) -> Self {
        Self::new(ErrorKind::Runtime, message, span)
    }

    pub fn load(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Load, message, None)
    }

    pub fn with_trace(mut self, trace: Vec<TraceFrame>) -> Self {
        self.trace = trace;
        self
    }

    /// Render without source text (e.g. for bytecode-only runs).
    pub fn render_plain(&self) -> String {
        let mut out = format!("{}: {}", self.kind.label(), self.message);
        for frame in &self.trace {
            out.push_str(&format!("\n  at {}", frame.function));
        }
        out
    }

    /// Render the error for humans, including the source line if available.
    pub fn render(&self, source: &Source) -> String {
        let mut out = String::new();
        match self.span {
            Some(span) => {
                let (line, col) = source.line_col(span.start);
                out.push_str(&format!(
                    "{}:{}:{}: {}: {}",
                    source.name(),
                    line,
                    col,
                    self.kind.label(),
                    self.message
                ));
                if let Some(text) = source.text().lines().nth(line - 1) {
                    out.push('\n');
                    out.push_str(text);
                    out.push('\n');
                    let pad = " ".repeat(col.saturating_sub(1));
                    out.push_str(&pad);
                    out.push('^');
                }
            }
            None => {
                out.push_str(&format!("{}: {}", self.kind.label(), self.message));
            }
        }
        for frame in &self.trace {
            let location = frame
                .span
                .map(|s| {
                    let (line, col) = source.line_col(s.start);
                    format!("{}:{}:{}", source.name(), line, col)
                })
                .unwrap_or_else(|| source.name().to_string());
            out.push_str(&format!("\n  at {} ({})", frame.function, location));
        }
        out
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind.label(), self.message)
    }
}

impl std::error::Error for Error {}
