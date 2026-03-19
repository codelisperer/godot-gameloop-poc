//! Functional iteration over YottaDB node/subscript trees.
//!
//! Instead of the imperative iterator protocol (`next()` mutating state),
//! we provide **unfold-style** traversal: you specify a starting key and
//! a direction, and get back a lazy stream of `(KeyPath, Value)` pairs
//! that can be processed with familiar functional combinators.
//!
//! Because YottaDB's C API is inherently synchronous, these "streams" are
//! pull-based iterators under the hood — but exposed with a functional API
//! that composes with `Op`.

use crate::error::YdbError;
use crate::key::KeyPath;
use crate::op::Op;
use crate::value::Value;

/// Direction of traversal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Direction {
    Forward,
    Reverse,
}

/// A lazy sequence of key-value pairs produced by traversing the database.
///
/// This is an `Op` that, when executed, returns a `Vec<(KeyPath, Value)>`
/// up to the specified limit.
///
/// # Example
///
/// ```rust,no_run
/// use yottadb_rs::{key, op, Database};
/// use yottadb_rs::stream::{self, Direction};
///
/// let db = Database::open().unwrap();
///
/// // Collect the first 100 nodes under ^inventory
/// let nodes = db.exec(
///     stream::nodes(key!("^inventory"), Direction::Forward, 100)
/// ).unwrap();
///
/// for (key, value) in &nodes {
///     println!("{} = {}", key, value);
/// }
/// ```
pub fn nodes(start: KeyPath, direction: Direction, limit: usize) -> Op<Vec<(KeyPath, Value)>> {
    Op {
        run: Box::new(move |exec| {
            let mut results = Vec::new();
            let mut current = start;

            for _ in 0..limit {
                let next_key = match direction {
                    Direction::Forward => exec.exec_node_next(&current),
                    Direction::Reverse => exec.exec_node_prev(&current),
                };

                match next_key {
                    Ok(k) => {
                        // Try to get the value at this node.
                        match exec.exec_get(&k) {
                            Ok(v) => {
                                current = k.clone();
                                results.push((k, v));
                            }
                            Err(YdbError::Undefined(_)) => {
                                // Node exists in tree but has no value; skip.
                                current = k;
                            }
                            Err(e) => return Err(e),
                        }
                    }
                    Err(YdbError::NodeEnd) => break,
                    Err(e) => return Err(e),
                }
            }

            Ok(results)
        }),
    }
}

/// Iterate over subscripts at a given level.
///
/// Starting from `key`, yields the next (or previous) subscript values
/// at the same level, up to `limit`.
pub fn subscripts(
    start: KeyPath,
    direction: Direction,
    limit: usize,
) -> Op<Vec<String>> {
    Op {
        run: Box::new(move |exec| {
            let mut results = Vec::new();
            let mut current = start;

            for _ in 0..limit {
                let next_sub = match direction {
                    Direction::Forward => exec.exec_sub_next(&current),
                    Direction::Reverse => exec.exec_sub_prev(&current),
                };

                match next_sub {
                    Ok(v) => {
                        let s = v.to_string_lossy();
                        // Build the next key with this subscript replacing the last.
                        if let Some(parent) = current.parent() {
                            current = parent.sub(&s);
                        } else {
                            current = current.sub(&s);
                        }
                        results.push(s);
                    }
                    Err(YdbError::NodeEnd) => break,
                    Err(e) => return Err(e),
                }
            }

            Ok(results)
        }),
    }
}

/// Fold over all nodes in the subtree, accumulating a result.
///
/// This is the functional equivalent of a cursor scan with an accumulator.
///
/// ```rust,no_run
/// use yottadb_rs::{key, Database};
/// use yottadb_rs::stream;
///
/// let db = Database::open().unwrap();
///
/// // Sum all numeric values under ^totals
/// let sum = db.exec(
///     stream::fold_nodes(
///         key!("^totals"),
///         0i64,
///         |acc, _key, value| acc + value.as_i64().unwrap_or(0),
///         1000,
///     )
/// ).unwrap();
/// ```
pub fn fold_nodes<A: 'static>(
    start: KeyPath,
    init: A,
    f: impl Fn(A, &KeyPath, &Value) -> A + 'static,
    limit: usize,
) -> Op<A> {
    Op {
        run: Box::new(move |exec| {
            let mut acc = init;
            let mut current = start;

            for _ in 0..limit {
                match exec.exec_node_next(&current) {
                    Ok(k) => {
                        match exec.exec_get(&k) {
                            Ok(v) => {
                                acc = f(acc, &k, &v);
                                current = k;
                            }
                            Err(YdbError::Undefined(_)) => {
                                current = k;
                            }
                            Err(e) => return Err(e),
                        }
                    }
                    Err(YdbError::NodeEnd) => break,
                    Err(e) => return Err(e),
                }
            }

            Ok(acc)
        }),
    }
}

/// Filter-map over nodes: visit each node, optionally transform it, collect results.
pub fn filter_map_nodes<B: 'static>(
    start: KeyPath,
    f: impl Fn(&KeyPath, &Value) -> Option<B> + 'static,
    limit: usize,
) -> Op<Vec<B>> {
    Op {
        run: Box::new(move |exec| {
            let mut results = Vec::new();
            let mut current = start;

            for _ in 0..limit {
                match exec.exec_node_next(&current) {
                    Ok(k) => {
                        match exec.exec_get(&k) {
                            Ok(v) => {
                                if let Some(b) = f(&k, &v) {
                                    results.push(b);
                                }
                                current = k;
                            }
                            Err(YdbError::Undefined(_)) => {
                                current = k;
                            }
                            Err(e) => return Err(e),
                        }
                    }
                    Err(YdbError::NodeEnd) => break,
                    Err(e) => return Err(e),
                }
            }

            Ok(results)
        }),
    }
}
