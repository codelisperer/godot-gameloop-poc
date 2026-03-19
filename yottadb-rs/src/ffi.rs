//! Minimal, hand-written FFI declarations for the YottaDB C Simple API.
//!
//! We intentionally avoid `bindgen` so that this crate has zero build-time
//! dependencies beyond a C compiler and an installed YottaDB.  Only the
//! functions we actually call are declared here.

use std::os::raw::{c_char, c_int, c_uint, c_void};

/// The fundamental string descriptor used by every YottaDB C API call.
#[repr(C)]
#[derive(Debug)]
pub struct YdbBufferT {
    pub len_alloc: c_uint,
    pub len_used: c_uint,
    pub buf_addr: *mut c_char,
}

/// Signature of the callback passed to `ydb_tp_st`.
pub type TpCallback = unsafe extern "C" fn(
    tptoken: u64,
    errstr: *mut YdbBufferT,
    tpfnparm: *mut c_void,
) -> c_int;

// ---------------------------------------------------------------------------
// SimpleThreadAPI (_st) — safe for multi-threaded Rust programs.
// ---------------------------------------------------------------------------
extern "C" {
    pub fn ydb_init() -> c_int;
    pub fn ydb_exit() -> c_int;

    pub fn ydb_data_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        varname: *const YdbBufferT,
        subs_used: c_int,
        subsarray: *const YdbBufferT,
        ret_value: *mut c_uint,
    ) -> c_int;

    pub fn ydb_get_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        varname: *const YdbBufferT,
        subs_used: c_int,
        subsarray: *const YdbBufferT,
        ret_value: *mut YdbBufferT,
    ) -> c_int;

    pub fn ydb_set_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        varname: *const YdbBufferT,
        subs_used: c_int,
        subsarray: *const YdbBufferT,
        value: *const YdbBufferT,
    ) -> c_int;

    pub fn ydb_delete_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        varname: *const YdbBufferT,
        subs_used: c_int,
        subsarray: *const YdbBufferT,
        deltype: c_int,
    ) -> c_int;

    pub fn ydb_incr_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        varname: *const YdbBufferT,
        subs_used: c_int,
        subsarray: *const YdbBufferT,
        increment: *const YdbBufferT,
        ret_value: *mut YdbBufferT,
    ) -> c_int;

    pub fn ydb_node_next_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        varname: *const YdbBufferT,
        subs_used: c_int,
        subsarray: *const YdbBufferT,
        ret_subs_used: *mut c_int,
        ret_subsarray: *mut YdbBufferT,
    ) -> c_int;

    pub fn ydb_node_previous_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        varname: *const YdbBufferT,
        subs_used: c_int,
        subsarray: *const YdbBufferT,
        ret_subs_used: *mut c_int,
        ret_subsarray: *mut YdbBufferT,
    ) -> c_int;

    pub fn ydb_subscript_next_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        varname: *const YdbBufferT,
        subs_used: c_int,
        subsarray: *const YdbBufferT,
        ret_value: *mut YdbBufferT,
    ) -> c_int;

    pub fn ydb_subscript_previous_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        varname: *const YdbBufferT,
        subs_used: c_int,
        subsarray: *const YdbBufferT,
        ret_value: *mut YdbBufferT,
    ) -> c_int;

    pub fn ydb_lock_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        timeout_nsec: u64,
        namecount: c_int,
        // variadic — we'll call with individual wrappers
        ...
    ) -> c_int;

    pub fn ydb_lock_incr_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        timeout_nsec: u64,
        varname: *const YdbBufferT,
        subs_used: c_int,
        subsarray: *const YdbBufferT,
    ) -> c_int;

    pub fn ydb_lock_decr_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        varname: *const YdbBufferT,
        subs_used: c_int,
        subsarray: *const YdbBufferT,
    ) -> c_int;

    pub fn ydb_tp_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        tpfn: TpCallback,
        tpfnparm: *mut c_void,
        transid: *const c_char,
        namecount: c_int,
        varnames: *const YdbBufferT,
    ) -> c_int;

    pub fn ydb_str2zwr_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        str_: *const YdbBufferT,
        zwr: *mut YdbBufferT,
    ) -> c_int;

    pub fn ydb_zwr2str_st(
        tptoken: u64,
        errstr: *mut YdbBufferT,
        zwr: *const YdbBufferT,
        str_: *mut YdbBufferT,
    ) -> c_int;

    pub fn ydb_message(
        errnum: c_int,
        msg_buff: *mut YdbBufferT,
    ) -> c_int;
}

/// Delete-type constants.
pub const YDB_DEL_NODE: c_int = 0;
pub const YDB_DEL_TREE: c_int = 1;

// ---------------------------------------------------------------------------
// Helpers for building YdbBufferT from Rust types.
// ---------------------------------------------------------------------------

impl YdbBufferT {
    /// Create a read-only buffer pointing at an existing byte slice.
    ///
    /// # Safety
    /// The returned buffer borrows `data` — caller must ensure lifetime.
    pub fn from_slice(data: &[u8]) -> Self {
        YdbBufferT {
            len_alloc: data.len() as c_uint,
            len_used: data.len() as c_uint,
            buf_addr: data.as_ptr() as *mut c_char,
        }
    }

    /// Create a writable buffer backed by the given `Vec`.
    ///
    /// After a YottaDB call, `len_used` tells you how many bytes were written.
    pub fn from_vec(v: &mut Vec<u8>) -> Self {
        YdbBufferT {
            len_alloc: v.capacity() as c_uint,
            len_used: 0,
            buf_addr: v.as_mut_ptr() as *mut c_char,
        }
    }

    /// Read the content that YottaDB wrote into this buffer.
    ///
    /// # Safety
    /// Only valid after a successful YottaDB call that populated `len_used`.
    pub unsafe fn as_bytes(&self) -> &[u8] {
        std::slice::from_raw_parts(self.buf_addr as *const u8, self.len_used as usize)
    }

    /// A zero-length, null-pointer buffer (used when no subscripts are needed).
    pub fn empty() -> Self {
        YdbBufferT {
            len_alloc: 0,
            len_used: 0,
            buf_addr: std::ptr::null_mut(),
        }
    }
}
