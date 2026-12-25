use nalix::Packet;
use pyo3::prelude::*;
use pyo3::types::PyBytes;

use crate::convert::error;

/// A raw frame: an opcode and a payload. Immutable.
#[pyclass(name = "Packet", module = "nalix", frozen, eq, from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyPacket(pub Packet);

#[pymethods]
impl PyPacket {
    #[new]
    #[pyo3(signature = (opcode, payload = Vec::new(), *, priority = 0, flags = 0, sequence_id = 0))]
    fn new(opcode: u16, payload: Vec<u8>, priority: u8, flags: u8, sequence_id: u16) -> Self {
        let packet = Packet::new(opcode, payload);
        Self(packet.with_priority(priority).with_flags(flags).with_sequence_id(sequence_id))
    }

    /// Reads a whole frame, header included.
    #[staticmethod]
    fn decode(data: &[u8]) -> PyResult<Self> {
        Packet::decode(data).map(Self).map_err(error)
    }

    /// The frame with its header, before compression and encryption.
    fn encode<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, &self.0.encode())
    }

    #[getter]
    fn opcode(&self) -> u16 {
        self.0.opcode()
    }

    #[getter]
    fn payload<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, &self.0.payload)
    }

    #[getter]
    fn priority(&self) -> u8 {
        self.0.header.priority
    }

    #[getter]
    fn flags(&self) -> u8 {
        self.0.header.flags
    }

    #[getter]
    fn sequence_id(&self) -> u16 {
        self.0.header.sequence_id
    }

    fn __repr__(&self) -> String {
        let (size, id) = (self.0.payload.len(), self.0.header.sequence_id);
        format!("Packet(opcode={:#06x}, sequence_id={id}, {size} bytes)", self.0.opcode())
    }
}
