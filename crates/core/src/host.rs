use std::{collections::HashSet, sync::Arc};

use iroh::{
    Endpoint, EndpointId,
    endpoint::{Connection, ConnectionError, Incoming, RecvStream, SendStream, StreamId},
};
use tokio::{
    net::TcpStream,
    sync::{broadcast, watch},
    time::timeout,
};

use crate::{
    CLOSE_NOT_ALLOWED, ClientInfo, Computer, EVENT_CAPACITY, Error, HANDSHAKE_TIMEOUT, HostInfo,
    PORT_CLOSED, Port, Protocol, Result, STREAM_FAILED, StreamInfo, Traffic, copy_stream,
    read_message, write_message,
};

#[derive(Debug, Clone)]
pub enum HostEvent {
    ClientConnected {
        client_id: EndpointId,
        client_info: ClientInfo,
    },
    ClientDisconnected {
        client_id: EndpointId,
        error: Option<Arc<Error>>,
    },
    ClientRejected {
        client_id: EndpointId,
    },
    HandshakeFailed {
        error: Arc<Error>,
    },
    StreamOpened {
        client_id: EndpointId,
        stream: StreamId,
        port: Port,
    },
    StreamRejected {
        client_id: EndpointId,
        stream: StreamId,
        port: Port,
    },
    StreamClosed {
        client_id: EndpointId,
        stream: StreamId,
        port: Port,
        result: Result<Traffic, Arc<Error>>,
    },
}

pub struct Host {
    endpoint: Endpoint,
    host_info: watch::Sender<HostInfo>,
    allowed: watch::Sender<Option<HashSet<EndpointId>>>,
    events: broadcast::Sender<HostEvent>,
}

impl Host {
    pub fn new(
        computer: &Computer,
        ports: Vec<Port>,
        allowed: Option<HashSet<EndpointId>>,
    ) -> Self {
        Self {
            endpoint: computer.endpoint().clone(),
            host_info: watch::Sender::new(HostInfo { ports }),
            allowed: watch::Sender::new(allowed),
            events: broadcast::channel(EVENT_CAPACITY).0,
        }
    }

    pub fn host_info(&self) -> HostInfo {
        self.host_info.borrow().clone()
    }

    pub fn open_port(&self, port: Port) {
        self.host_info.send_if_modified(|host_info| {
            let opened = !host_info.ports.contains(&port);
            if opened {
                host_info.ports.push(port);
            }
            opened
        });
    }

    pub fn close_port(&self, port: Port) {
        self.host_info.send_if_modified(|host_info| {
            let count = host_info.ports.len();
            host_info.ports.retain(|&open| open != port);
            host_info.ports.len() != count
        });
    }

    pub fn allowed(&self) -> Option<HashSet<EndpointId>> {
        self.allowed.borrow().clone()
    }

    pub fn set_allowed(&self, allowed: Option<HashSet<EndpointId>>) {
        self.allowed.send_if_modified(|current| {
            let changed = *current != allowed;
            if changed {
                *current = allowed;
            }
            changed
        });
    }

    pub fn subscribe(&self) -> broadcast::Receiver<HostEvent> {
        self.events.subscribe()
    }

    pub async fn accept(&self) -> Option<IncomingClient> {
        let incoming = self.endpoint.accept().await?;
        Some(IncomingClient {
            incoming,
            host_info: self.host_info.subscribe(),
            allowed: self.allowed.subscribe(),
            events: self.events.clone(),
        })
    }

    pub async fn run(&self) {
        while let Some(incoming) = self.accept().await {
            tokio::spawn(async move {
                if let Ok(session) = incoming.handshake().await {
                    let _ = session.run().await;
                }
            });
        }
    }
}

pub struct IncomingClient {
    incoming: Incoming,
    host_info: watch::Receiver<HostInfo>,
    allowed: watch::Receiver<Option<HashSet<EndpointId>>>,
    events: broadcast::Sender<HostEvent>,
}

impl IncomingClient {
    pub async fn handshake(mut self) -> Result<HostSession, Arc<Error>> {
        let events = self.events.clone();
        let result = timeout(HANDSHAKE_TIMEOUT, async {
            let connection = self.incoming.await?;
            let client_id = connection.remote_id();
            if !is_allowed(&self.allowed.borrow_and_update(), client_id) {
                connection.close(CLOSE_NOT_ALLOWED, b"not allowed");
                return Err(Error::NotAllowed(client_id));
            }

            let (mut send, mut recv) = connection.accept_bi().await?;
            let client_info: ClientInfo = read_message(&mut recv).await?;
            let host_info = self.host_info.borrow_and_update().clone();
            write_message(&mut send, &host_info).await?;
            Ok(HostSession {
                connection,
                client_info,
                host_info: self.host_info,
                allowed: self.allowed,
                events: self.events,
                control: send,
                _control_recv: recv,
            })
        })
        .await
        .unwrap_or(Err(Error::HandshakeTimeout));

        match result {
            Ok(session) => {
                let _ = events.send(HostEvent::ClientConnected {
                    client_id: session.remote_id(),
                    client_info: session.client_info.clone(),
                });
                Ok(session)
            }
            Err(error) => {
                let error = Arc::new(error);
                let event = match *error {
                    Error::NotAllowed(client_id) => HostEvent::ClientRejected { client_id },
                    _ => HostEvent::HandshakeFailed {
                        error: error.clone(),
                    },
                };
                let _ = events.send(event);
                Err(error)
            }
        }
    }
}

pub struct HostSession {
    connection: Connection,
    client_info: ClientInfo,
    host_info: watch::Receiver<HostInfo>,
    allowed: watch::Receiver<Option<HashSet<EndpointId>>>,
    events: broadcast::Sender<HostEvent>,
    control: SendStream,
    _control_recv: RecvStream,
}

impl HostSession {
    pub fn remote_id(&self) -> EndpointId {
        self.connection.remote_id()
    }

    pub fn client_info(&self) -> &ClientInfo {
        &self.client_info
    }

    pub async fn run(mut self) -> Result<(), Arc<Error>> {
        let client_id = self.remote_id();
        let error = loop {
            tokio::select! {
                streams = self.connection.accept_bi() => {
                    let (send, recv) = match streams {
                        Ok(streams) => streams,
                        Err(ConnectionError::ApplicationClosed(_) | ConnectionError::LocallyClosed) => {
                            break None;
                        }
                        Err(error) => break Some(Arc::new(Error::from(error))),
                    };
                    tokio::spawn(forward_stream(
                        client_id,
                        send,
                        recv,
                        self.host_info.clone(),
                        self.events.clone(),
                    ));
                }
                Ok(()) = self.host_info.changed() => {
                    let host_info = self.host_info.borrow_and_update().clone();
                    if let Err(error) = write_message(&mut self.control, &host_info).await {
                        break Some(Arc::new(error));
                    }
                }
                Ok(()) = self.allowed.changed() => {
                    if !is_allowed(&self.allowed.borrow_and_update(), client_id) {
                        self.connection.close(CLOSE_NOT_ALLOWED, b"not allowed");
                        break Some(Arc::new(Error::NotAllowed(client_id)));
                    }
                }
            }
        };

        let _ = self.events.send(HostEvent::ClientDisconnected {
            client_id,
            error: error.clone(),
        });
        error.map_or(Ok(()), Err)
    }
}

fn is_allowed(allowed: &Option<HashSet<EndpointId>>, client_id: EndpointId) -> bool {
    allowed
        .as_ref()
        .is_none_or(|allowed| allowed.contains(&client_id))
}

async fn forward_stream(
    client_id: EndpointId,
    mut send: SendStream,
    mut recv: RecvStream,
    mut host_info: watch::Receiver<HostInfo>,
    events: broadcast::Sender<HostEvent>,
) {
    let stream = send.id();
    // The client sends StreamInfo first so the stream reaches us even when the server speaks first; it is read in full here so the TCP server never sees it.
    let Ok(StreamInfo { port }) = read_message(&mut recv).await else {
        let _ = send.reset(STREAM_FAILED);
        return;
    };
    if port.protocol != Protocol::Tcp || !host_info.borrow().ports.contains(&port) {
        let _ = send.reset(STREAM_FAILED);
        let _ = events.send(HostEvent::StreamRejected {
            client_id,
            stream,
            port,
        });
        return;
    }

    let _ = events.send(HostEvent::StreamOpened {
        client_id,
        stream,
        port,
    });
    let result = match TcpStream::connect(("localhost", port.number)).await {
        Ok(mut tcp) => tokio::select! {
            result = copy_stream(&mut send, &mut recv, &mut tcp) => result,
            Ok(_) = host_info.wait_for(|host_info| !host_info.ports.contains(&port)) => {
                let _ = send.reset(PORT_CLOSED);
                Err(Error::PortClosed(port))
            }
        },
        Err(error) => {
            let _ = send.reset(STREAM_FAILED);
            Err(error.into())
        }
    }
    .map_err(Arc::new);
    let _ = events.send(HostEvent::StreamClosed {
        client_id,
        stream,
        port,
        result,
    });
}
