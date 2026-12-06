use std::collections::HashSet;

use iroh::EndpointId;
use tokio::sync::{broadcast, mpsc, oneshot};

use super::host::HostEvent;
use crate::{Error, ForwardId, Port, Result};

pub(super) enum HostCommand {
    OpenForward {
        port: Port,
        reply: oneshot::Sender<ForwardId>,
    },
    CloseForward {
        id: ForwardId,
        reply: oneshot::Sender<bool>,
    },
    SetAllowed {
        allowed: Option<HashSet<EndpointId>>,
    },
}

#[derive(Debug, Clone)]
pub struct HostHandle {
    commands: mpsc::UnboundedSender<HostCommand>,
    events: broadcast::Sender<HostEvent>,
}

impl HostHandle {
    pub(super) fn new(
        commands: mpsc::UnboundedSender<HostCommand>,
        events: broadcast::Sender<HostEvent>,
    ) -> Self {
        Self { commands, events }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<HostEvent> {
        self.events.subscribe()
    }

    pub async fn open_forward(&self, port: Port) -> Result<ForwardId> {
        let (reply, response) = oneshot::channel();
        self.send(HostCommand::OpenForward { port, reply })?;
        response.await.map_err(|_| Error::HostStopped)
    }

    pub async fn close_forward(&self, id: ForwardId) -> Result<bool> {
        let (reply, response) = oneshot::channel();
        self.send(HostCommand::CloseForward { id, reply })?;
        response.await.map_err(|_| Error::HostStopped)
    }

    pub fn set_allowed(&self, allowed: Option<HashSet<EndpointId>>) -> Result<()> {
        self.send(HostCommand::SetAllowed { allowed })
    }

    fn send(&self, command: HostCommand) -> Result<()> {
        self.commands.send(command).map_err(|_| Error::HostStopped)
    }
}
