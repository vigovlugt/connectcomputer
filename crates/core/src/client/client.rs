use std::{
    collections::{HashMap, HashSet},
    mem,
    net::SocketAddr,
    sync::Arc,
};

use iroh::{
    EndpointId,
    endpoint::{Connection, ConnectionError, SendStream},
};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{broadcast, mpsc},
    time::{MissedTickBehavior, interval, timeout},
};

use super::listener::{self, ListenerEvent, ListenerHandle};
use crate::{
    ALPN, Computer, ConnectionPath, Error, Forward, ForwardId, HostInfo, Peer, Protocol, Result,
    shared::{
        constants::{EVENT_CAPACITY, HANDSHAKE_TIMEOUT, PATH_POLL_INTERVAL},
        protocol::{
            CLOSE_DISCONNECTED, CLOSE_NOT_ALLOWED, CLOSE_PROTOCOL_ERROR, ClientHello, HostHello,
            HostMessage,
        },
        utils::{
            MessageReader, message_reader, next_message, read_message, sanitize_name, write_message,
        },
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortMapping {
    pub local: u16,
    pub remote: u16,
}

#[derive(Debug, Clone)]
pub enum ClientEvent {
    ForwardOpened {
        forward: Forward,
    },
    ForwardClosed {
        forward: Forward,
    },
    Listening {
        forward: Forward,
        local_addr: SocketAddr,
    },
    ListenFailed {
        forward: Forward,
        local_port: u16,
        error: Arc<Error>,
    },
    StoppedListening {
        forward: Forward,
        local_addr: SocketAddr,
    },
    StreamOpened {
        forward: Forward,
        peer: SocketAddr,
    },
    StreamClosed {
        forward: Forward,
        peer: SocketAddr,
        error: Option<Arc<Error>>,
    },
    PathChanged {
        path: ConnectionPath,
    },
    Disconnected,
}

enum ClientCommand {
    SetMappings(Vec<PortMapping>),
    Disconnect,
}

#[derive(Debug, Clone)]
pub struct ClientHandle {
    commands: mpsc::UnboundedSender<ClientCommand>,
    events: broadcast::Sender<ClientEvent>,
}

impl ClientHandle {
    pub fn subscribe(&self) -> broadcast::Receiver<ClientEvent> {
        self.events.subscribe()
    }

    pub fn set_mappings(&self, mappings: Vec<PortMapping>) {
        let _ = self.commands.send(ClientCommand::SetMappings(mappings));
    }

    pub fn disconnect(&self) {
        let _ = self.commands.send(ClientCommand::Disconnect);
    }
}

pub struct Client {
    connection: Connection,
    _control_send: SendStream,
    control_recv: MessageReader,
    host: Peer,
    host_info: HostInfo,
    path: Option<ConnectionPath>,
    mappings: Vec<PortMapping>,
    listeners: HashMap<(ForwardId, u16), ListenerHandle>,
    listener_events_tx: mpsc::UnboundedSender<(Forward, ListenerEvent)>,
    listener_events: mpsc::UnboundedReceiver<(Forward, ListenerEvent)>,
    commands_tx: mpsc::UnboundedSender<ClientCommand>,
    commands: mpsc::UnboundedReceiver<ClientCommand>,
    events: broadcast::Sender<ClientEvent>,
}

impl Client {
    pub async fn connect(
        computer: &Computer,
        host_id: EndpointId,
        mappings: Vec<PortMapping>,
    ) -> Result<Self> {
        let connection = timeout(
            HANDSHAKE_TIMEOUT,
            computer.endpoint().connect(host_id, ALPN),
        )
        .await
        .map_err(|_| Error::HandshakeTimeout)??;
        let handshake = timeout(HANDSHAKE_TIMEOUT, async {
            let (mut control_send, mut control_recv) = connection.open_bi().await?;
            let hello = ClientHello {
                name: computer.name().to_string(),
            };
            write_message(&mut control_send, &hello).await?;
            let HostHello { name, host_info } = read_message(&mut control_recv).await?;
            Ok((control_send, control_recv, name, host_info))
        })
        .await
        .unwrap_or(Err(Error::HandshakeTimeout));

        let (control_send, control_recv, host_name, host_info) = match handshake {
            Ok(handshake) => handshake,
            Err(error) => {
                return Err(match close_result(&connection) {
                    Some(Err(close_error)) => close_error,
                    _ => error,
                });
            }
        };

        let (commands_tx, commands) = mpsc::unbounded_channel();
        let (listener_events_tx, listener_events) = mpsc::unbounded_channel();
        let path = ConnectionPath::current(&connection);
        Ok(Self {
            connection,
            _control_send: control_send,
            control_recv: message_reader(control_recv),
            host: Peer {
                id: host_id,
                name: sanitize_name(&host_name, host_id),
            },
            host_info,
            path,
            mappings,
            listeners: HashMap::new(),
            listener_events_tx,
            listener_events,
            commands_tx,
            commands,
            events: broadcast::channel(EVENT_CAPACITY).0,
        })
    }

    pub fn handle(&self) -> ClientHandle {
        ClientHandle {
            commands: self.commands_tx.clone(),
            events: self.events.clone(),
        }
    }

    pub fn host(&self) -> &Peer {
        &self.host
    }

    pub fn host_info(&self) -> &HostInfo {
        &self.host_info
    }

    pub fn path(&self) -> Option<ConnectionPath> {
        self.path
    }

    pub async fn run(mut self) -> Result<()> {
        self.sync_listeners().await;
        let mut path_poll = interval(PATH_POLL_INTERVAL);
        path_poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let result = loop {
            tokio::select! {
                message = next_message(&mut self.control_recv) => match message {
                    Ok(message) => {
                        self.handle_host_message(message);
                        self.sync_listeners().await;
                    }
                    Err(error) => break self.disconnect_result(error),
                },
                Some((forward, event)) = self.listener_events.recv() => {
                    self.handle_listener_event(forward, event);
                }
                Some(command) = self.commands.recv() => match command {
                    ClientCommand::SetMappings(mappings) => {
                        self.mappings = mappings;
                        self.sync_listeners().await;
                    }
                    ClientCommand::Disconnect => break Ok(()),
                },
                _ = path_poll.tick() => self.poll_path(),
            }
        };

        for listener in mem::take(&mut self.listeners).into_values() {
            self.stop_listener(listener).await;
        }
        if self.connection.close_reason().is_none() {
            self.connection.close(CLOSE_DISCONNECTED, b"disconnected");
        }
        let _ = self.events.send(ClientEvent::Disconnected);
        result
    }

    fn poll_path(&mut self) {
        let path = ConnectionPath::current(&self.connection);
        if path == self.path {
            return;
        }
        self.path = path;
        if let Some(path) = path {
            let _ = self.events.send(ClientEvent::PathChanged { path });
        }
    }

    fn handle_host_message(&mut self, message: HostMessage) {
        match message {
            HostMessage::ForwardOpened(forward) => {
                self.host_info.forwards.push(forward);
                let _ = self.events.send(ClientEvent::ForwardOpened { forward });
            }
            HostMessage::ForwardClosed(id) => {
                let forwards = &mut self.host_info.forwards;
                if let Some(index) = forwards.iter().position(|forward| forward.id == id) {
                    let forward = forwards.remove(index);
                    let _ = self.events.send(ClientEvent::ForwardClosed { forward });
                }
            }
        }
    }

    async fn stop_listener(&mut self, listener: ListenerHandle) {
        let forward = listener.forward;
        let local_addr = listener.local_addr;
        listener.stop().await;
        while let Ok((forward, event)) = self.listener_events.try_recv() {
            self.handle_listener_event(forward, event);
        }
        let _ = self.events.send(ClientEvent::StoppedListening {
            forward,
            local_addr,
        });
    }

    fn handle_listener_event(&self, forward: Forward, event: ListenerEvent) {
        let event = match event {
            ListenerEvent::StreamOpened { peer } => ClientEvent::StreamOpened { forward, peer },
            ListenerEvent::StreamClosed { peer, error } => ClientEvent::StreamClosed {
                forward,
                peer,
                error: error.map(Arc::new),
            },
        };
        let _ = self.events.send(event);
    }

    async fn sync_listeners(&mut self) {
        let wanted: Vec<(Forward, u16)> = self
            .host_info
            .forwards
            .iter()
            .filter(|forward| forward.port.protocol == Protocol::Tcp)
            .flat_map(|&forward| {
                local_ports(&self.mappings, forward.port.number)
                    .into_iter()
                    .map(move |local_port| (forward, local_port))
            })
            .collect();
        let keys: HashSet<(ForwardId, u16)> = wanted
            .iter()
            .map(|&(forward, local_port)| (forward.id, local_port))
            .collect();

        let stale: Vec<(ForwardId, u16)> = self
            .listeners
            .keys()
            .filter(|key| !keys.contains(key))
            .copied()
            .collect();
        for key in stale {
            if let Some(listener) = self.listeners.remove(&key) {
                self.stop_listener(listener).await;
            }
        }

        for (forward, local_port) in wanted {
            let key = (forward.id, local_port);
            if self.listeners.contains_key(&key) {
                continue;
            }
            match listener::spawn(
                forward,
                local_port,
                self.connection.clone(),
                self.listener_events_tx.clone(),
            )
            .await
            {
                Ok(listener) => {
                    let _ = self.events.send(ClientEvent::Listening {
                        forward,
                        local_addr: listener.local_addr,
                    });
                    self.listeners.insert(key, listener);
                }
                Err(error) => {
                    let _ = self.events.send(ClientEvent::ListenFailed {
                        forward,
                        local_port,
                        error: Arc::new(error),
                    });
                }
            }
        }
    }

    fn disconnect_result(&self, error: Error) -> Result<()> {
        close_result(&self.connection).unwrap_or_else(|| {
            self.connection
                .close(CLOSE_PROTOCOL_ERROR, b"protocol error");
            Err(error)
        })
    }
}

fn local_ports(mappings: &[PortMapping], remote: u16) -> Vec<u16> {
    let ports: Vec<u16> = mappings
        .iter()
        .filter(|mapping| mapping.remote == remote)
        .map(|mapping| mapping.local)
        .collect();
    if ports.is_empty() {
        vec![remote]
    } else {
        ports
    }
}

fn close_result(connection: &Connection) -> Option<Result<()>> {
    Some(match connection.close_reason()? {
        ConnectionError::ApplicationClosed(close) if close.error_code == CLOSE_NOT_ALLOWED => {
            Err(Error::NotAllowedByHost)
        }
        ConnectionError::ApplicationClosed(_) | ConnectionError::LocallyClosed => Ok(()),
        reason => Err(reason.into()),
    })
}
