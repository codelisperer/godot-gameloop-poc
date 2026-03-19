//! Immutable key paths into the YottaDB global/local variable tree.
//!
//! A [`KeyPath`] is a variable name plus zero or more subscripts.
//! Key paths are **immutable values** — you extend them by producing new
//! key paths, never by mutating in place.  This makes them safe to share
//! across composed operations and transactions.

use std::fmt;

/// An immutable path to a node in the YottaDB variable tree.
///
/// # Construction
///
/// ```rust
/// use yottadb_rs::key;
///
/// // Via the convenience macro:
/// let k = key!("^inventory", "fruit", "apples");
///
/// // Programmatically:
/// let k = KeyPath::global("inventory")
///     .sub("fruit")
///     .sub("apples");
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyPath {
    /// The variable name, e.g. `"^inventory"` or `"localVar"`.
    pub(crate) varname: String,
    /// Zero or more subscripts, in order.
    pub(crate) subscripts: Vec<String>,
}

impl KeyPath {
    /// Create a key for a **global** variable (`^name`).
    pub fn global(name: &str) -> Self {
        let varname = if name.starts_with('^') {
            name.to_string()
        } else {
            format!("^{name}")
        };
        KeyPath {
            varname,
            subscripts: Vec::new(),
        }
    }

    /// Create a key for a **local** variable.
    pub fn local(name: &str) -> Self {
        KeyPath {
            varname: name.to_string(),
            subscripts: Vec::new(),
        }
    }

    /// Create a key for an **intrinsic special variable** (e.g. `$tlevel`).
    pub fn intrinsic(name: &str) -> Self {
        let varname = if name.starts_with('$') {
            name.to_string()
        } else {
            format!("${name}")
        };
        KeyPath {
            varname,
            subscripts: Vec::new(),
        }
    }

    /// Produce a **new** key path with an additional subscript appended.
    ///
    /// The original key path is unchanged — this is a purely functional
    /// operation.
    pub fn sub(&self, subscript: &str) -> Self {
        let mut subs = self.subscripts.clone();
        subs.push(subscript.to_string());
        KeyPath {
            varname: self.varname.clone(),
            subscripts: subs,
        }
    }

    /// Produce a new key path with multiple subscripts appended at once.
    pub fn subs(&self, subscripts: &[&str]) -> Self {
        let mut subs = self.subscripts.clone();
        subs.extend(subscripts.iter().map(|s| s.to_string()));
        KeyPath {
            varname: self.varname.clone(),
            subscripts: subs,
        }
    }

    /// The number of subscript levels.
    pub fn depth(&self) -> usize {
        self.subscripts.len()
    }

    /// The variable name portion of this key.
    pub fn varname(&self) -> &str {
        &self.varname
    }

    /// The subscripts of this key.
    pub fn subscripts(&self) -> &[String] {
        &self.subscripts
    }

    /// Return the parent key (one subscript level up), or `None` if at root.
    pub fn parent(&self) -> Option<Self> {
        if self.subscripts.is_empty() {
            None
        } else {
            let mut subs = self.subscripts.clone();
            subs.pop();
            Some(KeyPath {
                varname: self.varname.clone(),
                subscripts: subs,
            })
        }
    }
}

impl fmt::Display for KeyPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.varname)?;
        if !self.subscripts.is_empty() {
            write!(f, "(")?;
            for (i, s) in self.subscripts.iter().enumerate() {
                if i > 0 {
                    write!(f, ",")?;
                }
                write!(f, "\"{}\"", s)?;
            }
            write!(f, ")")?;
        }
        Ok(())
    }
}

/// Convenience macro for building key paths.
///
/// ```rust
/// use yottadb_rs::key;
/// let k = key!("^inventory", "fruit", "apples");
/// // equivalent to KeyPath::global("inventory").sub("fruit").sub("apples")
/// ```
#[macro_export]
macro_rules! key {
    ($var:expr) => {
        $crate::key::KeyPath::from_parts($var, &[])
    };
    ($var:expr, $($sub:expr),+ $(,)?) => {
        $crate::key::KeyPath::from_parts($var, &[$($sub),+])
    };
}

impl KeyPath {
    /// Used by the `key!` macro.  Infers global vs. local from the leading `^`.
    pub fn from_parts(varname: &str, subscripts: &[&str]) -> Self {
        KeyPath {
            varname: varname.to_string(),
            subscripts: subscripts.iter().map(|s| s.to_string()).collect(),
        }
    }
}
