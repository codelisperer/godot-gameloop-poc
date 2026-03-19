//! Basic usage of yottadb-rs showing the functional/composable style.
//!
//! Run with: cargo run --example basic_usage
//! (Requires YottaDB to be installed and $ydb_dist set.)

use yottadb_rs::{key, op, Database};
use yottadb_rs::stream::{self, Direction};

fn main() -> yottadb_rs::Result<()> {
    let db = Database::open()?;

    // --- Simple operations ---

    // Set a value (nothing happens until exec)
    let write_op = op::set(key!("^hello", "world"), "42");
    db.exec(write_op)?;

    // Read it back
    let read_op = op::get(key!("^hello", "world"));
    let val = db.exec(read_op)?;
    println!("^hello(\"world\") = {}", val);

    // --- Composed pipeline ---
    // Build a multi-step operation as a single value, then execute it.

    let pipeline = op::set(key!("^inventory", "apples"), "150")
        .and_then(|_| op::set(key!("^inventory", "oranges"), "230"))
        .and_then(|_| op::set(key!("^inventory", "bananas"), "80"))
        .and_then(|_| {
            // Read two values and combine them
            op::get(key!("^inventory", "apples"))
                .zip(op::get(key!("^inventory", "oranges")))
                .map(|(a, o)| {
                    let total = a.as_i64().unwrap_or(0) + o.as_i64().unwrap_or(0);
                    println!("Apples + Oranges = {}", total);
                    total
                })
        });

    let total = db.exec(pipeline)?;
    println!("Pipeline result: {}", total);

    // --- Transaction ---
    // The same composable style, but executed atomically.

    let transfer = op::get(key!("^account", "A"))
        .and_then(|balance_a| {
            let a = balance_a.as_i64().unwrap_or(1000);
            let transfer_amount = 100i64;
            op::set(key!("^account", "A"), Value::from(a - transfer_amount))
                .and_then(move |_| {
                    op::get(key!("^account", "B")).and_then(move |balance_b| {
                        let b = balance_b.as_i64().unwrap_or(500);
                        op::set(key!("^account", "B"), Value::from(b + transfer_amount))
                    })
                })
        });

    // First set initial balances
    db.exec(
        op::set(key!("^account", "A"), "1000")
            .and_then(|_| op::set(key!("^account", "B"), "500")),
    )?;

    // Execute the transfer atomically
    db.transact(transfer)?;

    // Verify
    let balances = db.exec(
        op::get(key!("^account", "A"))
            .zip(op::get(key!("^account", "B")))
    )?;
    println!("Account A: {}, Account B: {}", balances.0, balances.1);

    // --- Functional traversal ---

    let items = db.exec(
        stream::nodes(key!("^inventory"), Direction::Forward, 100)
    )?;

    println!("\nInventory:");
    for (k, v) in &items {
        println!("  {} = {}", k, v);
    }

    // Fold: sum all inventory
    let total_inventory = db.exec(
        stream::fold_nodes(
            key!("^inventory"),
            0i64,
            |acc, _k, v| acc + v.as_i64().unwrap_or(0),
            100,
        )
    )?;
    println!("Total inventory: {}", total_inventory);

    Ok(())
}

use yottadb_rs::value::Value;
