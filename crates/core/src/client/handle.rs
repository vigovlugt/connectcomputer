use tokio::sync::{broadcast, mpsc};

use super::client::ClientEvent;

pub(super) enum ClientCommand {
    Disconnect,
}

#[derive(Debug, Clone)]
pub struct ClientHandle {
    commands: mpsc::UnboundedSender<ClientCommand>,
    events: broadcast::Sender<ClientEvent>,
}

impl ClientHandle {
    pub(super) fn new(
        commands: mpsc::UnboundedSender<ClientCommand>,
        events: broadcast::Sender<ClientEvent>,
    ) -> Self {
        Self { commands, events }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ClientEvent> {
        self.events.subscribe()
    }

    pub fn disconnect(&self) {
        let _ = self.commands.send(ClientCommand::Disconnect);
    }
}
