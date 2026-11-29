//! The line reader: `\n`-ended lines of a byte stream, each at most a cap, shared by the
//! engine's stdin reader and the shell's reading of the engine's stdout and stderr.
//!
//! A line over the cap or not UTF-8 is reported and reading goes on with the next line. It
//! logs nothing: the engine logs with `tracing`, the shell with `log`, so each caller logs
//! [`Line::TooLong`] and [`Line::NotUtf8`] its own way.
//!
//! `tokio_util`'s `LinesCodec` is not used: after a decode error its `FramedRead` yields `None`
//! once (tokio-rs/tokio#3976), which a reader must tell apart from the end of the stream, and
//! a complete line already in its buffer waits for more input.

use std::io;

use tokio::io::{AsyncBufReadExt as _, AsyncRead, BufReader};

/// One line read, without its `\n` (and a `\r` before it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    /// A line of at most the cap's bytes, in UTF-8.
    Text(String),
    /// A line over the cap; its bytes were dropped as they came.
    TooLong,
    /// A line within the cap that is not UTF-8: its bytes, for a caller that keeps it lossily.
    NotUtf8(Vec<u8>),
}

/// Reads `\n`-ended lines, each at most `cap` bytes, until the stream ends.
#[derive(Debug)]
pub struct LineReader<R> {
    reader: BufReader<R>,
    cap: usize,
    line: Vec<u8>,
    overlong: bool,
}

impl<R: AsyncRead + Unpin> LineReader<R> {
    /// A reader of `reader`'s lines; a line over `cap` bytes is [`Line::TooLong`]. The cap
    /// counts a `\r` before the `\n`, so a `cap`-byte line ended by `\r\n` is too long.
    #[must_use]
    pub fn new(reader: R, cap: usize) -> Self {
        Self {
            reader: BufReader::new(reader),
            cap,
            line: Vec::new(),
            overlong: false,
        }
    }

    /// The next line, or `None` once the stream ended. A last line without its `\n` still
    /// counts.
    ///
    /// Cancel-safe: a partial line stays in the reader, so dropping the future loses nothing.
    ///
    /// # Errors
    /// A read error of the stream.
    pub async fn next(&mut self) -> io::Result<Option<Line>> {
        loop {
            let chunk = self.reader.fill_buf().await?;
            if chunk.is_empty() {
                return Ok(if self.overlong || !self.line.is_empty() {
                    Some(self.finish())
                } else {
                    None
                });
            }
            let newline = chunk.iter().position(|&byte| byte == b'\n');
            let part = &chunk[..newline.unwrap_or(chunk.len())];
            if !self.overlong {
                if self.line.len() + part.len() > self.cap {
                    self.overlong = true;
                    self.line = Vec::new();
                } else {
                    self.line.extend_from_slice(part);
                }
            }
            let used = newline.map_or(chunk.len(), |at| at + 1);
            self.reader.consume(used);
            if newline.is_some() {
                return Ok(Some(self.finish()));
            }
        }
    }

    /// The line read so far, and a fresh start for the next one.
    fn finish(&mut self) -> Line {
        if std::mem::take(&mut self.overlong) {
            return Line::TooLong;
        }
        let mut line = std::mem::take(&mut self.line);
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        String::from_utf8(line).map_or_else(|error| Line::NotUtf8(error.into_bytes()), Line::Text)
    }
}

#[cfg(test)]
mod tests {
    use super::{Line, LineReader};

    const CAP: usize = 16;

    async fn read_all(input: &[u8]) -> Vec<Line> {
        let mut reader = LineReader::new(input, CAP);
        let mut lines = Vec::new();
        while let Some(line) = reader.next().await.unwrap() {
            lines.push(line);
        }
        lines
    }

    fn text(line: &str) -> Line {
        Line::Text(line.to_owned())
    }

    #[tokio::test]
    async fn line_reader_skips_an_overlong_line_and_keeps_reading() {
        let mut input = b"ok\n".to_vec();
        input.extend(std::iter::repeat_n(b'x', CAP + 1));
        input.extend_from_slice(b"\nnext\n");
        assert_eq!(
            read_all(&input).await,
            [text("ok"), Line::TooLong, text("next")]
        );
    }

    #[tokio::test]
    async fn line_reader_reports_invalid_utf8_and_keeps_reading() {
        assert_eq!(
            read_all(b"caf\xe9 failed\r\nnext\n").await,
            [Line::NotUtf8(b"caf\xe9 failed".to_vec()), text("next")]
        );
    }

    #[tokio::test]
    async fn a_line_of_exactly_the_cap_is_text() {
        let line = "x".repeat(CAP);
        assert_eq!(
            read_all(format!("{line}\n").as_bytes()).await,
            [text(&line)]
        );
    }

    #[tokio::test]
    async fn the_cap_counts_a_carriage_return() {
        let line = "x".repeat(CAP);
        assert_eq!(
            read_all(format!("{line}\r\n").as_bytes()).await,
            [Line::TooLong]
        );
    }

    #[tokio::test]
    async fn the_last_line_needs_no_newline_and_loses_its_carriage_return() {
        assert_eq!(read_all(b"one\r\ntwo").await, [text("one"), text("two")]);
    }

    #[tokio::test]
    async fn an_overlong_last_line_without_a_newline_is_too_long() {
        assert_eq!(read_all(&[b'x'; CAP + 1]).await, [Line::TooLong]);
    }

    #[tokio::test]
    async fn a_line_longer_than_one_read_is_joined_and_one_over_the_cap_is_too_long() {
        // The buffer reads 8 KiB at a time, so each line here spans several reads.
        let cap = 3 * 8192;
        let long = "y".repeat(cap);
        let input = format!("{long}\n{}\nnext\n", "z".repeat(cap + 1));
        let mut reader = LineReader::new(input.as_bytes(), cap);
        assert_eq!(reader.next().await.unwrap(), Some(text(&long)));
        assert_eq!(reader.next().await.unwrap(), Some(Line::TooLong));
        assert_eq!(reader.next().await.unwrap(), Some(text("next")));
        assert_eq!(reader.next().await.unwrap(), None);
    }

    #[tokio::test]
    async fn an_empty_line_is_empty_text() {
        assert_eq!(read_all(b"\n\n").await, [text(""), text("")]);
    }
}
