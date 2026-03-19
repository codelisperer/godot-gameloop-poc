# yottadb-rs Design Rationale

## Goal

Provide an **Apache-2.0 licensed** Rust wrapper for YottaDB's C API that is
architecturally distinct from the existing AGPL-3.0 `yottadb` crate, promoting
a **functional and reactive** programming style.

## How This Differs From the Existing `yottadb` Crate

| Aspect | Existing `yottadb` crate (AGPL-3.0) | This crate (`yottadb-rs`, Apache-2.0) |
|--------|--------------------------------------|---------------------------------------|
| **Core abstraction** | `Context` + `KeyContext` — mutable, stateful handles | `Op<T>` — immutable, composable operation values |
| **Execution model** | Methods on `KeyContext` directly call FFI | Operations are *descriptions*; `Database::exec()` interprets them |
| **Composition** | Imperative sequencing (statement by statement) | Monadic: `and_then`, `map`, `zip`, `or_else` |
| **Transactions** | `Context::tp(callback)` — nested closures | `Database::transact(op)` — same composed `Op` |
| **Iteration** | `ForwardNodeIterator` / `ReverseNodeIterator` (mutable) | `stream::nodes()`, `stream::fold_nodes()` — functional unfolds |
| **Key representation** | `Key` struct with mutable subscript vec | `KeyPath` — immutable, with `sub()` returning new copies |
| **Error handling** | `YDBError` wrapping raw codes | `YdbError` enum with named variants + `or_default()` combinator |
| **FFI approach** | `bindgen`-generated from full header | Hand-written minimal declarations (no build dependency) |
| **State management** | `tptoken` and `err_buffer` tracked in `Context` | Hidden inside the executor; user code never sees them |

## Architecture

```
┌─────────────────────────────────────────────┐
│  User code                                  │
│                                             │
│  let op = op::get(key)                      │
│      .and_then(|v| op::set(key2, v))        │
│      .map(|_| "done");                      │
│                                             │
│  db.transact(op)?;                          │
└────────────────┬────────────────────────────┘
                 │
                 │  Op<T> = Box<dyn FnOnce(&Executor) -> Result<T>>
                 │
┌────────────────▼────────────────────────────┐
│  Database / RuntimeExecutor                 │
│                                             │
│  Interprets Op tree, manages tptoken,       │
│  error buffers, buffer retry logic.         │
│  Translates KeyPath → YdbBufferT arrays.    │
└────────────────┬────────────────────────────┘
                 │
                 │  unsafe FFI calls
                 │
┌────────────────▼────────────────────────────┐
│  ffi.rs — hand-written extern "C" decls     │
│  (ydb_get_st, ydb_set_st, ydb_tp_st, …)    │
└────────────────┬────────────────────────────┘
                 │
                 ▼
         libyottadb.so (C)
```

## Key Design Decisions

### 1. Operations as Data (Free Monad–style)

The central insight: instead of `context.key.get()` performing a side effect,
`op::get(key)` returns a *value* describing the intent.  This is the same
pattern used by Haskell's `IO`, Scala's `ZIO`, and Rust's `Future`.

Benefits:
- **Testability**: You can inspect/mock operations without a real database.
- **Composability**: `and_then` / `zip` / `map` chain operations declaratively.
- **Transaction safety**: The entire composed `Op` runs inside one `ydb_tp_st`
  call — no risk of accidentally performing non-transactional work inside a
  transaction callback.

### 2. Immutable KeyPaths

`KeyPath::sub("x")` returns a *new* key, leaving the original unchanged.
This is safe for sharing across closures in composed operations.

### 3. Hand-written FFI

We declare only the `_st` (SimpleThreadAPI) functions we use, avoiding
the build-time cost of `bindgen` and the coupling to a specific header version.

### 4. Functional Iteration

Instead of mutable iterators, we provide `stream::nodes()`, `stream::fold_nodes()`,
and `stream::filter_map_nodes()` — functions that take a starting key and return
an `Op` producing a collected result.  These compose naturally with other `Op`s.

## Legal Notes

This wrapper is a **clean-room design**:

- The YottaDB C API (function signatures, constants, data structures) is a
  **functional interface** — not subject to copyright.  Any Rust FFI wrapper
  must declare the same `extern "C"` signatures; that's unavoidable.
- The **wrapper design** — how the Rust API is shaped, what abstractions are
  provided, how composition works — is where originality lives.  Our design
  (composable `Op<T>`, immutable `KeyPath`, functional streams, executor
  pattern) is fundamentally different from the existing crate's `Context` /
  `KeyContext` / mutable-iterator design.
- No code from the existing `yottadb` crate was copied or consulted during
  implementation.

## License

Apache-2.0
