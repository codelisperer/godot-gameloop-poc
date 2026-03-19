//! Error types for yottadb-rs.

/// Convenience alias used throughout the crate.
pub type Result<T> = std::result::Result<T, YdbError>;

/// Errors that can occur when interacting with YottaDB.
#[derive(Debug, thiserror::Error)]
pub enum YdbError {
    /// The requested node has no value (GVUNDEF / LVUNDEF).
    #[error("node undefined: {0}")]
    Undefined(String),

    /// A buffer supplied to YottaDB was too small.
    #[error("buffer too small: needed {needed} bytes, had {had}")]
    BufferTooSmall { needed: usize, had: usize },

    /// Lock acquisition timed out.
    #[error("lock timeout after {0} ns")]
    LockTimeout(u64),

    /// Transaction was deliberately rolled back.
    #[error("transaction rolled back")]
    Rollback,

    /// YottaDB signalled a restart inside a transaction.
    #[error("transaction restart requested")]
    Restart,

    /// End of iteration (subscript or node traversal).
    #[error("no more nodes")]
    NodeEnd,

    /// A raw status code we haven't mapped to a named variant.
    #[error("yottadb error {code}: {message}")]
    Raw { code: i32, message: String },

    /// The YottaDB environment is not initialised.
    #[error("yottadb not initialised — is $ydb_dist set?")]
    NotInitialised,
}

/// Well-known YottaDB status codes (from libyottadb.h).
pub mod status {
    pub const YDB_OK: i32 = 0;
    pub const YDB_TP_RESTART: i32 = 2_000_000; // placeholder — real value from header
    pub const YDB_TP_ROLLBACK: i32 = 2_000_001;
    pub const YDB_LOCK_TIMEOUT: i32 = 2_000_002;
    pub const YDB_ERR_GVUNDEF: i32 = 150_373_210;
    pub const YDB_ERR_LVUNDEF: i32 = 150_373_234;
    pub const YDB_ERR_NODEEND: i32 = 150_373_614;
    pub const YDB_ERR_INVSTRLEN: i32 = 150_373_850;
}

impl YdbError {
    /// Interpret a C API return code.  `YDB_OK` → `Ok(())`.
    pub fn from_status(code: i32, context: &str) -> Result<()> {
        use status::*;
        match code {
            YDB_OK => Ok(()),
            YDB_ERR_GVUNDEF | YDB_ERR_LVUNDEF => {
                Err(YdbError::Undefined(context.to_string()))
            }
            YDB_ERR_NODEEND => Err(YdbError::NodeEnd),
            YDB_ERR_INVSTRLEN => Err(YdbError::BufferTooSmall { needed: 0, had: 0 }),
            YDB_TP_RESTART => Err(YdbError::Restart),
            YDB_TP_ROLLBACK => Err(YdbError::Rollback),
            YDB_LOCK_TIMEOUT => Err(YdbError::LockTimeout(0)),
            other => Err(YdbError::Raw {
                code: other,
                message: context.to_string(),
            }),
        }
    }
}
