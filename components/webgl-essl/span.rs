#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        debug_assert!(end >= start);
        Self { start, end }
    }

    pub fn merge(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }

    pub fn slice<'a>(&self, src: &'a str) -> &'a str {
        &src[self.start..self.end]
    }
}

pub fn line_column(src: &str, offset: usize) -> (u32, u32) {
    let prefix = &src.as_bytes()[..offset.min(src.len())];
    let mut line = 1;
    let mut line_start = 0;
    let mut index = 0;
    while let Some(&byte) = prefix.get(index) {
        index += 1;
        if matches!(byte, b'\r' | b'\n') {
            if matches!(
                (byte, prefix.get(index)),
                (b'\r', Some(b'\n')) | (b'\n', Some(b'\r'))
            ) {
                index += 1;
            }
            line += 1;
            line_start = index;
        }
    }
    (line, (prefix.len() - line_start) as u32 + 1)
}
