/// The longest line accepted, newline excluded. Longer ones are refused, so a
/// client cannot make the receiver buffer without end.
pub const MAX_LINE: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    /// Without its newline. Never empty.
    Complete(Vec<u8>),
    /// A line went past [`MAX_LINE`]. The rest of it is dropped, up to its end.
    TooLong,
}

/// Cuts a byte stream into lines as it arrives in pieces.
#[derive(Debug, Default)]
pub struct Lines {
    buffer: Vec<u8>,
    /// In a line that was too long: skip to its newline.
    skipping: bool,
}

impl Lines {
    /// Takes the next bytes read and gives the lines they finish.
    pub fn push(&mut self, mut bytes: &[u8]) -> Vec<Line> {
        let mut lines = Vec::new();
        while !bytes.is_empty() {
            let end = bytes.iter().position(|&b| b == b'\n');
            let piece = &bytes[..end.unwrap_or(bytes.len())];
            bytes = &bytes[end.map_or(bytes.len(), |i| i + 1)..];

            if !self.skipping {
                if self.buffer.len() + piece.len() > MAX_LINE {
                    self.buffer = Vec::new();
                    self.skipping = true;
                    lines.push(Line::TooLong);
                } else {
                    self.buffer.extend_from_slice(piece);
                }
            }
            if end.is_some() {
                self.skipping = false;
                let line = std::mem::take(&mut self.buffer);
                if !line.is_empty() {
                    lines.push(Line::Complete(line));
                }
            }
        }
        lines
    }

    /// Bytes held back for a line not yet finished.
    #[doc(hidden)]
    pub fn buffer_len(&self) -> usize {
        self.buffer.len()
    }

    /// Part of a line has arrived but not its end: for timing out a client
    /// that stops halfway.
    pub fn is_partial(&self) -> bool {
        self.skipping || !self.buffer.is_empty()
    }
}
