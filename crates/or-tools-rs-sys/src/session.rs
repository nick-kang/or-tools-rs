//! A safe interface to the CP-SAT C API.
//!
//! This is the only module with unsafe code. It can't be avoided: or-tools is a
//! C++ library, and calling its C API is unsafe by definition.

use std::error::Error;
use std::ffi::{c_int, c_void};
use std::fmt::{self, Display, Formatter};
use std::ptr::{self, NonNull};
use std::slice;
use std::sync::Arc;

use prost::DecodeError;

use crate::ffi;
use crate::sat::{CpModelProto, CpSolverResponse, SatParameters};

/// The state of one CP-SAT solve.
#[derive(Debug, Default)]
#[must_use = "a session does nothing until `solve` is called"]
pub struct Session {
    /// Shared only with [`StopHandle`]s, which may outlive the solve.
    env: Arc<Env>,
}

/// Stops a solve from any thread.
#[derive(Clone, Debug)]
#[must_use = "a stop handle does nothing until `stop` is called"]
pub struct StopHandle {
    env: Arc<Env>,
}

/// Why CP-SAT could not be called or its response not be read.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum CallError {
    /// The serialized model or parameters exceed the C API's 2 GiB limit.
    TooLarge,
    /// The response could not be decoded, which suggests the linked or-tools
    /// doesn't match these bindings.
    Decode(DecodeError),
}

impl Session {
    /// Returns a handle that can stop this solve, before or while it runs.
    pub fn stop_handle(&self) -> StopHandle {
        StopHandle {
            env: Arc::clone(&self.env),
        }
    }

    /// Solves `model`, blocking until CP-SAT finishes or is stopped.
    pub fn solve(
        self,
        model: &CpModelProto,
        params: &SatParameters,
    ) -> Result<CpSolverResponse, CallError> {
        use prost::Message;

        let model = model.encode_to_vec();
        let params = params.encode_to_vec();
        let model_len = c_int::try_from(model.len()).map_err(|_| CallError::TooLarge)?;
        let params_len = c_int::try_from(params.len()).map_err(|_| CallError::TooLarge)?;

        let mut response = ResponseBuffer {
            data: ptr::null_mut(),
            len: 0,
        };
        // SAFETY: the env is live, and each buffer is valid for its length and
        // outlives the call. Taking `self` by value means an env is only ever
        // used by one solve.
        unsafe {
            ffi::SolveCpInterruptible(
                self.env.ptr.as_ptr(),
                model.as_ptr().cast(),
                model_len,
                params.as_ptr().cast(),
                params_len,
                &mut response.data,
                &mut response.len,
            );
        }
        CpSolverResponse::decode(response.as_slice()).map_err(CallError::Decode)
    }
}

impl StopHandle {
    /// Asks the solver to stop soon and return the best solution so far.
    pub fn stop(&self) {
        // SAFETY: the Arc keeps the env alive, and stopping is thread-safe.
        unsafe { ffi::SolveCpStopSearch(self.env.ptr.as_ptr()) }
    }
}

impl Display for CallError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            CallError::TooLarge => write!(f, "the model or settings exceed 2 GiB"),
            CallError::Decode(e) => write!(f, "cannot decode the CP-SAT response: {e}"),
        }
    }
}

impl Error for CallError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            CallError::TooLarge => None,
            CallError::Decode(e) => Some(e),
        }
    }
}

/// Owns a CP-SAT environment.
#[derive(Debug)]
struct Env {
    ptr: NonNull<c_void>,
}

// SAFETY: an env isn't tied to the thread that created it.
unsafe impl Send for Env {}

// SAFETY: while `Session::solve` uses an env, other threads can only reach it
// through a `StopHandle`. That calls SolveCpStopSearch, which sets a flag under
// a mutex.
unsafe impl Sync for Env {}

impl Default for Env {
    fn default() -> Self {
        // SAFETY: SolveCpNewEnv has no preconditions.
        let ptr = unsafe { ffi::SolveCpNewEnv() };
        Env {
            ptr: NonNull::new(ptr).expect("SolveCpNewEnv allocates with C++ `new`"),
        }
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        // SAFETY: the pointer came from SolveCpNewEnv and is only freed here.
        unsafe { ffi::SolveCpDestroyEnv(self.ptr.as_ptr()) }
    }
}

/// A response that the C API allocated with `malloc`, or null before the call.
struct ResponseBuffer {
    data: *mut c_void,
    len: c_int,
}

impl ResponseBuffer {
    fn as_slice(&self) -> &[u8] {
        match usize::try_from(self.len) {
            Ok(len) if !self.data.is_null() => {
                // SAFETY: SolveCpInterruptible wrote `len` bytes at `data`,
                // which stay allocated until `self` is dropped.
                unsafe { slice::from_raw_parts(self.data.cast(), len) }
            }
            _ => &[],
        }
    }
}

impl Drop for ResponseBuffer {
    fn drop(&mut self) {
        // SAFETY: `data` is null or came from `malloc`, and is only freed here.
        unsafe { libc::free(self.data) }
    }
}
