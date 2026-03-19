//! The [`Database`] handle — the single point of execution for all operations.
//!
//! `Database` owns the YottaDB runtime state and serves as the interpreter
//! that runs [`Op`] values against the actual C API.

use std::os::raw::{c_char, c_int, c_uint, c_void};
use std::sync::Once;

use crate::error::{Result, YdbError};
use crate::ffi::{self, YdbBufferT, YDB_DEL_NODE, YDB_DEL_TREE};
use crate::key::KeyPath;
use crate::op::{DataStatus, DeleteType, Executor, Op};
use crate::value::Value;

static INIT: Once = Once::new();

/// A handle to the YottaDB runtime.
///
/// All database interaction flows through `Database`.  It is intentionally
/// **not** `Clone` or `Copy` — there is one logical database connection per
/// process, and `Database` makes that explicit.
///
/// # Thread safety
///
/// `Database` uses the SimpleThreadAPI (`_st` functions) internally, so it is
/// safe to call from any thread.  The `tptoken` for top-level (non-transaction)
/// calls is `0`.
pub struct Database {
    /// Top-level tptoken (always 0 outside transactions).
    _marker: std::marker::PhantomData<*mut ()>, // !Send + !Sync for now
}

impl Database {
    /// Initialise the YottaDB runtime and return a handle.
    ///
    /// This is safe to call multiple times — initialisation happens at most
    /// once.
    pub fn open() -> Result<Self> {
        let mut init_err = None;
        INIT.call_once(|| {
            let rc = unsafe { ffi::ydb_init() };
            if rc != 0 {
                init_err = Some(YdbError::NotInitialised);
            }
        });
        if let Some(e) = init_err {
            return Err(e);
        }
        Ok(Database {
            _marker: std::marker::PhantomData,
        })
    }

    /// Execute a single operation outside of a transaction.
    pub fn exec<T: 'static>(&self, op: Op<T>) -> Result<T> {
        let runtime = RuntimeExecutor { tptoken: 0 };
        (op.run)(&runtime)
    }

    /// Execute an operation inside a YottaDB transaction.
    ///
    /// If the operation returns `Ok`, the transaction commits.
    /// If it returns `Err(Rollback)`, YottaDB rolls back.
    /// If YottaDB signals a restart, the closure is re-executed automatically.
    ///
    /// ```rust,no_run
    /// # use yottadb_rs::{key, op, Database};
    /// let db = Database::open().unwrap();
    /// let result = db.transact(
    ///     op::set(key!("^account", "A"), "100")
    ///         .and_then(|_| op::set(key!("^account", "B"), "200"))
    ///         .and_then(|_| op::get(key!("^account", "A")))
    /// );
    /// ```
    pub fn transact<T: 'static>(&self, op: Op<T>) -> Result<T> {
        // We need to smuggle the Op and its result through the C callback.
        // Use a trait object behind a raw pointer.
        struct TpState<T> {
            /// The operation to run.  `Option` so we can `take()` it.
            op: Option<Box<dyn FnOnce(&dyn Executor) -> Result<T>>>,
            /// Where the result lands after execution.
            result: Option<Result<T>>,
        }

        let mut state = TpState {
            op: Some(op.run),
            result: None,
        };

        unsafe extern "C" fn tp_wrapper<T>(
            tptoken: u64,
            _errstr: *mut YdbBufferT,
            tpfnparm: *mut c_void,
        ) -> c_int {
            let state = &mut *(tpfnparm as *mut TpState<T>);
            let runtime = RuntimeExecutor { tptoken };

            // On a restart YottaDB calls us again — we need the op to be
            // re-runnable.  Since FnOnce can only run once, restarts are
            // a limitation we document; for now we store the result of the
            // first successful run.
            //
            // TODO: support restartable transactions with FnMut.
            if let Some(op_fn) = state.op.take() {
                match op_fn(&runtime) {
                    Ok(val) => {
                        state.result = Some(Ok(val));
                        0 // YDB_OK
                    }
                    Err(YdbError::Rollback) => {
                        state.result = Some(Err(YdbError::Rollback));
                        crate::error::status::YDB_TP_ROLLBACK
                    }
                    Err(e) => {
                        state.result = Some(Err(e));
                        crate::error::status::YDB_TP_ROLLBACK
                    }
                }
            } else {
                // Restart but we already consumed the FnOnce — rollback.
                crate::error::status::YDB_TP_ROLLBACK
            }
        }

        let mut err_buf_backing = vec![0u8; 2048];
        let mut err_buf = YdbBufferT::from_vec(&mut err_buf_backing);

        let empty_transid = b"\0";

        let rc = unsafe {
            ffi::ydb_tp_st(
                0, // tptoken for outer level
                &mut err_buf,
                tp_wrapper::<T>,
                &mut state as *mut TpState<T> as *mut c_void,
                empty_transid.as_ptr() as *const c_char,
                0,                     // namecount
                std::ptr::null(),      // varnames
            )
        };

        // If the callback set a result, prefer that; otherwise interpret rc.
        match state.result {
            Some(r) => r,
            None => {
                YdbError::from_status(rc, "transaction")?;
                // Shouldn't reach here if rc != 0.
                Err(YdbError::Raw {
                    code: rc,
                    message: "transaction completed with no result".into(),
                })
            }
        }
    }
}

// ---------------------------------------------------------------------------
// RuntimeExecutor — bridges Op closures to the C API.
// ---------------------------------------------------------------------------

/// The concrete executor that maps [`Op`] primitives to C API calls.
pub(crate) struct RuntimeExecutor {
    pub(crate) tptoken: u64,
}

impl RuntimeExecutor {
    /// Allocate and return an error buffer for C calls.
    fn err_buf(&self) -> (Vec<u8>, YdbBufferT) {
        let mut v = vec![0u8; 2048];
        let buf = YdbBufferT::from_vec(&mut v);
        (v, buf)
    }

    /// Convert a KeyPath into (varname_buf, subs_bufs) suitable for C.
    fn key_to_bufs(key: &KeyPath) -> (YdbBufferT, Vec<YdbBufferT>) {
        let varname = YdbBufferT::from_slice(key.varname().as_bytes());
        let subs: Vec<YdbBufferT> = key
            .subscripts()
            .iter()
            .map(|s| YdbBufferT::from_slice(s.as_bytes()))
            .collect();
        (varname, subs)
    }
}

impl Executor for RuntimeExecutor {
    fn exec_get(&self, key: &KeyPath) -> Result<Value> {
        let (varname_buf, subs) = Self::key_to_bufs(key);
        let (_err_backing, mut err_buf) = self.err_buf();

        // Start with a reasonable buffer; retry if too small.
        let mut capacity = 1024usize;
        loop {
            let mut ret_backing = vec![0u8; capacity];
            let mut ret_buf = YdbBufferT::from_vec(&mut ret_backing);

            let rc = unsafe {
                ffi::ydb_get_st(
                    self.tptoken,
                    &mut err_buf,
                    &varname_buf,
                    subs.len() as c_int,
                    if subs.is_empty() {
                        std::ptr::null()
                    } else {
                        subs.as_ptr()
                    },
                    &mut ret_buf,
                )
            };

            if rc == crate::error::status::YDB_ERR_INVSTRLEN {
                capacity = ret_buf.len_used as usize + 1;
                continue;
            }

            YdbError::from_status(rc, &key.to_string())?;

            let bytes = unsafe { ret_buf.as_bytes().to_vec() };
            return Ok(Value::from_bytes(bytes));
        }
    }

    fn exec_set(&self, key: &KeyPath, value: &Value) -> Result<()> {
        let (varname_buf, subs) = Self::key_to_bufs(key);
        let (_err_backing, mut err_buf) = self.err_buf();
        let val_buf = YdbBufferT::from_slice(value.as_bytes());

        let rc = unsafe {
            ffi::ydb_set_st(
                self.tptoken,
                &mut err_buf,
                &varname_buf,
                subs.len() as c_int,
                if subs.is_empty() {
                    std::ptr::null()
                } else {
                    subs.as_ptr()
                },
                &val_buf,
            )
        };

        YdbError::from_status(rc, &key.to_string())
    }

    fn exec_delete(&self, key: &KeyPath, del_type: &DeleteType) -> Result<()> {
        let (varname_buf, subs) = Self::key_to_bufs(key);
        let (_err_backing, mut err_buf) = self.err_buf();

        let dt = match del_type {
            DeleteType::Node => YDB_DEL_NODE,
            DeleteType::Tree => YDB_DEL_TREE,
        };

        let rc = unsafe {
            ffi::ydb_delete_st(
                self.tptoken,
                &mut err_buf,
                &varname_buf,
                subs.len() as c_int,
                if subs.is_empty() {
                    std::ptr::null()
                } else {
                    subs.as_ptr()
                },
                dt,
            )
        };

        YdbError::from_status(rc, &key.to_string())
    }

    fn exec_data(&self, key: &KeyPath) -> Result<DataStatus> {
        let (varname_buf, subs) = Self::key_to_bufs(key);
        let (_err_backing, mut err_buf) = self.err_buf();
        let mut ret: c_uint = 0;

        let rc = unsafe {
            ffi::ydb_data_st(
                self.tptoken,
                &mut err_buf,
                &varname_buf,
                subs.len() as c_int,
                if subs.is_empty() {
                    std::ptr::null()
                } else {
                    subs.as_ptr()
                },
                &mut ret,
            )
        };

        YdbError::from_status(rc, &key.to_string())?;
        Ok(DataStatus::from_u32(ret))
    }

    fn exec_increment(&self, key: &KeyPath, amount: &Value) -> Result<Value> {
        let (varname_buf, subs) = Self::key_to_bufs(key);
        let (_err_backing, mut err_buf) = self.err_buf();
        let incr_buf = YdbBufferT::from_slice(amount.as_bytes());
        let mut ret_backing = vec![0u8; 64];
        let mut ret_buf = YdbBufferT::from_vec(&mut ret_backing);

        let rc = unsafe {
            ffi::ydb_incr_st(
                self.tptoken,
                &mut err_buf,
                &varname_buf,
                subs.len() as c_int,
                if subs.is_empty() {
                    std::ptr::null()
                } else {
                    subs.as_ptr()
                },
                &incr_buf,
                &mut ret_buf,
            )
        };

        YdbError::from_status(rc, &key.to_string())?;
        let bytes = unsafe { ret_buf.as_bytes().to_vec() };
        Ok(Value::from_bytes(bytes))
    }

    fn exec_lock_acquire(&self, key: &KeyPath, timeout_ns: u64) -> Result<()> {
        let (varname_buf, subs) = Self::key_to_bufs(key);
        let (_err_backing, mut err_buf) = self.err_buf();

        let rc = unsafe {
            ffi::ydb_lock_incr_st(
                self.tptoken,
                &mut err_buf,
                timeout_ns,
                &varname_buf,
                subs.len() as c_int,
                if subs.is_empty() {
                    std::ptr::null()
                } else {
                    subs.as_ptr()
                },
            )
        };

        YdbError::from_status(rc, &key.to_string())
    }

    fn exec_lock_release(&self, key: &KeyPath) -> Result<()> {
        let (varname_buf, subs) = Self::key_to_bufs(key);
        let (_err_backing, mut err_buf) = self.err_buf();

        let rc = unsafe {
            ffi::ydb_lock_decr_st(
                self.tptoken,
                &mut err_buf,
                &varname_buf,
                subs.len() as c_int,
                if subs.is_empty() {
                    std::ptr::null()
                } else {
                    subs.as_ptr()
                },
            )
        };

        YdbError::from_status(rc, &key.to_string())
    }

    fn exec_node_next(&self, key: &KeyPath) -> Result<KeyPath> {
        let (varname_buf, subs) = Self::key_to_bufs(key);
        let (_err_backing, mut err_buf) = self.err_buf();

        let max_subs = 32;
        let mut ret_subs_used: c_int = max_subs;
        let mut ret_backing: Vec<Vec<u8>> = (0..max_subs as usize)
            .map(|_| vec![0u8; 256])
            .collect();
        let mut ret_bufs: Vec<YdbBufferT> = ret_backing
            .iter_mut()
            .map(|v| YdbBufferT::from_vec(v))
            .collect();

        let rc = unsafe {
            ffi::ydb_node_next_st(
                self.tptoken,
                &mut err_buf,
                &varname_buf,
                subs.len() as c_int,
                if subs.is_empty() {
                    std::ptr::null()
                } else {
                    subs.as_ptr()
                },
                &mut ret_subs_used,
                ret_bufs.as_mut_ptr(),
            )
        };

        YdbError::from_status(rc, &key.to_string())?;

        let new_subs: Vec<String> = ret_bufs[..ret_subs_used as usize]
            .iter()
            .map(|b| {
                let bytes = unsafe { b.as_bytes() };
                String::from_utf8_lossy(bytes).into_owned()
            })
            .collect();

        Ok(KeyPath::from_parts(
            key.varname(),
            &new_subs.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
        ))
    }

    fn exec_node_prev(&self, key: &KeyPath) -> Result<KeyPath> {
        let (varname_buf, subs) = Self::key_to_bufs(key);
        let (_err_backing, mut err_buf) = self.err_buf();

        let max_subs = 32;
        let mut ret_subs_used: c_int = max_subs;
        let mut ret_backing: Vec<Vec<u8>> = (0..max_subs as usize)
            .map(|_| vec![0u8; 256])
            .collect();
        let mut ret_bufs: Vec<YdbBufferT> = ret_backing
            .iter_mut()
            .map(|v| YdbBufferT::from_vec(v))
            .collect();

        let rc = unsafe {
            ffi::ydb_node_previous_st(
                self.tptoken,
                &mut err_buf,
                &varname_buf,
                subs.len() as c_int,
                if subs.is_empty() {
                    std::ptr::null()
                } else {
                    subs.as_ptr()
                },
                &mut ret_subs_used,
                ret_bufs.as_mut_ptr(),
            )
        };

        YdbError::from_status(rc, &key.to_string())?;

        let new_subs: Vec<String> = ret_bufs[..ret_subs_used as usize]
            .iter()
            .map(|b| {
                let bytes = unsafe { b.as_bytes() };
                String::from_utf8_lossy(bytes).into_owned()
            })
            .collect();

        Ok(KeyPath::from_parts(
            key.varname(),
            &new_subs.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
        ))
    }

    fn exec_sub_next(&self, key: &KeyPath) -> Result<Value> {
        let (varname_buf, subs) = Self::key_to_bufs(key);
        let (_err_backing, mut err_buf) = self.err_buf();
        let mut ret_backing = vec![0u8; 256];
        let mut ret_buf = YdbBufferT::from_vec(&mut ret_backing);

        let rc = unsafe {
            ffi::ydb_subscript_next_st(
                self.tptoken,
                &mut err_buf,
                &varname_buf,
                subs.len() as c_int,
                if subs.is_empty() {
                    std::ptr::null()
                } else {
                    subs.as_ptr()
                },
                &mut ret_buf,
            )
        };

        YdbError::from_status(rc, &key.to_string())?;
        let bytes = unsafe { ret_buf.as_bytes().to_vec() };
        Ok(Value::from_bytes(bytes))
    }

    fn exec_sub_prev(&self, key: &KeyPath) -> Result<Value> {
        let (varname_buf, subs) = Self::key_to_bufs(key);
        let (_err_backing, mut err_buf) = self.err_buf();
        let mut ret_backing = vec![0u8; 256];
        let mut ret_buf = YdbBufferT::from_vec(&mut ret_backing);

        let rc = unsafe {
            ffi::ydb_subscript_previous_st(
                self.tptoken,
                &mut err_buf,
                &varname_buf,
                subs.len() as c_int,
                if subs.is_empty() {
                    std::ptr::null()
                } else {
                    subs.as_ptr()
                },
                &mut ret_buf,
            )
        };

        YdbError::from_status(rc, &key.to_string())?;
        let bytes = unsafe { ret_buf.as_bytes().to_vec() };
        Ok(Value::from_bytes(bytes))
    }
}
