use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use iroh::{Endpoint, EndpointId, endpoint::Incoming};
use tokio::sync::{broadcast, mpsc, oneshot};

use super::session::{self, SessionCommand, SessionEvent, SessionHandle};
use crate::{
    Computer, ConnectionPath, Error, Forward, ForwardId, Peer, Port, Result,
    shared::constants::EVENT_CAPACITY,
};

#[derive(Debug, Clone)]
pub enum HostEvent {
    ClientConnected { client: Peer },
    ClientDisconnected { client: Peer },
    ClientPathChanged { client: Peer, path: ConnectionPath },
    ClientRejected { client_id: EndpointId },
    HandshakeFailed { error: Arc<Error> },
}

type Allowed = Option<HashSet<EndpointId>>;

enum HostCommand {
    OpenForward {
        port: Port,
        reply: oneshot::Sender<ForwardId>,
    },
    CloseForward {
        id: ForwardId,
        reply: oneshot::Sender<bool>,
    },
    SetAllowed {
        allowed: Allowed,
    },
}

#[derive(Debug, Clone)]
pub struct HostHandle {
    commands: mpsc::UnboundedSender<HostCommand>,
    events: broadcast::Sender<HostEvent>,
}

impl HostHandle {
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

    pub fn set_allowed(&self, allowed: Allowed) -> Result<()> {
        self.send(HostCommand::SetAllowed { allowed })
    }

    fn send(&self, command: HostCommand) -> Result<()> {
        self.commands.send(command).map_err(|_| Error::HostStopped)
    }
}

pub struct Host {
    endpoint: Endpoint,
    name: String,
    forwards: BTreeMap<ForwardId, Forward>,
    allowed: Allowed,
    sessions: HashMap<u64, SessionHandle>,
    next_forward_id: u64,
    next_session_id: u64,
    session_events_tx: mpsc::UnboundedSender<(u64, SessionEvent)>,
    session_events: mpsc::UnboundedReceiver<(u64, SessionEvent)>,
    commands_tx: mpsc::UnboundedSender<HostCommand>,
    commands: mpsc::UnboundedReceiver<HostCommand>,
    events: broadcast::Sender<HostEvent>,
}

impl Host {
    pub fn new(computer: &Computer, ports: Vec<Port>, allowed: Allowed) -> Self {
        let (session_events_tx, session_events) = mpsc::unbounded_channel();
        let (commands_tx, commands) = mpsc::unbounded_channel();
        let mut host = Self {
            endpoint: computer.endpoint().clone(),
            name: computer.name().to_string(),
            forwards: BTreeMap::new(),
            allowed,
            sessions: HashMap::new(),
            next_forward_id: 1,
            next_session_id: 1,
            session_events_tx,
            session_events,
            commands_tx,
            commands,
            events: broadcast::channel(EVENT_CAPACITY).0,
        };
        for port in ports {
            host.open_forward(port);
        }
        host
    }

    pub fn handle(&self) -> HostHandle {
        HostHandle {
            commands: self.commands_tx.clone(),
            events: self.events.clone(),
        }
    }

    pub fn forwards(&self) -> Vec<Forward> {
        self.forwards.values().copied().collect()
    }

    pub fn open_forward(&mut self, port: Port) -> ForwardId {
        let id = ForwardId::new(self.next_forward_id);
        self.next_forward_id += 1;
        let forward = Forward { id, port };
        self.forwards.insert(id, forward);
        self.send_to_connected(SessionCommand::ForwardOpened(forward));
        id
    }

    pub fn close_forward(&mut self, id: ForwardId) -> bool {
        let closed = self.forwards.remove(&id).is_some();
        if closed {
            self.send_to_connected(SessionCommand::ForwardClosed(id));
        }
        closed
    }

    pub fn allowed(&self) -> &Allowed {
        &self.allowed
    }

    pub fn set_allowed(&mut self, allowed: Allowed) {
        self.allowed = allowed;
        for session in self.sessions.values() {
            if let Some(client_id) = session.client_id
                && !is_allowed(&self.allowed, client_id)
            {
                let _ = session.commands.send(SessionCommand::NotAllowed);
            }
        }
    }

    pub async fn run(&mut self) {
        loop {
            tokio::select! {
                incoming = self.endpoint.accept() => match incoming {
                    Some(incoming) => self.accept(incoming),
                    None => break,
                },
                Some((id, event)) = self.session_events.recv() => {
                    self.handle_session_event(id, event);
                }
                Some(command) = self.commands.recv() => {
                    self.handle_command(command);
                }
            }
        }
    }

    fn accept(&mut self, incoming: Incoming) {
        let id = self.next_session_id;
        self.next_session_id += 1;
        let (commands, commands_rx) = mpsc::unbounded_channel();
        self.sessions.insert(
            id,
            SessionHandle {
                client_id: None,
                client: None,
                commands,
            },
        );
        tokio::spawn(session::serve(
            incoming,
            id,
            self.name.clone(),
            self.session_events_tx.clone(),
            commands_rx,
        ));
    }

    fn handle_command(&mut self, command: HostCommand) {
        match command {
            HostCommand::OpenForward { port, reply } => {
                let _ = reply.send(self.open_forward(port));
            }
            HostCommand::CloseForward { id, reply } => {
                let _ = reply.send(self.close_forward(id));
            }
            HostCommand::SetAllowed { allowed } => self.set_allowed(allowed),
        }
    }

    fn handle_session_event(&mut self, id: u64, event: SessionEvent) {
        match event {
            SessionEvent::Identified { client_id } => {
                let allowed = is_allowed(&self.allowed, client_id);
                let forwards = self.forwards();
                let Some(session) = self.sessions.get_mut(&id) else {
                    return;
                };
                if allowed {
                    session.client_id = Some(client_id);
                    let _ = session.commands.send(SessionCommand::Accept { forwards });
                } else {
                    let _ = session.commands.send(SessionCommand::NotAllowed);
                    self.sessions.remove(&id);
                    let _ = self.events.send(HostEvent::ClientRejected { client_id });
                }
            }
            SessionEvent::Hello { client } => {
                let Some(session) = self.sessions.get_mut(&id) else {
                    return;
                };
                session.client = Some(client.clone());
                let _ = self.events.send(HostEvent::ClientConnected { client });
            }
            SessionEvent::PathChanged(path) => {
                if let Some(SessionHandle {
                    client: Some(client),
                    ..
                }) = self.sessions.get(&id)
                {
                    let _ = self.events.send(HostEvent::ClientPathChanged {
                        client: client.clone(),
                        path,
                    });
                }
            }
            SessionEvent::HandshakeFailed(error) => {
                if self.sessions.remove(&id).is_some() {
                    let _ = self.events.send(HostEvent::HandshakeFailed {
                        error: Arc::new(error),
                    });
                }
            }
            SessionEvent::Disconnected => {
                if let Some(SessionHandle {
                    client: Some(client),
                    ..
                }) = self.sessions.remove(&id)
                {
                    let _ = self.events.send(HostEvent::ClientDisconnected { client });
                }
            }
        }
    }

    fn send_to_connected(&self, command: SessionCommand) {
        for session in self.sessions.values() {
            if session.client_id.is_some() {
                let _ = session.commands.send(command.clone());
            }
        }
    }
}

fn is_allowed(allowed: &Allowed, client_id: EndpointId) -> bool {
    allowed
        .as_ref()
        .is_none_or(|allowed| allowed.contains(&client_id))
}
