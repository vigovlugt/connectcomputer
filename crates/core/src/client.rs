use std::{collections::HashMap, net::SocketAddr, sync::Arc};

use iroh::{
    Endpoint, EndpointId,
    endpoint::{Connection, ConnectionError, RecvStream, SendStream, StreamId},
};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::broadcast,
    task::{AbortHandle, JoinSet},
    time::timeout,
};

use crate::{
    ALPN, CLOSE_NOT_ALLOWED, ClientInfo, Computer, EVENT_CAPACITY, Error, HANDSHAKE_TIMEOUT,
    HostInfo, Port, Protocol, Result, STREAM_FAILED, StreamInfo, Traffic, copy_stream,
    read_message, write_message,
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
    HostInfoChanged {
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
    ListenFailed {
        local_port: u16,
        remote: Port,
        error: Arc<Error>,
    },
    StoppedListening {
        local_addr: SocketAddr,
        remote: Port,
        error: Option<Arc<Error>>,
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
    pub fn new(computer: &Computer) -> Self {
        Self {
            endpoint: computer.endpoint().clone(),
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
                ConnectionError::ApplicationClosed(close)
                    if close.error_code == CLOSE_NOT_ALLOWED =>
                {
                    Some(Arc::new(Error::NotAllowedByHost))
                }
                ConnectionError::ApplicationClosed(_) | ConnectionError::LocallyClosed => None,
                error => Some(Arc::new(Error::from(error))),
            };
            let _ = events.send(ClientEvent::Disconnected { host_id, error });
        });

        Ok(ClientSession {
            connection,
            host_info,
            events: self.events.clone(),
            _control_send: control.0,
            control: control.1,
        })
    }
}

pub struct ClientSession {
    connection: Connection,
    host_info: HostInfo,
    events: broadcast::Sender<ClientEvent>,
    _control_send: SendStream,
    control: RecvStream,
}

struct Listener {
    local_addr: SocketAddr,
    task: AbortHandle,
}

impl ClientSession {
    pub fn remote_id(&self) -> EndpointId {
        self.connection.remote_id()
    }

    pub fn host_info(&self) -> &HostInfo {
        &self.host_info
    }

    pub async fn run(mut self, mappings: &[PortMapping]) -> Result<()> {
        let mut tasks = JoinSet::new();
        let mut listeners = HashMap::new();
        loop {
            self.update_listeners(&mut tasks, &mut listeners, mappings)
                .await;
            self.host_info = match read_message(&mut self.control).await {
                Ok(host_info) => host_info,
                Err(error) => {
                    return match self.connection.close_reason() {
                        Some(_) => Ok(()),
                        None => Err(error),
                    };
                }
            };
            let _ = self.events.send(ClientEvent::HostInfoChanged {
                host_info: self.host_info.clone(),
            });
        }
    }

    async fn update_listeners(
        &self,
        tasks: &mut JoinSet<()>,
        listeners: &mut HashMap<(Port, u16), Listener>,
        mappings: &[PortMapping],
    ) {
        while tasks.try_join_next().is_some() {}
        listeners.retain(|_, listener| !listener.task.is_finished());
        listeners.retain(|&(remote, _), listener| {
            let open = self.host_info.ports.contains(&remote);
            if !open {
                listener.task.abort();
                let _ = self.events.send(ClientEvent::StoppedListening {
                    local_addr: listener.local_addr,
                    remote,
                    error: None,
                });
            }
            open
        });

        for &remote in &self.host_info.ports {
            if remote.protocol != Protocol::Tcp {
                continue;
            }
            let mut local_ports: Vec<u16> = mappings
                .iter()
                .filter(|mapping| mapping.remote == remote.number)
                .map(|mapping| mapping.local)
                .collect();
            if local_ports.is_empty() {
                local_ports.push(remote.number);
            }
            for local_port in local_ports {
                if listeners.contains_key(&(remote, local_port)) {
                    continue;
                }
                let (listener, local_addr) = match bind(local_port).await {
                    Ok(bound) => bound,
                    Err(error) => {
                        let _ = self.events.send(ClientEvent::ListenFailed {
                            local_port,
                            remote,
                            error: Arc::new(error),
                        });
                        continue;
                    }
                };
                let _ = self
                    .events
                    .send(ClientEvent::Listening { local_addr, remote });
                let task = tasks.spawn(accept_loop(
                    self.connection.clone(),
                    listener,
                    local_addr,
                    remote,
                    self.events.clone(),
                ));
                listeners.insert((remote, local_port), Listener { local_addr, task });
            }
        }
    }
}

async fn bind(port: u16) -> Result<(TcpListener, SocketAddr)> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|source| Error::Listen { port, source })?;
    let local_addr = listener.local_addr()?;
    Ok((listener, local_addr))
}

async fn accept_loop(
    connection: Connection,
    listener: TcpListener,
    local_addr: SocketAddr,
    remote: Port,
    events: broadcast::Sender<ClientEvent>,
) {
    let error = loop {
        let (tcp, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => break Error::from(error),
        };
        let (send, recv) = match connection.open_bi().await {
            Ok(streams) => streams,
            Err(error) => break Error::from(error),
        };
        tokio::spawn(forward_stream(
            tcp,
            peer,
            send,
            recv,
            remote,
            events.clone(),
        ));
    };
    let _ = events.send(ClientEvent::StoppedListening {
        local_addr,
        remote,
        error: Some(Arc::new(error)),
    });
}

async fn forward_stream(
    mut tcp: TcpStream,
    peer: SocketAddr,
    mut send: SendStream,
    mut recv: RecvStream,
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
        Ok(()) => copy_stream(&mut send, &mut recv, &mut tcp).await,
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
