//! The [`Value`] type — a smart wrapper around byte buffers returned by
//! YottaDB, with ergonomic conversions.

use std::fmt;

/// A value retrieved from (or to be stored in) YottaDB.
///
/// YottaDB stores all data as byte strings.  `Value` provides zero-cost
/// access to the raw bytes plus convenience methods for common
/// interpretations (UTF-8 strings, integers, floats).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Value(Vec<u8>);

impl Value {
    /// Create from raw bytes.
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Value(bytes)
    }

    /// Create from a string slice.
    pub fn from_str(s: &str) -> Self {
        Value(s.as_bytes().to_vec())
    }

    /// The raw byte content.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Interpret as a UTF-8 string, returning `None` on invalid UTF-8.
    pub fn as_str(&self) -> Option<&str> {
        std::str::from_utf8(&self.0).ok()
    }

    /// Interpret as a UTF-8 string, lossily replacing invalid bytes.
    pub fn to_string_lossy(&self) -> String {
        String::from_utf8_lossy(&self.0).into_owned()
    }

    /// Try to parse as an `i64`.
    pub fn as_i64(&self) -> Option<i64> {
        self.as_str()?.parse().ok()
    }

    /// Try to parse as an `f64`.
    pub fn as_f64(&self) -> Option<f64> {
        self.as_str()?.parse().ok()
    }

    /// Returns `true` if the value is empty (zero bytes).
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Consume and return the inner byte vector.
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

// ---- Conversions ----

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::from_str(s)
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Value(s.into_bytes())
    }
}

impl From<Vec<u8>> for Value {
    fn from(v: Vec<u8>) -> Self {
        Value(v)
    }
}

impl From<i64> for Value {
    fn from(n: i64) -> Self {
        Value(n.to_string().into_bytes())
    }
}

impl From<f64> for Value {
    fn from(n: f64) -> Self {
        Value(n.to_string().into_bytes())
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.as_str() {
            Some(s) => write!(f, "{s}"),
            None => write!(f, "<binary {} bytes>", self.0.len()),
        }
    }
}
