//! # yottadb-rs
//!
//! A functional/reactive Rust wrapper for the YottaDB C API.
//!
//! ## Design Philosophy
//!
//! Unlike imperative wrappers that mutate context objects, `yottadb-rs` treats
//! database operations as **composable, first-class values**. You describe what
//! you want to do by building an [`Op`] pipeline, then execute it against a
//! [`Database`] handle. This design:
//!
//! - Separates description from execution (like a free monad)
//! - Makes operations composable via `and_then`, `map`, and `zip`
//! - Enables transaction composition without callback nesting
//! - Keeps all YottaDB state behind a single execution boundary
//!
//! ## Quick Example
//!
//! ```rust,no_run
//! use yottadb_rs::{key, op, Database};
//!
//! let db = Database::open().unwrap();
//!
//! // Build a composed operation — no side effects yet
//! let pipeline = op::set(key!("^inventory", "apples"), "150")
//!     .and_then(|_| op::set(key!("^inventory", "oranges"), "230"))
//!     .and_then(|_| op::get(key!("^inventory", "apples")));
//!
//! // Execute atomically in a transaction
//! let count = db.transact(pipeline).unwrap();
//! assert_eq!(count.as_str(), "150");
//! ```

pub mod error;
pub mod ffi;
pub mod key;
pub mod op;
pub mod value;
pub mod database;
pub mod stream;

pub use database::Database;
pub use error::{YdbError, Result};
pub use key::KeyPath;
pub use op::Op;
pub use value::Value;
