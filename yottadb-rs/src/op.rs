//! Composable database operations.
//!
//! An [`Op<T>`] describes a database operation that, when executed, produces a
//! value of type `T`.  Operations are **inert values** — constructing one does
//! not touch the database.  You compose them with combinators like
//! [`and_then`](Op::and_then), [`map`](Op::map), and [`zip`](Op::zip), then
//! hand the result to [`Database::exec`](crate::Database::exec) or
//! [`Database::transact`](crate::Database::transact).
//!
//! This "operations as data" pattern is analogous to a free monad: it
//! separates *what* you want to do from *how* it gets done, enabling
//! inspection, batching, and transactional grouping without callbacks.
//!
//! # Examples
//!
//! ```rust,no_run
//! use yottadb_rs::{key, op};
//!
//! // A single get:
//! let read = op::get(key!("^cfg", "timeout"));
//!
//! // Sequencing two writes then a read:
//! let pipeline = op::set(key!("^cfg", "timeout"), "30")
//!     .and_then(|_| op::set(key!("^cfg", "retries"), "5"))
//!     .and_then(|_| op::get(key!("^cfg", "timeout")));
//!
//! // Running two reads in "parallel" (executed sequentially but composed declaratively):
//! let both = op::get(key!("^cfg", "timeout"))
//!     .zip(op::get(key!("^cfg", "retries")));
//! ```

use crate::key::KeyPath;
use crate::value::Value;
use crate::error::Result;

/// Describes what kind of delete to perform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeleteType {
    /// Delete only the specified node's value.
    Node,
    /// Delete the node and its entire subtree.
    Tree,
}

/// The status of a node, returned by [`data`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataStatus {
    /// No value, no subtree.
    NoData,
    /// Has a value, no subtree.
    ValueOnly,
    /// No value, has subtree.
    SubtreeOnly,
    /// Has both a value and a subtree.
    ValueAndSubtree,
}

impl DataStatus {
    pub(crate) fn from_u32(n: u32) -> Self {
        match n {
            0 => DataStatus::NoData,
            1 => DataStatus::ValueOnly,
            10 => DataStatus::SubtreeOnly,
            11 => DataStatus::ValueAndSubtree,
            _ => DataStatus::NoData,
        }
    }

    /// Does this node have a value?
    pub fn has_value(&self) -> bool {
        matches!(self, DataStatus::ValueOnly | DataStatus::ValueAndSubtree)
    }

    /// Does this node have children?
    pub fn has_subtree(&self) -> bool {
        matches!(self, DataStatus::SubtreeOnly | DataStatus::ValueAndSubtree)
    }
}

// ---------------------------------------------------------------------------
// The Op<T> type — a composable description of a database operation.
// ---------------------------------------------------------------------------

/// A composable, lazy database operation that produces a value of type `T`.
///
/// `Op` values are pure descriptions — they do not execute until handed to
/// a [`Database`](crate::Database).
pub struct Op<T> {
    /// The internal representation — a boxed closure that, given an executor,
    /// produces `Result<T>`.
    ///
    /// This is intentionally opaque; the public API is the set of
    /// constructors (`get`, `set`, …) and combinators (`map`, `and_then`, …).
    pub(crate) run: Box<dyn FnOnce(&dyn Executor) -> Result<T>>,
}

/// Trait used internally so `Op` closures can call back into the database
/// executor.  Not exposed publicly.
pub(crate) trait Executor {
    fn exec_get(&self, key: &KeyPath) -> Result<Value>;
    fn exec_set(&self, key: &KeyPath, value: &Value) -> Result<()>;
    fn exec_delete(&self, key: &KeyPath, del_type: &DeleteType) -> Result<()>;
    fn exec_data(&self, key: &KeyPath) -> Result<DataStatus>;
    fn exec_increment(&self, key: &KeyPath, amount: &Value) -> Result<Value>;
    fn exec_lock_acquire(&self, key: &KeyPath, timeout_ns: u64) -> Result<()>;
    fn exec_lock_release(&self, key: &KeyPath) -> Result<()>;
    fn exec_node_next(&self, key: &KeyPath) -> Result<KeyPath>;
    fn exec_node_prev(&self, key: &KeyPath) -> Result<KeyPath>;
    fn exec_sub_next(&self, key: &KeyPath) -> Result<Value>;
    fn exec_sub_prev(&self, key: &KeyPath) -> Result<Value>;
}

// ---------------------------------------------------------------------------
// Constructors — each creates a single-step Op.
// ---------------------------------------------------------------------------

/// Retrieve the value at `key`.
pub fn get(key: KeyPath) -> Op<Value> {
    Op {
        run: Box::new(move |exec| exec.exec_get(&key)),
    }
}

/// Set `key` to `value`.
pub fn set(key: KeyPath, value: impl Into<Value>) -> Op<()> {
    let v = value.into();
    Op {
        run: Box::new(move |exec| exec.exec_set(&key, &v)),
    }
}

/// Delete a node (or tree).
pub fn delete(key: KeyPath, del_type: DeleteType) -> Op<()> {
    Op {
        run: Box::new(move |exec| exec.exec_delete(&key, &del_type)),
    }
}

/// Query the data status of `key`.
pub fn data(key: KeyPath) -> Op<DataStatus> {
    Op {
        run: Box::new(move |exec| exec.exec_data(&key)),
    }
}

/// Atomically increment a numeric value and return the result.
pub fn increment(key: KeyPath, amount: impl Into<Value>) -> Op<Value> {
    let a = amount.into();
    Op {
        run: Box::new(move |exec| exec.exec_increment(&key, &a)),
    }
}

/// Acquire an incremental lock on `key` with the given timeout (nanoseconds).
pub fn lock(key: KeyPath, timeout_ns: u64) -> Op<()> {
    Op {
        run: Box::new(move |exec| exec.exec_lock_acquire(&key, timeout_ns)),
    }
}

/// Release an incremental lock on `key`.
pub fn unlock(key: KeyPath) -> Op<()> {
    Op {
        run: Box::new(move |exec| exec.exec_lock_release(&key)),
    }
}

/// Return a pure value without touching the database.
pub fn pure<T: 'static>(value: T) -> Op<T> {
    Op {
        run: Box::new(move |_| Ok(value)),
    }
}

/// An operation that always fails with the given error.
pub fn fail<T: 'static>(err: crate::error::YdbError) -> Op<T> {
    Op {
        run: Box::new(move |_| Err(err)),
    }
}

// ---------------------------------------------------------------------------
// Combinators
// ---------------------------------------------------------------------------

impl<T: 'static> Op<T> {
    /// Transform the output of this operation.
    ///
    /// ```rust,no_run
    /// # use yottadb_rs::{key, op};
    /// let timeout: op::Op<i64> = op::get(key!("^cfg", "timeout"))
    ///     .map(|v| v.as_i64().unwrap_or(30));
    /// ```
    pub fn map<U: 'static>(self, f: impl FnOnce(T) -> U + 'static) -> Op<U> {
        Op {
            run: Box::new(move |exec| {
                let t = (self.run)(exec)?;
                Ok(f(t))
            }),
        }
    }

    /// Sequence this operation with a dependent follow-up.
    ///
    /// The closure receives the result of `self` and returns the next
    /// operation to execute.  This is the monadic `bind` / `>>=`.
    ///
    /// ```rust,no_run
    /// # use yottadb_rs::{key, op};
    /// let pipeline = op::get(key!("^user", "1", "name"))
    ///     .and_then(|name| op::set(key!("^log", "last_seen"), name));
    /// ```
    pub fn and_then<U: 'static>(
        self,
        f: impl FnOnce(T) -> Op<U> + 'static,
    ) -> Op<U> {
        Op {
            run: Box::new(move |exec| {
                let t = (self.run)(exec)?;
                let next = f(t);
                (next.run)(exec)
            }),
        }
    }

    /// Execute `self` and `other` (sequentially) and return both results.
    ///
    /// ```rust,no_run
    /// # use yottadb_rs::{key, op};
    /// let pair = op::get(key!("^a")).zip(op::get(key!("^b")));
    /// ```
    pub fn zip<U: 'static>(self, other: Op<U>) -> Op<(T, U)> {
        Op {
            run: Box::new(move |exec| {
                let t = (self.run)(exec)?;
                let u = (other.run)(exec)?;
                Ok((t, u))
            }),
        }
    }

    /// If this operation fails, try the fallback instead.
    pub fn or_else(self, fallback: impl FnOnce(crate::error::YdbError) -> Op<T> + 'static) -> Op<T> {
        Op {
            run: Box::new(move |exec| {
                match (self.run)(exec) {
                    Ok(t) => Ok(t),
                    Err(e) => {
                        let alt = fallback(e);
                        (alt.run)(exec)
                    }
                }
            }),
        }
    }

    /// Provide a default if the operation results in an "undefined" error.
    pub fn or_default(self, default: T) -> Op<T>
    where
        T: Clone,
    {
        self.or_else(move |e| {
            if matches!(e, crate::error::YdbError::Undefined(_)) {
                pure(default)
            } else {
                fail(e)
            }
        })
    }

    /// Discard the result, producing `()`.
    pub fn void(self) -> Op<()> {
        self.map(|_| ())
    }
}

// ---------------------------------------------------------------------------
// Batch helpers
// ---------------------------------------------------------------------------

/// Execute a sequence of operations, collecting results into a `Vec`.
pub fn sequence<T: 'static>(ops: Vec<Op<T>>) -> Op<Vec<T>> {
    Op {
        run: Box::new(move |exec| {
            let mut results = Vec::with_capacity(ops.len());
            for op in ops {
                results.push((op.run)(exec)?);
            }
            Ok(results)
        }),
    }
}

/// Execute a list of void operations in order.
pub fn sequence_void(ops: Vec<Op<()>>) -> Op<()> {
    Op {
        run: Box::new(move |exec| {
            for op in ops {
                (op.run)(exec)?;
            }
            Ok(())
        }),
    }
}
