#[derive(Debug, PartialEq, Eq)]
pub enum DataError {
    TooLarge,
    BareNewline,
}

/// Decodes what follows `DATA`, up to its `<CRLF>.<CRLF>`. A line feed or
/// carriage return alone makes the message invalid: a server that took one for
/// a line end would let a sender smuggle a second message in the first.
pub struct DataDecoder {
    state: State,
    message: Vec<u8>,
    max_size: usize,
    error: Option<DataError>,
}

#[derive(Clone, Copy)]
enum State {
    LineStart,
    Line,
    CarriageReturn,
    Dot,
    DotCarriageReturn,
}

impl DataDecoder {
    pub fn new(max_size: usize) -> Self {
        Self {
            state: State::LineStart,
            message: Vec::new(),
            max_size,
            error: None,
        }
    }

    /// Returns how many bytes it took, and whether the message is over.
    pub fn feed(&mut self, bytes: &[u8]) -> (usize, bool) {
        for (index, &byte) in bytes.iter().enumerate() {
            self.state = match (self.state, byte) {
                (State::LineStart, b'.') => State::Dot,
                (State::Dot, b'\r') => State::DotCarriageReturn,
                (State::DotCarriageReturn, b'\n') => return (index + 1, true),
                (State::CarriageReturn, b'\n') => {
                    self.keep(b"\r\n");
                    State::LineStart
                }
                (State::CarriageReturn | State::DotCarriageReturn, _)
                | (State::LineStart | State::Line | State::Dot, b'\n') => {
                    self.error = Some(DataError::BareNewline);
                    State::Line
                }
                (_, b'\r') => State::CarriageReturn,
                _ => {
                    self.keep(&[byte]);
                    State::Line
                }
            };
        }
        (bytes.len(), false)
    }

    pub fn finish(self) -> Result<Vec<u8>, DataError> {
        match self.error {
            Some(error) => Err(error),
            None => Ok(self.message),
        }
    }

    fn keep(&mut self, bytes: &[u8]) {
        if self.error.is_some() {
            return;
        }
        if self.message.len() + bytes.len() > self.max_size {
            self.error = Some(DataError::TooLarge);
            self.message = Vec::new();
        } else {
            self.message.extend_from_slice(bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(chunks: &[&[u8]], max_size: usize) -> Result<Vec<u8>, DataError> {
        let mut decoder = DataDecoder::new(max_size);
        for (index, chunk) in chunks.iter().enumerate() {
            let (_, done) = decoder.feed(chunk);
            assert_eq!(done, index == chunks.len() - 1);
        }
        decoder.finish()
    }

    #[test]
    fn removes_the_dot_a_client_adds_to_a_line_that_starts_with_one() {
        let result = decode(&[b"a\r\n..b\r\n.c\r\n.\r\n"], 100);

        assert_eq!(result.unwrap(), b"a\r\n.b\r\nc\r\n");
    }

    #[test]
    fn finds_an_end_split_across_reads() {
        let result = decode(&[b"a\r", b"\n.", b"\r", b"\n"], 100);

        assert_eq!(result.unwrap(), b"a\r\n");
    }

    #[test]
    fn leaves_what_follows_the_end() {
        let mut decoder = DataDecoder::new(100);

        let result = decoder.feed(b"a\r\n.\r\nQUIT\r\n");

        assert_eq!(result, (6, true));
    }

    #[test]
    fn refuses_bare_newlines_without_taking_them_for_an_end() {
        for data in [
            &b"a\n.\n b\r\n.\r\n"[..],
            b"a\r\n.\n b\r\n.\r\n",
            b"a\n.\r\n b\r\n.\r\n",
            b"a\r.\r b\r\n.\r\n",
            b"a\r\n.\r b\r\n.\r\n",
        ] {
            let result = decode(&[data], 100);

            assert_eq!(result, Err(DataError::BareNewline), "{data:?}");
        }
    }

    #[test]
    fn refuses_a_message_over_the_limit() {
        let result = decode(&[b"abcd\r\n.\r\n"], 5);

        assert_eq!(result, Err(DataError::TooLarge));
    }
}
