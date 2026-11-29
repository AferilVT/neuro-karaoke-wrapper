use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NkError {
    Http(u16),
    Network(String),
    Parse(String),
    Decode(String),
    Audio(String),
    /// Local file I/O (settings, caches).
    Io(String),
    /// A download that isn't the file the release lists; the message is shown as it is.
    Verify(String),
}

impl fmt::Display for NkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NkError::Http(code) => write!(f, "Server returned HTTP {code}"),
            NkError::Network(m) => write!(f, "Network error: {m}"),
            NkError::Parse(m) => write!(f, "Unexpected response: {m}"),
            NkError::Decode(m) => write!(f, "Could not decode: {m}"),
            NkError::Audio(m) => write!(f, "Audio error: {m}"),
            NkError::Io(m) => write!(f, "File error: {m}"),
            NkError::Verify(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for NkError {}
