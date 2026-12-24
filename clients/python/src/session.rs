use std::sync::{Arc, Mutex};

use nalix::{
    CipherSuiteType, CollectOptions, ControlType, NalixError, Packet, ProtocolReason, RequestOptions, Session,
    SessionOptions, SessionState, StatusCode, StreamOptions, StreamPart, Subscription,
};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyTuple};
use pyo3::{PyTraverseError, PyVisit};

use crate::convert::{error, is_last, new, optional_seconds, seconds, to_packet, to_python, Source};
use crate::stream::{PyPacketChannel, PyPacketStream};
use crate::threads::{attach, call, in_filter, lock, wait, Held};

/// A session. Calls block without holding the GIL, so any thread may use it at any time.
#[pyclass(name = "Session", module = "nalix", frozen)]
pub struct PySession(Held<Client>);

struct Client {
    session: Session,
    callbacks: Arc<Callbacks>,
}

type HeaderAndStreams<'py> = (Bound<'py, PyAny>, Vec<Vec<Bound<'py, PyAny>>>);

/// A Python function that the client calls. Empty once it is removed.
type Callback = Arc<Mutex<Option<Py<PyAny>>>>;

/// The Python functions a session holds, here so that the garbage collector finds them. They often lead back to it.
#[derive(Default)]
struct Callbacks {
    hooks: Mutex<Vec<Callback>>,
    subscriptions: Mutex<Vec<Arc<Slot>>>,
}

/// Shared by the session, which removes its callbacks when it is closed, and the handle that Python holds.
struct Slot {
    subscription: Mutex<Option<Subscription>>,
    callback: Callback,
}

impl Slot {
    /// Each lock is free again before the next one is asked for: others look at slots with the GIL.
    fn unsubscribe(&self) {
        let subscription = lock(&self.subscription).take();
        drop(subscription);
        let callback = lock(&self.callback).take();
        drop(callback);
    }
}

impl Callbacks {
    fn hook(&self, callback: Option<Py<PyAny>>) -> Option<Callback> {
        let callback = Arc::new(Mutex::new(Some(callback?)));
        lock(&self.hooks).push(callback.clone());
        Some(callback)
    }

    fn unsubscribe(&self) {
        let slots = std::mem::take(&mut *lock(&self.subscriptions));
        slots.iter().for_each(|slot| slot.unsubscribe());
    }
}

impl Drop for Callbacks {
    fn drop(&mut self) {
        self.unsubscribe();
    }
}

fn get(callback: &Callback, py: Python<'_>) -> Option<Py<PyAny>> {
    lock(callback).as_ref().map(|callback| callback.clone_ref(py))
}

/// Runs a callback on a thread of the client. An exception goes to `sys.unraisablehook`, there is no caller to tell.
fn notify(callback: &Callback, once: bool, arguments: impl FnOnce(Python<'_>) -> PyResult<Bound<'_, PyTuple>>) {
    attach(|py| {
        let callback = if once { lock(callback).take() } else { get(callback, py) };
        let Some(callback) = callback.map(|callback| callback.into_bound(py)) else { return };
        if let Err(e) = arguments(py).and_then(|arguments| call(&callback, arguments)) {
            e.write_unraisable(py, Some(&callback));
        }
    });
}

/// Calls a filter written in Python. When it raises, the wait ends and the exception goes to the caller.
fn filter(raised: &Mutex<Option<PyErr>>, test: impl FnOnce(Python<'_>) -> PyResult<bool>) -> bool {
    attach(|py| {
        test(py).unwrap_or_else(|e| {
            lock(raised).get_or_insert(e);
            true
        })
    })
    .unwrap_or(true) // the interpreter exits
}

fn raise(raised: &Mutex<Option<PyErr>>) -> PyResult<()> {
    lock(raised).take().map_or(Ok(()), Err)
}

/// Whether `item` only ends its stream. Counterpart of IPacketStreamTerminator.
fn is_terminator(item: &Bound<'_, PyAny>) -> PyResult<bool> {
    match item.getattr_opt("is_terminator")? {
        Some(mark) => Ok(mark.is_truthy()? && item.getattr("is_end_of_stream")?.is_truthy()?),
        None => Ok(false),
    }
}

impl PySession {
    /// Runs a call into the client that does not wait.
    fn run<T: Send>(&self, py: Python<'_>, call: impl FnOnce(&Session) -> nalix::Result<T> + Send) -> PyResult<T> {
        let client = self.0.get()?;
        py.detach(|| call(&client.session)).map_err(error)
    }

    /// Runs one that waits for the server.
    fn wait<T: Send + 'static>(
        &self,
        py: Python<'_>,
        call: impl FnOnce(&Session) -> nalix::Result<T> + Send + 'static,
    ) -> PyResult<T> {
        let session = self.0.get()?.session.clone();
        wait(py, move || call(&session))?.map_err(error)
    }

    fn subscribe(
        &self,
        py: Python<'_>,
        callback: Py<PyAny>,
        start: impl FnOnce(&Session, Callback) -> Subscription + Send,
    ) -> PyResult<PySubscription> {
        let callback = Arc::new(Mutex::new(Some(callback)));
        let subscription = self.run(py, |s| Ok(start(s, callback.clone())))?;
        let slot = Arc::new(Slot { subscription: Mutex::new(Some(subscription)), callback });
        let mut slots = lock(&self.0.peek().callbacks.subscriptions);
        let (used, spent): (Vec<_>, Vec<_>) = slots.drain(..).partition(|slot| lock(&slot.callback).is_some());
        *slots = used;
        slots.push(slot.clone());
        drop(slots);
        py.detach(|| drop(spent));
        Ok(PySubscription(Held::new(slot)))
    }

    fn subscribe_to_packets(
        &self,
        py: Python<'_>,
        source: &Bound<'_, PyAny>,
        callback: Py<PyAny>,
        once: bool,
    ) -> PyResult<PySubscription> {
        let source = Source::from_python(Some(source))?;
        self.subscribe(py, callback, |s, callback| {
            s.on_packet(move |packet| {
                if source.opcode().is_none_or(|opcode| opcode == packet.opcode()) {
                    notify(&callback, once, |py| (source.read(py, packet.clone())?,).into_pyobject(py));
                }
            })
        })
    }

    /// A hook of the options as one that calls Python with a session.
    fn hook(callback: Option<Py<PyAny>>, callbacks: &Arc<Callbacks>) -> Option<nalix::sdk::options::ReconnectHook> {
        let callback = callbacks.hook(callback)?;
        let callbacks = Arc::downgrade(callbacks);
        Some(Arc::new(move |session: &Session| {
            let failed = |text: String| NalixError::new(StatusCode::Aborted, text);
            let Some(callbacks) = callbacks.upgrade() else {
                return Err(failed("The session is gone".to_owned()));
            };
            let session = Self(Held::new(Client { session: session.clone(), callbacks }));
            let result = attach(|py| {
                let Some(callback) = get(&callback, py) else {
                    return Err(failed("The session is gone".to_owned()));
                };
                call(callback.bind(py), (session,)).map(drop).map_err(|e| {
                    let text = format!("The reconnect hook raised {e}");
                    e.write_unraisable(py, Some(callback.bind(py)));
                    failed(text)
                })
            });
            result.unwrap_or_else(|| Err(failed("The interpreter is shutting down".to_owned())))
        }) as _)
    }
}

#[pymethods]
impl PySession {
    #[new]
    #[pyo3(signature = (
        url, *, state = None, server_public_key = None, allow_tofu = true, on_server_key_trusted = None,
        connect_timeout = 30.0, request_timeout = 5.0, max_message_size = 1024 * 1024, subprotocol = Some("nalix.v1".to_owned()),
        extra_root_certificates = Vec::new(), compression_threshold = Some(512), resume_enabled = true, resume_timeout = 3.0,
        resume_fallback_to_handshake = true, auto_reconnect = false, reconnect_interval = 0.5, max_reconnect_delay = 30.0,
        max_reconnect_attempts = 0, on_resumed = None, on_reauthenticate = None, keep_alive_interval = None,
        keep_alive_timeout = 5.0, keep_alive_miss_threshold = 3,
    ))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        py: Python<'_>,
        url: String,
        state: Option<PySessionState>,
        server_public_key: Option<[u8; 32]>,
        allow_tofu: bool,
        on_server_key_trusted: Option<Py<PyAny>>,
        connect_timeout: f64,
        request_timeout: f64,
        max_message_size: usize,
        subprotocol: Option<String>,
        extra_root_certificates: Vec<Vec<u8>>,
        compression_threshold: Option<usize>,
        resume_enabled: bool,
        resume_timeout: f64,
        resume_fallback_to_handshake: bool,
        auto_reconnect: bool,
        reconnect_interval: f64,
        max_reconnect_delay: f64,
        max_reconnect_attempts: u32,
        on_resumed: Option<Py<PyAny>>,
        on_reauthenticate: Option<Py<PyAny>>,
        keep_alive_interval: Option<f64>,
        keep_alive_timeout: f64,
        keep_alive_miss_threshold: u32,
    ) -> PyResult<Self> {
        let callbacks = Arc::<Callbacks>::default();
        let options = SessionOptions {
            url,
            server_public_key,
            allow_tofu,
            on_server_key_trusted: callbacks.hook(on_server_key_trusted).map(|callback| {
                Arc::new(move |key: &[u8; 32]| {
                    notify(&callback, false, |py| (PyBytes::new(py, key),).into_pyobject(py))
                }) as _
            }),
            connect_timeout: seconds(connect_timeout)?,
            request_timeout: seconds(request_timeout)?,
            max_message_size,
            subprotocol,
            extra_root_certificates,
            compression_threshold,
            resume_enabled,
            resume_timeout: seconds(resume_timeout)?,
            resume_fallback_to_handshake,
            auto_reconnect,
            reconnect_interval: seconds(reconnect_interval)?,
            max_reconnect_delay: seconds(max_reconnect_delay)?,
            max_reconnect_attempts,
            on_resumed: Self::hook(on_resumed, &callbacks),
            on_reauthenticate: Self::hook(on_reauthenticate, &callbacks),
            keep_alive_interval: optional_seconds(keep_alive_interval)?.filter(|interval| !interval.is_zero()),
            keep_alive_timeout: seconds(keep_alive_timeout)?,
            keep_alive_miss_threshold,
        };
        let state = state.map(|s| s.0).unwrap_or_default();
        let session = py.detach(|| Session::with_state(options, state)).map_err(error)?;
        Ok(Self(Held::new(Client { session, callbacks })))
    }

    // ---- Connection ----

    fn connect(&self, py: Python<'_>) -> PyResult<()> {
        self.wait(py, Session::connect)
    }

    fn connect_with_resume<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let outcome = self.wait(py, Session::connect_with_resume)?;
        let reason = new(py, "ProtocolReason", (outcome.reason.0,))?;
        new(py, "ConnectOutcome", (outcome.resumed, reason))
    }

    fn handshake<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let result = self.wait(py, Session::handshake)?;
        let key = PyBytes::new(py, &result.server_public_key);
        new(py, "HandshakeResult", (result.session_token, key))
    }

    fn resume<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let reason = self.wait(py, Session::resume)?;
        new(py, "ProtocolReason", (reason.0,))
    }

    #[pyo3(signature = (timeout = None))]
    fn wait_until_ready(&self, py: Python<'_>, timeout: Option<f64>) -> PyResult<()> {
        let timeout = optional_seconds(timeout)?;
        self.wait(py, move |s| s.wait_until_ready(timeout))
    }

    fn disconnect(&self, py: Python<'_>) -> PyResult<()> {
        let client = self.0.get()?;
        py.detach(|| client.session.disconnect());
        Ok(())
    }

    #[pyo3(signature = (reason = 0))]
    fn disconnect_gracefully(&self, py: Python<'_>, reason: u16) -> PyResult<()> {
        let client = self.0.get()?;
        py.detach(|| client.session.disconnect_gracefully(ProtocolReason(reason)));
        Ok(())
    }

    /// Disconnects and removes all callbacks. After fork() the child has nothing to close: `with` ends there as well.
    fn close(&self, py: Python<'_>) -> PyResult<()> {
        if self.0.is_inherited() {
            return Ok(());
        }
        self.disconnect(py)?;
        py.detach(|| self.0.peek().callbacks.unsubscribe());
        Ok(())
    }

    fn __enter__<'py>(this: &Bound<'py, Self>) -> PyResult<Bound<'py, Self>> {
        let py = this.py();
        if !this.get().is_connected(py)? {
            this.get().connect_with_resume(py).inspect_err(|_| _ = this.get().close(py))?;
        }
        Ok(this.clone())
    }

    #[pyo3(signature = (*_exception))]
    fn __exit__(&self, py: Python<'_>, _exception: &Bound<'_, PyTuple>) -> PyResult<()> {
        self.close(py)
    }

    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        let callbacks = &self.0.peek().callbacks;
        // The session that a hook was given has the same callbacks. They must be counted once.
        if Arc::strong_count(callbacks) > 1 {
            return Ok(());
        }
        // Not visiting one that is locked, and so in use, keeps it alive.
        let visit_one = |callback: &Callback| match callback.try_lock() {
            Ok(callback) => visit.call(&*callback),
            Err(_) => Ok(()),
        };
        if let Ok(hooks) = callbacks.hooks.try_lock() {
            hooks.iter().try_for_each(visit_one)?;
        }
        if let Ok(slots) = callbacks.subscriptions.try_lock() {
            slots.iter().try_for_each(|slot| visit_one(&slot.callback))?;
        }
        Ok(())
    }

    /// Lets go of the callbacks; the client goes when this object does.
    fn __clear__(&self) {
        let callbacks = &self.0.peek().callbacks;
        let mut all = std::mem::take(&mut *lock(&callbacks.hooks));
        all.extend(lock(&callbacks.subscriptions).iter().map(|slot| slot.callback.clone()));
        for callback in all {
            let callback = lock(&callback).take();
            drop(callback); // not under the lock: it may run destructors
        }
    }

    #[getter]
    fn is_connected(&self, py: Python<'_>) -> PyResult<bool> {
        self.run(py, |s| Ok(s.is_connected()))
    }

    #[getter]
    fn connectivity<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        connectivity(py, self.run(py, |s| Ok(s.connectivity()))?)
    }

    #[getter]
    fn state(&self, py: Python<'_>) -> PyResult<PySessionState> {
        self.run(py, |s| Ok(PySessionState(s.state())))
    }

    // ---- Packets ----

    #[pyo3(signature = (message, *, encrypt = None))]
    fn send(&self, py: Python<'_>, message: &Bound<'_, PyAny>, encrypt: Option<bool>) -> PyResult<u16> {
        let packet = to_packet(message)?;
        self.run(py, |s| match encrypt {
            None => s.send(&packet),
            Some(encrypt) => s.send_with(&packet, encrypt),
        })
    }

    #[pyo3(signature = (control_type, reason = 0))]
    fn send_control(&self, py: Python<'_>, control_type: u8, reason: u16) -> PyResult<u16> {
        self.run(py, |s| s.send_control(ControlType(control_type), ProtocolReason(reason)))
    }

    #[pyo3(signature = (
        message, reply = None, *, matches = None, timeout = None, retry_count = 0, retry_delay = 0.0,
        retry_on_rejection = false, max_retry_after = 30.0, deadline = None, encrypt = None,
    ))]
    #[allow(clippy::too_many_arguments)]
    fn request<'py>(
        &self,
        py: Python<'py>,
        message: &Bound<'py, PyAny>,
        reply: Option<&Bound<'py, PyAny>>,
        matches: Option<Py<PyAny>>,
        timeout: Option<f64>,
        retry_count: u32,
        retry_delay: f64,
        retry_on_rejection: bool,
        max_retry_after: f64,
        deadline: Option<f64>,
        encrypt: Option<bool>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let source = Source::from_python(reply)?;
        let packet = to_packet(message)?;
        let options = RequestOptions {
            timeout: optional_seconds(timeout)?,
            retry_count,
            retry_delay: seconds(retry_delay)?,
            retry_on_rejection,
            max_retry_after: seconds(max_retry_after)?,
            deadline: optional_seconds(deadline)?,
            encrypt,
        };
        let answer = match matches {
            Some(matches) => {
                let raised = Arc::default();
                let test = accepts(source.clone_ref(py), matches, Arc::clone(&raised));
                let answer = self.wait(py, move |s| s.request_matching(&packet, &options, test));
                raise(&raised)?;
                answer?
            }
            None => {
                let opcode = source.opcode();
                self.wait(py, move |s| match opcode {
                    Some(opcode) => s.request_opcode(&packet, opcode, &options),
                    None => s.request_with(&packet, &options),
                })?
            }
        };
        source.read(py, answer)
    }

    #[pyo3(signature = (message, items, *, is_end = None, inactivity_timeout = None, encrypt = None))]
    fn stream(
        &self,
        py: Python<'_>,
        message: &Bound<'_, PyAny>,
        items: &Bound<'_, PyAny>,
        is_end: Option<Py<PyAny>>,
        inactivity_timeout: Option<f64>,
        encrypt: Option<bool>,
    ) -> PyResult<PyPacketStream> {
        let source = Source::from_python(Some(items))?;
        let packet = to_packet(message)?;
        let options = StreamOptions { encrypt, inactivity_timeout: None };
        // The end is found where the items are decoded, on the thread that reads them.
        let (opcode, inactivity_timeout) = (source.opcode(), optional_seconds(inactivity_timeout)?);
        let packets = self.wait(py, move |s| s.stream_opcode(&packet, opcode, &options, |_| false))?;
        Ok(PyPacketStream::new(packets, source, is_end, inactivity_timeout))
    }

    #[pyo3(signature = (message, items, *, is_end = None, timeout = Some(9.0), max_attempts = 2, encrypt = None))]
    #[allow(clippy::too_many_arguments)]
    fn collect<'py>(
        &self,
        py: Python<'py>,
        message: &Bound<'py, PyAny>,
        items: &Bound<'py, PyAny>,
        is_end: Option<Py<PyAny>>,
        timeout: Option<f64>,
        max_attempts: u32,
        encrypt: Option<bool>,
    ) -> PyResult<Vec<Bound<'py, PyAny>>> {
        let source = Source::from_python(Some(items))?;
        let opcode = source.opcode();
        let packet = to_packet(message)?;
        let options = CollectOptions { encrypt, timeout: optional_seconds(timeout)?, max_attempts };

        let raised = Arc::default();
        let read: Arc<Mutex<(u16, Vec<Py<PyAny>>)>> = Arc::default();
        let is_last_packet = {
            let (raised, read) = (Arc::clone(&raised), read.clone());
            move |packet: &Packet| {
                filter(&raised, |py| {
                    let item = source.read(py, packet.clone())?;
                    let mut read = lock(&read);
                    // Every attempt has a sequence id of its own; what an earlier one received does not count.
                    if read.0 != packet.header.sequence_id {
                        *read = (packet.header.sequence_id, Vec::new());
                    }
                    read.1.push(item.clone().unbind());
                    drop(read);
                    is_last(&item, is_end.as_ref())
                })
            }
        };
        let result = self.wait(py, move |s| s.collect_opcode(&packet, opcode, &options, is_last_packet));
        raise(&raised)?;
        result?;

        let items = std::mem::take(&mut lock(&read).1);
        let mut items: Vec<_> = items.into_iter().map(|item| item.into_bound(py)).collect();
        if items.last().map(is_terminator).transpose()? == Some(true) {
            items.pop();
        }
        Ok(items)
    }

    #[pyo3(signature = (message, header, *items, timeout = 5.0))]
    fn request_with_streams<'py>(
        &self,
        py: Python<'py>,
        message: &Bound<'py, PyAny>,
        header: &Bound<'py, PyAny>,
        items: Vec<Bound<'py, PyAny>>,
        timeout: f64,
    ) -> PyResult<HeaderAndStreams<'py>> {
        let typed = |source: &Bound<'py, PyAny>| match Source::from_python(Some(source))? {
            Source::Typed(opcode, class) if opcode != 0 => Ok((opcode, Source::Typed(opcode, class))),
            _ => Err(pyo3::exceptions::PyTypeError::new_err("Expected a packet class with an opcode")),
        };
        let packet = to_packet(message)?;
        let (header_opcode, header) = typed(header)?;
        let sources = Arc::new(items.iter().map(typed).collect::<PyResult<Vec<_>>>()?);
        let timeout = seconds(timeout)?;

        let raised = Arc::default();
        let result = {
            let (raised, sources) = (Arc::clone(&raised), sources.clone());
            self.wait(py, move |s| {
                let tests: Vec<_> = sources
                    .iter()
                    .map(|(_, source)| |p: &Packet| filter(&raised, |py| is_last(&source.read(py, p.clone())?, None)))
                    .collect();
                let parts: Vec<_> = sources
                    .iter()
                    .zip(&tests)
                    .map(|((opcode, _), test)| StreamPart { opcode: *opcode, is_end: test })
                    .collect();
                s.request_with_streams(&packet, header_opcode, &parts, timeout)
            })
        };
        raise(&raised)?;
        let (first, streams) = result?;

        let mut read = Vec::new();
        for ((_, source), packets) in sources.iter().zip(streams) {
            let mut items = packets.into_iter().map(|p| source.read(py, p)).collect::<PyResult<Vec<_>>>()?;
            if items.last().map(is_terminator).transpose()? == Some(true) {
                items.pop();
            }
            read.push(items);
        }
        Ok((header.read(py, first)?, read))
    }

    #[pyo3(signature = (source, matches = None, *, timeout))]
    fn wait_for<'py>(
        &self,
        py: Python<'py>,
        source: &Bound<'py, PyAny>,
        matches: Option<Bound<'py, PyAny>>,
        timeout: f64,
    ) -> PyResult<Bound<'py, PyAny>> {
        let channel = self.channel(py, source, None)?;
        self._wait_for(py, &channel, matches.as_ref(), timeout)
    }

    /// `wait_for` on a channel that nobody else reads. `nalix.aio` cancels it to end the wait.
    fn _wait_for<'py>(
        &self,
        py: Python<'py>,
        channel: &PyPacketChannel,
        matches: Option<&Bound<'py, PyAny>>,
        timeout: f64,
    ) -> PyResult<Bound<'py, PyAny>> {
        let timeout = seconds(timeout)?;
        if !self.is_connected(py)? {
            return Err(error(NalixError::new(StatusCode::Unavailable, "The session is not connected")));
        }
        channel.wait_for(py, matches, Some(timeout))
    }

    #[pyo3(signature = (source, capacity = None))]
    fn channel(&self, py: Python<'_>, source: &Bound<'_, PyAny>, capacity: Option<usize>) -> PyResult<PyPacketChannel> {
        let source = Source::from_python(Some(source))?;
        let packets = self.run(py, |s| {
            Ok(match source.opcode() {
                Some(opcode) => s.channel_opcode(opcode, capacity),
                None => s.channel(capacity),
            })
        })?;
        Ok(PyPacketChannel::new(packets, source))
    }

    // ---- Protocol ----

    #[pyo3(signature = (timeout = 5.0))]
    fn ping(&self, py: Python<'_>, timeout: f64) -> PyResult<f64> {
        let timeout = seconds(timeout)?;
        self.wait(py, move |s| s.ping(timeout)).map(|t| t.as_secs_f64())
    }

    #[pyo3(signature = (timeout = 5.0))]
    fn sync_time<'py>(&self, py: Python<'py>, timeout: f64) -> PyResult<Bound<'py, PyAny>> {
        let timeout = seconds(timeout)?;
        let result = self.wait(py, move |s| s.sync_time(timeout))?;
        let arguments = (result.round_trip.as_secs_f64(), result.offset_ms / 1000.0);
        new(py, "TimeSyncResult", arguments)
    }

    #[pyo3(signature = (timeout = 5.0))]
    fn rekey(&self, py: Python<'_>, timeout: f64) -> PyResult<()> {
        let timeout = seconds(timeout)?;
        self.wait(py, move |s| s.rekey(timeout))
    }

    #[pyo3(signature = (suite, timeout = 5.0))]
    fn update_cipher(&self, py: Python<'_>, suite: u8, timeout: f64) -> PyResult<()> {
        let timeout = seconds(timeout)?;
        self.wait(py, move |s| s.update_cipher(CipherSuiteType(suite), timeout))
    }

    // ---- Events ----

    fn on(&self, py: Python<'_>, source: &Bound<'_, PyAny>, callback: Py<PyAny>) -> PyResult<PySubscription> {
        self.subscribe_to_packets(py, source, callback, false)
    }

    fn once(&self, py: Python<'_>, source: &Bound<'_, PyAny>, callback: Py<PyAny>) -> PyResult<PySubscription> {
        self.subscribe_to_packets(py, source, callback, true)
    }

    fn on_disconnected(&self, py: Python<'_>, callback: Py<PyAny>) -> PyResult<PySubscription> {
        self.subscribe(py, callback, |s, callback| {
            s.on_disconnected(move |e| notify(&callback, false, |py| (to_python(py, e)?,).into_pyobject(py)))
        })
    }

    fn on_error(&self, py: Python<'_>, callback: Py<PyAny>) -> PyResult<PySubscription> {
        self.subscribe(py, callback, |s, callback| {
            s.on_error(move |e| notify(&callback, false, |py| (to_python(py, e)?,).into_pyobject(py)))
        })
    }

    fn on_state_change(&self, py: Python<'_>, callback: Py<PyAny>) -> PyResult<PySubscription> {
        self.subscribe(py, callback, |s, callback| {
            s.on_state_change(move |state| notify(&callback, false, |py| (connectivity(py, state)?,).into_pyobject(py)))
        })
    }

    fn on_ready(&self, py: Python<'_>, callback: Py<PyAny>) -> PyResult<PySubscription> {
        self.subscribe(py, callback, |s, callback| {
            s.on_ready(move || notify(&callback, false, |py| Ok(PyTuple::empty(py))))
        })
    }
}

/// A filter of decoded messages as one of packets. Like the other clients, it skips what the class cannot decode.
fn accepts(
    source: Source,
    matches: Py<PyAny>,
    raised: Arc<Mutex<Option<PyErr>>>,
) -> impl Fn(&Packet) -> bool + Send + Sync + 'static {
    move |packet| {
        source.opcode().is_none_or(|opcode| opcode == packet.opcode())
            && in_filter(|| {
                filter(&raised, |py| match source.read(py, packet.clone()) {
                    Ok(message) => call(matches.bind(py), (message,))?.is_truthy(),
                    Err(_) => Ok(false),
                })
            })
    }
}

fn connectivity(py: Python<'_>, state: nalix::ConnectivityState) -> PyResult<Bound<'_, PyAny>> {
    new(py, "ConnectivityState", (state as i32,))
}

/// The keys of a session, to continue it from another `Session` later.
#[pyclass(name = "SessionState", module = "nalix", frozen, from_py_object)]
#[derive(Clone)]
pub struct PySessionState(SessionState);

#[pymethods]
impl PySessionState {
    #[getter]
    fn is_encrypted(&self) -> bool {
        self.0.is_encrypted()
    }

    #[getter]
    fn can_resume(&self) -> bool {
        self.0.can_resume()
    }

    #[getter]
    fn session_token(&self) -> u64 {
        self.0.session_token()
    }

    #[getter]
    fn suite<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        new(py, "CipherSuite", (self.0.suite().0,))
    }

    #[getter]
    fn trusted_server_key<'py>(&self, py: Python<'py>) -> Option<Bound<'py, PyBytes>> {
        self.0.trusted_server_key().map(|key| PyBytes::new(py, key))
    }
}

/// A registered callback. It stays registered when this is thrown away.
#[pyclass(name = "Subscription", module = "nalix", frozen)]
pub struct PySubscription(Held<Arc<Slot>>);

#[pymethods]
impl PySubscription {
    fn unsubscribe(&self, py: Python<'_>) {
        if !self.0.is_inherited() {
            py.detach(|| self.0.peek().unsubscribe());
        }
    }
}
