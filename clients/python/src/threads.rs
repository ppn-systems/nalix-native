//! Who may wait for whom between the client and the interpreter.
//!
//! A filter written in Python runs on the thread that reads the connection, under a lock of the client, and waits for the
//! GIL there. So nothing may ask for a lock of the client while it holds the GIL, drops and getters included.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use pyo3::exceptions::PyRuntimeError;
use pyo3::ffi;
use pyo3::prelude::*;
use pyo3::types::PyTuple;

/// Waits are cut into pieces of this length, so that Ctrl+C works while nothing arrives.
pub const SLICE: Duration = Duration::from_millis(100);

/// Set when the interpreter begins to exit.
static EXITING: AtomicBool = AtomicBool::new(false);

thread_local! {
    static IN_FILTER: Cell<bool> = const { Cell::new(false) };
}

#[pyfunction]
fn exiting() {
    EXITING.store(true, Ordering::SeqCst);
}

pub fn watch_exit(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.py().import("atexit")?.call_method1("register", (wrap_pyfunction!(exiting, m)?,)).map(drop)
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Calls into Python from a thread of the client. None once the interpreter exits: it stops the threads that still come.
pub fn attach<R>(call: impl FnOnce(Python<'_>) -> R) -> Option<R> {
    if EXITING.load(Ordering::SeqCst) {
        return None;
    }
    Python::try_attach(call)
}

/// Calls a function written in Python. Before 3.14 an interpreter that exits ends the threads that still run Python by
/// unwinding their stack. That must not get as far as the frames of Rust, whose destructors expect the GIL and whose
/// `catch_unwind` aborts the process. So such a thread stays here for the little time that is left.
pub fn call<'py, A>(function: &Bound<'py, PyAny>, arguments: A) -> PyResult<Bound<'py, PyAny>>
where
    A: IntoPyObject<'py, Target = PyTuple, Output = Bound<'py, PyTuple>, Error: Into<PyErr>>,
{
    struct Stay;

    impl Drop for Stay {
        fn drop(&mut self) {
            loop {
                std::thread::park();
            }
        }
    }

    type Call = unsafe extern "C-unwind" fn(*mut ffi::PyObject, *mut ffi::PyObject) -> *mut ffi::PyObject;
    let arguments = arguments.into_pyobject(function.py()).map_err(Into::into)?;
    let stay = Stay;
    // Hidden from the optimizer, which would find out that PyO3 declares the function as one that does not unwind.
    let function_pointer = std::hint::black_box(ffi::PyObject_CallObject as *const ());
    // SAFETY: the types differ in what the compiler may assume about unwinding only. Both pointers are valid, the GIL is
    // held, and the result is a new reference or null with an exception set.
    let result = unsafe {
        let call: Call = std::mem::transmute(function_pointer);
        call(function.as_ptr(), arguments.as_ptr())
    };
    std::mem::forget(stay);
    unsafe { Bound::from_owned_ptr_or_err(function.py(), result) }
}

/// Runs a filter under the lock of the client. A session that it uses refuses, see [`Held::get`].
pub fn in_filter<R>(call: impl FnOnce() -> R) -> R {
    let before = IN_FILTER.replace(true);
    let result = call();
    IN_FILTER.set(before);
    result
}

/// Something of the client that a Python object holds.
pub struct Held<T: Send> {
    /// Only empty while it is dropped.
    value: Option<T>,
    process: u32,
}

impl<T: Send> Held<T> {
    pub fn new(value: T) -> Self {
        Self { value: Some(value), process: std::process::id() }
    }

    /// For use with the client. Fails where that would wait for ever.
    pub fn get(&self) -> PyResult<&T> {
        if IN_FILTER.get() {
            return Err(PyRuntimeError::new_err("A filter cannot use a session: the connection waits for the filter"));
        }
        if self.is_inherited() {
            return Err(PyRuntimeError::new_err(
                "The session belongs to the parent process: make another after fork()",
            ));
        }
        Ok(self.peek())
    }

    /// For what takes no lock that a filter runs under.
    pub fn peek(&self) -> &T {
        self.value.as_ref().expect("only empty while it is dropped")
    }

    /// Whether this is a copy that fork() made. The threads of the client are not there.
    pub fn is_inherited(&self) -> bool {
        self.process != std::process::id()
    }
}

impl<T: Send> Drop for Held<T> {
    fn drop(&mut self) {
        let mut value = self.value.take();
        // A thread that is no more, because of fork() or the end of the interpreter, may have held a lock this needs.
        if self.is_inherited() || EXITING.load(Ordering::SeqCst) {
            return std::mem::forget(value);
        }
        if Python::try_attach(|py| py.detach(|| drop(value.take()))).is_none() {
            drop(value);
        }
    }
}

/// Runs a call that may wait for long. Python handles signals on its main thread only, so that one hands the call to
/// another thread and keeps looking. After Ctrl+C the call goes on, but nobody waits for it.
pub fn wait<T: Send + 'static>(py: Python<'_>, work: impl FnOnce() -> T + Send + 'static) -> PyResult<T> {
    let threading = py.import("threading")?;
    let main = call(&threading.getattr("main_thread")?, ())?.getattr("ident")?;
    if !main.eq(threading.call_method0("get_ident")?)? {
        return Ok(py.detach(work));
    }
    let (sender, mut result) = sync_channel(1);
    std::thread::Builder::new().name("nalix-call".to_owned()).spawn(move || {
        let _ = sender.send(work());
    })?;
    loop {
        let waiting = &mut result;
        match py.detach(move || waiting.recv_timeout(SLICE)) {
            Ok(result) => return Ok(result),
            Err(RecvTimeoutError::Timeout) => py.check_signals()?,
            Err(RecvTimeoutError::Disconnected) => return Err(PyRuntimeError::new_err("The call panicked")),
        }
    }
}
