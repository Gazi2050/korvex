//! Source text, spans and line/column mapping.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
}

#[derive(Debug)]
pub struct Source {
    name: String,
    text: String,
    line_starts: Vec<usize>,
}

impl Source {
    pub fn new(name: &str, text: &str) -> Self {
        let mut line_starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        Self {
            name: name.to_string(),
            text: text.to_string(),
            line_starts,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// 1-based line and column (in characters) for a byte offset.
    /// Offsets are clamped to the nearest character boundary, so this never panics.
    pub fn line_col(&self, offset: usize) -> (usize, usize) {
        let mut offset = offset.min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        let line = match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let line_start = self.line_starts[line];
        let col = self.text[line_start..offset].chars().count() + 1;
        (line + 1, col)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_col_boundaries() {
        let src = Source::new("t.kx", "ab\ncd\u{e9}f\n");
        assert_eq!(src.line_col(0), (1, 1));
        assert_eq!(src.line_col(1), (1, 2));
        assert_eq!(src.line_col(3), (2, 1));
        // é is two bytes; column counts characters.
        assert_eq!(src.line_col(7), (2, 4));
        // A mid-UTF-8 offset clamps to the previous boundary instead of panicking.
        assert_eq!(src.line_col(6), (2, 3));
        assert_eq!(src.line_col(usize::MAX), (3, 1));
    }

    #[test]
    fn empty_source() {
        let src = Source::new("e.kx", "");
        assert_eq!(src.line_col(0), (1, 1));
    }
}
