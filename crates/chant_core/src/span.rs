/// Compact 8-byte source span (1-based line, 1-based half-open columns `[col_start, col_end)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: u32,
    pub col_start: u16,
    pub col_end: u16,
}

const _: () = assert!(std::mem::size_of::<Span>() == 8);

impl Span {
    /// Creates a new [`Span`].
    #[inline]
    pub const fn new(line: u32, col_start: u16, col_end: u16) -> Self {
        Self {
            line,
            col_start,
            col_end,
        }
    }

    /// Merges two spans on the same or consecutive lines into a covering span.
    #[inline]
    pub const fn merge(self, other: Span) -> Span {
        if self.line == other.line {
            let start = if self.col_start < other.col_start {
                self.col_start
            } else {
                other.col_start
            };
            let end = if self.col_end > other.col_end {
                self.col_end
            } else {
                other.col_end
            };
            Span::new(self.line, start, end)
        } else if self.line < other.line {
            self
        } else {
            other
        }
    }
}
