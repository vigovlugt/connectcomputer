use std::{
    collections::{HashMap, HashSet},
    net::SocketAddr,
    sync::Arc,
};

use iroh::{
    EndpointId,
    endpoint::{Connection, ConnectionError, RecvStream, SendStream},
};
use tokio::{
    sync::{broadcast, mpsc},
    time::timeout,
};

use super::{
    handle::{ClientCommand, ClientHandle},
    listener::Listener,
};
use crate::{
    ALPN, Computer, Error, Forward, ForwardId, HostInfo, Protocol, Result,
    shared::{
        constants::{EVENT_CAPACITY, HANDSHAKE_TIMEOUT},
        protocol::{
            CLOSE_DISCONNECTED, CLOSE_NOT_ALLOWED, CLOSE_PROTOCOL_ERROR, ClientHello, HostHello,
            HostMessage,
        },
        utils::{read_message, write_message},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    Disconnected,
}

pub struct Client {
    connection: Connection,
    _control_send: SendStream,
    host_messages: mpsc::UnboundedReceiver<Result<HostMessage>>,
    host_info: HostInfo,
    mappings: Vec<PortMapping>,
    listeners: HashMap<(ForwardId, u16), Listener>,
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
        let connection = computer.endpoint().connect(host_id, ALPN).await?;
        let handshake = timeout(HANDSHAKE_TIMEOUT, async {
            let (mut control_send, mut control_recv) = connection.open_bi().await?;
            write_message(&mut control_send, &ClientHello {}).await?;
            let HostHello { host_info } = read_message(&mut control_recv).await?;
            Ok((control_send, control_recv, host_info))
        })
        .await
        .unwrap_or(Err(Error::HandshakeTimeout));

        let (control_send, control_recv, host_info) = match handshake {
            Ok(handshake) => handshake,
            Err(error) => {
                return Err(match connection.close_reason() {
                    Some(ConnectionError::ApplicationClosed(close))
                        if close.error_code == CLOSE_NOT_ALLOWED =>
                    {
                        Error::NotAllowedByHost
                    }
                    _ => error,
                });
            }
        };

        let (host_messages_tx, host_messages) = mpsc::unbounded_channel();
        tokio::spawn(read_host_messages(control_recv, host_messages_tx));
        let (commands_tx, commands) = mpsc::unbounded_channel();
        Ok(Self {
            connection,
            _control_send: control_send,
            host_messages,
            host_info,
            mappings,
            listeners: HashMap::new(),
            commands_tx,
            commands,
            events: broadcast::channel(EVENT_CAPACITY).0,
        })
    }

    pub fn handle(&self) -> ClientHandle {
        ClientHandle::new(self.commands_tx.clone(), self.events.clone())
    }

    pub fn host_id(&self) -> EndpointId {
        self.connection.remote_id()
    }

    pub fn host_info(&self) -> &HostInfo {
        &self.host_info
    }

    pub async fn run(mut self) -> Result<()> {
        self.sync_listeners().await;
        let result = loop {
            tokio::select! {
                Some(message) = self.host_messages.recv() => match message {
                    Ok(message) => {
                        self.handle_host_message(message);
                        self.sync_listeners().await;
                    }
                    Err(error) => break self.disconnect_result(error),
                },
                Some(command) = self.commands.recv() => match command {
                    ClientCommand::SetMappings(mappings) => {
                        self.mappings = mappings;
                        self.sync_listeners().await;
                    }
                    ClientCommand::Disconnect => {
                        self.connection.close(CLOSE_DISCONNECTED, b"disconnected");
                        break Ok(());
                    }
                },
            }
        };

        for (_, listener) in self.listeners.drain() {
            stop_listener(&self.events, listener).await;
        }
        let _ = self.events.send(ClientEvent::Disconnected);
        result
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
                stop_listener(&self.events, listener).await;
            }
        }

        for (forward, local_port) in wanted {
            let key = (forward.id, local_port);
            if self.listeners.contains_key(&key) {
                continue;
            }
            match Listener::bind(forward, local_port).await {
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
        match self.connection.close_reason() {
            Some(ConnectionError::ApplicationClosed(close))
                if close.error_code == CLOSE_NOT_ALLOWED =>
            {
                Err(Error::NotAllowedByHost)
            }
            Some(ConnectionError::ApplicationClosed(_) | ConnectionError::LocallyClosed) => Ok(()),
            Some(reason) => Err(reason.into()),
            None => {
                self.connection
                    .close(CLOSE_PROTOCOL_ERROR, b"protocol error");
                Err(error)
            }
        }
    }
}

async fn read_host_messages(
    mut control_recv: RecvStream,
    messages: mpsc::UnboundedSender<Result<HostMessage>>,
) {
    loop {
        let message = read_message(&mut control_recv).await;
        let failed = message.is_err();
        if messages.send(message).is_err() || failed {
            break;
        }
    }
}

async fn stop_listener(events: &broadcast::Sender<ClientEvent>, listener: Listener) {
    let forward = listener.forward;
    let local_addr = listener.local_addr;
    listener.stop().await;
    let _ = events.send(ClientEvent::StoppedListening {
        forward,
        local_addr,
    });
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
