use std::{net::SocketAddr, sync::Arc};

use iroh::{
    Endpoint, EndpointId,
    endpoint::{Connection, ConnectionError, RecvStream, SendStream, StreamId},
};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::broadcast,
    time::timeout,
};

use crate::{
    ALPN, CLOSE_NOT_ALLOWED, ClientInfo, EVENT_CAPACITY, Error, HANDSHAKE_TIMEOUT, HostInfo, Port,
    Protocol, Result, STREAM_FAILED, StreamInfo, Traffic, copy_stream, read_message, write_message,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortMapping {
    pub local: u16,
    pub remote: u16,
}

#[derive(Debug, Clone)]
pub enum ClientEvent {
    Connected {
        host_id: EndpointId,
        host_info: HostInfo,
    },
    Disconnected {
        host_id: EndpointId,
        error: Option<Arc<Error>>,
    },
    Listening {
        local_addr: SocketAddr,
        remote: Port,
    },
    StreamOpened {
        stream: StreamId,
        peer: SocketAddr,
        remote: Port,
    },
    StreamClosed {
        stream: StreamId,
        peer: SocketAddr,
        remote: Port,
        result: Result<Traffic, Arc<Error>>,
    },
}

pub struct Client {
    endpoint: Endpoint,
    events: broadcast::Sender<ClientEvent>,
}

impl Client {
    pub(crate) fn new(endpoint: Endpoint) -> Self {
        Self {
            endpoint,
            events: broadcast::channel(EVENT_CAPACITY).0,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ClientEvent> {
        self.events.subscribe()
    }

    pub async fn connect(&self, computer_id: EndpointId) -> Result<ClientSession> {
        let connection = self.endpoint.connect(computer_id, ALPN).await?;
        let handshake = timeout(HANDSHAKE_TIMEOUT, async {
            let (mut send, mut recv) = connection.open_bi().await?;
            write_message(&mut send, &ClientInfo::default()).await?;
            let host_info: HostInfo = read_message(&mut recv).await?;
            Ok::<_, Error>((host_info, (send, recv)))
        })
        .await
        .map_err(|_| Error::HandshakeTimeout)?;
        let (host_info, control) = match handshake {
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

        let host_id = connection.remote_id();
        let _ = self.events.send(ClientEvent::Connected {
            host_id,
            host_info: host_info.clone(),
        });
        let events = self.events.clone();
        let closed = connection.clone();
        tokio::spawn(async move {
            let error = match closed.closed().await {
                ConnectionError::ApplicationClosed(_) | ConnectionError::LocallyClosed => None,
                error => Some(Arc::new(Error::from(error))),
            };
            let _ = events.send(ClientEvent::Disconnected { host_id, error });
        });

        Ok(ClientSession {
            connection,
            host_info,
            events: self.events.clone(),
            _control: control,
        })
    }
}

pub struct ClientSession {
    connection: Connection,
    host_info: HostInfo,
    events: broadcast::Sender<ClientEvent>,
    _control: (SendStream, RecvStream),
}

impl ClientSession {
    pub fn remote_id(&self) -> EndpointId {
        self.connection.remote_id()
    }

    pub fn host_info(&self) -> &HostInfo {
        &self.host_info
    }

    pub async fn listen(&self, mappings: &[PortMapping]) -> Result<Vec<Forward>> {
        let tcp_ports: Vec<Port> = self
            .host_info
            .ports
            .iter()
            .copied()
            .filter(|port| port.protocol == Protocol::Tcp)
            .collect();
        let find_port = |number: u16| tcp_ports.iter().copied().find(|port| port.number == number);

        let mut pairs = Vec::new();
        for mapping in mappings {
            let remote = find_port(mapping.remote).ok_or(Error::PortNotOffered(mapping.remote))?;
            pairs.push((mapping.local, remote));
        }
        for &remote in &tcp_ports {
            if !mappings
                .iter()
                .any(|mapping| mapping.remote == remote.number)
            {
                pairs.push((remote.number, remote));
            }
        }

        let mut forwards = Vec::new();
        for (local, remote) in pairs {
            let listener = TcpListener::bind(("127.0.0.1", local))
                .await
                .map_err(|source| Error::Listen {
                    port: local,
                    source,
                })?;
            let _ = self.events.send(ClientEvent::Listening {
                local_addr: listener.local_addr()?,
                remote,
            });
            forwards.push(Forward {
                connection: self.connection.clone(),
                listener,
                remote,
                events: self.events.clone(),
            });
        }
        Ok(forwards)
    }
}

pub struct Forward {
    connection: Connection,
    listener: TcpListener,
    remote: Port,
    events: broadcast::Sender<ClientEvent>,
}

impl Forward {
    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.listener.local_addr()?)
    }

    pub fn remote(&self) -> Port {
        self.remote
    }

    pub async fn run(self) -> Result<()> {
        loop {
            let (tcp, peer) = self.listener.accept().await?;
            let (send, recv) = self.connection.open_bi().await?;
            tokio::spawn(forward_stream(
                tcp,
                peer,
                send,
                recv,
                self.remote,
                self.events.clone(),
            ));
        }
    }
}

async fn forward_stream(
    mut tcp: TcpStream,
    peer: SocketAddr,
    mut send: SendStream,
    recv: RecvStream,
    remote: Port,
    events: broadcast::Sender<ClientEvent>,
) {
    let stream = send.id();
    let _ = events.send(ClientEvent::StreamOpened {
        stream,
        peer,
        remote,
    });
    // QUIC only announces a stream once data is sent on it, so send StreamInfo before forwarding, or the host never sees the stream when the server speaks first.
    let result = match write_message(&mut send, &StreamInfo { port: remote }).await {
        Ok(()) => copy_stream(send, recv, &mut tcp).await,
        Err(error) => {
            let _ = send.reset(STREAM_FAILED);
            Err(error)
        }
    }
    .map_err(Arc::new);
    let _ = events.send(ClientEvent::StreamClosed {
        stream,
        peer,
        remote,
        result,
    });
}
