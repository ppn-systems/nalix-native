use std::sync::Mutex;
use std::time::{Duration, Instant};

use nalix::{CancelHandle, NalixError, Packet, PacketChannel, PacketStream, StatusCode};
use pyo3::exceptions::PyException;
use pyo3::prelude::*;
use pyo3::types::PyType;
use pyo3::{PyTraverseError, PyVisit};

use crate::convert::{error, is_last, optional_seconds, Source};
use crate::threads::{call, lock, Held, SLICE};

/// The replies to one request. One thread reads while others may cancel.
#[pyclass(name = "PacketStream", module = "nalix", frozen)]
pub struct PyPacketStream {
    /// None once the last item was read or the stream failed.
    packets: Held<Mutex<Option<PacketStream<Packet>>>>,
    cancel: CancelHandle,
    source: Source,
    is_end: Option<Py<PyAny>>,
    inactivity_timeout: Option<Duration>,
}

impl PyPacketStream {
    pub fn new(
        packets: PacketStream<Packet>,
        source: Source,
        is_end: Option<Py<PyAny>>,
        inactivity_timeout: Option<Duration>,
    ) -> Self {
        let cancel = packets.cancel_handle();
        Self { packets: Held::new(Mutex::new(Some(packets))), cancel, source, is_end, inactivity_timeout }
    }

    fn end(&self, py: Python<'_>) -> PyResult<()> {
        let packets = self.packets.get()?;
        py.detach(|| drop(lock(packets).take()));
        Ok(())
    }

    /// None at the end.
    fn receive(&self, py: Python<'_>) -> PyResult<Option<Packet>> {
        let packets = self.packets.get()?;
        let deadline = self.inactivity_timeout.and_then(|t| Instant::now().checked_add(t));
        poll(py, deadline, |wait| lock(packets).as_mut().map_or(Ok(None), |packets| packets.next_timeout(wait)))
    }
}

/// Repeats `receive` in slices up to `deadline`, looking at signals in between.
fn poll<T: Send>(
    py: Python<'_>,
    deadline: Option<Instant>,
    receive: impl Fn(Duration) -> nalix::Result<T> + Send + Sync,
) -> PyResult<T> {
    loop {
        let left = deadline.map(|d| d.saturating_duration_since(Instant::now()));
        match py.detach(|| receive(left.map_or(SLICE, |left| left.min(SLICE)))) {
            Err(e) if is_quiet(&e) && left.is_none_or(|left| left > SLICE) => py.check_signals()?,
            result => return result.map_err(error),
        }
    }
}

/// Whether nothing arrived in time. Servers report timeouts as well, and a connection may end with one.
fn is_quiet(e: &NalixError) -> bool {
    e.code == StatusCode::DeadlineExceeded && e.details.advice.is_none() && e.details.reason.0 == 0
}

/// `PacketStream[Item]`, as the type stubs have it.
fn alias<'py>(class: &Bound<'py, PyType>, item: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    class.py().import("types")?.getattr("GenericAlias")?.call1((class, item))
}

#[pymethods]
impl PyPacketStream {
    fn __iter__(this: PyRef<'_, Self>) -> PyRef<'_, Self> {
        this
    }

    fn __next__<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        let item = self.receive(py).and_then(|packet| {
            let Some(packet) = packet else { return Ok(None) };
            let item = self.source.read(py, packet)?;
            if is_last(&item, self.is_end.as_ref())? {
                self.end(py)?;
            }
            Ok(Some(item))
        });
        if item.is_err() {
            let _ = self.end(py);
        }
        item
    }

    /// Ends the stream, from any thread: a waiting read fails with CANCELLED.
    fn cancel(&self, py: Python<'_>) {
        py.detach(|| self.cancel.cancel());
    }

    #[classmethod]
    fn __class_getitem__<'py>(class: &Bound<'py, PyType>, item: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        alias(class, item)
    }

    /// `is_end` may lead back here, and an unread stream keeps collecting packets.
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        visit.call(&self.is_end)
    }
}

/// Pushed packets, queued until they are read.
#[pyclass(name = "PacketChannel", module = "nalix", frozen)]
pub struct PyPacketChannel {
    packets: Held<PacketChannel<Packet>>,
    cancel: CancelHandle,
    source: Source,
}

impl PyPacketChannel {
    pub fn new(packets: PacketChannel<Packet>, source: Source) -> Self {
        let cancel = packets.cancel_handle();
        Self { packets: Held::new(packets), cancel, source }
    }

    /// The next packet that `matches` accepts. Like the other clients, it skips what the class cannot decode then.
    pub fn wait_for<'py>(
        &self,
        py: Python<'py>,
        matches: Option<&Bound<'py, PyAny>>,
        timeout: Option<Duration>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let packets = self.packets.get()?;
        let deadline = timeout.and_then(|t| Instant::now().checked_add(t));
        loop {
            let packet = poll(py, deadline, |wait| packets.receive(Some(wait)))?;
            let message = self.source.read(py, packet);
            let Some(matches) = matches else { return message };
            match message {
                Ok(message) if call(matches, (&message,))?.is_truthy()? => return Ok(message),
                Err(e) if !e.is_instance_of::<PyException>(py) => return Err(e),
                _ if deadline.is_some_and(|deadline| deadline <= Instant::now()) => {
                    return Err(error(NalixError::new(
                        StatusCode::DeadlineExceeded,
                        "No matching packet arrived in time",
                    )));
                }
                _ => {}
            }
        }
    }
}

#[pymethods]
impl PyPacketChannel {
    #[pyo3(signature = (timeout = None))]
    fn receive<'py>(&self, py: Python<'py>, timeout: Option<f64>) -> PyResult<Bound<'py, PyAny>> {
        self.wait_for(py, None, optional_seconds(timeout)?)
    }

    fn try_receive<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        let packets = self.packets.get()?;
        let packet = py.detach(|| packets.try_receive()).map_err(error)?;
        packet.map(|packet| self.source.read(py, packet)).transpose()
    }

    /// Ends the channel, from any thread.
    fn cancel(&self, py: Python<'_>) {
        py.detach(|| self.cancel.cancel());
    }

    fn __iter__(this: PyRef<'_, Self>) -> PyRef<'_, Self> {
        this
    }

    /// Goes on until the channel is cancelled, or the connection ends, which raises its reason.
    fn __next__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.receive(py, None)
    }

    #[classmethod]
    fn __class_getitem__<'py>(class: &Bound<'py, PyType>, item: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        alias(class, item)
    }
}
