//! The Python module `nalix._nalix`: the Rust client with Python types around it. It translates and decides nothing.
//! The package in `python/nalix` adds the enums, the error type and `asyncio`.

mod convert;
mod packet;
mod session;
mod stream;
mod threads;

use pyo3::prelude::*;

#[pymodule]
fn _nalix(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<packet::PyPacket>()?;
    m.add_class::<session::PySession>()?;
    m.add_class::<session::PySessionState>()?;
    m.add_class::<session::PySubscription>()?;
    m.add_class::<stream::PyPacketStream>()?;
    m.add_class::<stream::PyPacketChannel>()?;
    threads::watch_exit(m)?;
    m.add("NALIX_TARGET_VERSION", nalix::NALIX_TARGET_VERSION)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))
}
