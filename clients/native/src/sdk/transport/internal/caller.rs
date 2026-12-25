use std::ops::Deref;
use std::time::Duration;

use super::core::{disconnected, Core, Exchange, Turn};
use super::packet_routes::Route;
use crate::abstractions::networking::packets::Packet;
use crate::abstractions::status::Result;
use crate::sdk::transport::cancel_token::{self, Cancellation};
use crate::sdk::transport::CancelToken;

/// The core as one call uses it: everything the call waits for ends when its token is cancelled. The methods here stand
/// in for those of [`Core`] that wait.
#[derive(Clone, Copy)]
pub struct Caller<'a> {
    core: &'a Core,
    cancel: Option<&'a CancelToken>,
}

impl<'a> Caller<'a> {
    pub fn new(core: &'a Core, cancel: Option<&'a CancelToken>) -> Self {
        Self { core, cancel }
    }

    /// Fails when the call was cancelled.
    pub fn check(&self) -> Result<()> {
        cancel_token::check(self.cancel)
    }

    /// Lets a cancellation end `route`, for as long as the result lives.
    pub fn ends(&self, route: &Route) -> Option<Cancellation> {
        self.cancel.map(|token| {
            let handle = route.cancel_handle();
            token.on_cancel(move || handle.cancel())
        })
    }

    pub fn connect(&self, epoch: Option<u64>) -> Result<()> {
        self.core.connect(epoch, self.cancel)
    }

    pub fn reopen(&self, epoch: u64) -> Result<()> {
        self.core.reopen(epoch, self.cancel)
    }

    pub fn wait_until_ready(&self, timeout: Option<Duration>) -> Result<()> {
        self.core.wait_until_ready(timeout, self.cancel)
    }

    pub fn take_turn(&self, epoch: u64, timeout: Option<Duration>, reserve: bool) -> Result<Turn<'a>> {
        self.core.take_turn(epoch, timeout, reserve, self.cancel)
    }

    pub fn transmit(&self, packet: &Packet, encrypt: Option<bool>) -> Result<()> {
        self.core.transmit(packet, encrypt, self.cancel)
    }

    pub fn exchange(&self, packet: &Packet, options: Exchange) -> Result<Packet> {
        self.core.exchange(packet, options, self.cancel)
    }

    /// Sleeps for `duration`. Fails early when the session is disconnected since `epoch`.
    pub fn pause(&self, epoch: u64, duration: Duration) -> Result<()> {
        let same_epoch = self.core.signal().sleep_while_epoch(epoch, duration, self.cancel);
        self.check()?;
        same_epoch.then_some(()).ok_or_else(disconnected)
    }
}

/// A call that nobody can cancel.
impl<'a> From<&'a Core> for Caller<'a> {
    fn from(core: &'a Core) -> Self {
        Self::new(core, None)
    }
}

impl Deref for Caller<'_> {
    type Target = Core;

    fn deref(&self) -> &Core {
        self.core
    }
}
