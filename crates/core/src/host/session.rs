use std::collections::HashMap;

use iroh::{
    EndpointId,
    endpoint::{Connection, Incoming, SendStream, StreamId},
};
use tokio::{
    sync::mpsc,
    time::{MissedTickBehavior, interval, timeout},
};

use super::stream::{self, StreamEvent, StreamHandle};
use crate::{
    ConnectionPath, Error, Forward, ForwardId, HostInfo, Peer, Port, Protocol, Result,
    shared::{
        constants::{HANDSHAKE_TIMEOUT, PATH_POLL_INTERVAL},
        protocol::{
            CLOSE_DISCONNECTED, CLOSE_NOT_ALLOWED, CLOSE_PROTOCOL_ERROR, ClientHello,
            ClientMessage, HostHello, HostMessage,
        },
        utils::{
            MessageReader, message_reader, next_message, read_message, sanitize_name, write_message,
        },
    },
};

#[derive(Debug, Clone)]
pub(super) enum SessionCommand {
    Accept { forwards: Vec<Forward> },
    NotAllowed,
    ForwardOpened(Forward),
    ForwardClosed(ForwardId),
}

pub(super) struct SessionHandle {
    pub(super) client_id: Option<EndpointId>,
    pub(super) client: Option<Peer>,
    pub(super) commands: mpsc::UnboundedSender<SessionCommand>,
}

#[derive(Debug)]
pub(super) enum SessionEvent {
    Identified { client_id: EndpointId },
    Hello { client: Peer },
    PathChanged(ConnectionPath),
    HandshakeFailed(Error),
    Disconnected,
}

pub(super) async fn serve(
    incoming: Incoming,
    id: u64,
    name: String,
    events: mpsc::UnboundedSender<(u64, SessionEvent)>,
    commands: mpsc::UnboundedReceiver<SessionCommand>,
) {
    let session = timeout(
        HANDSHAKE_TIMEOUT,
        handshake(incoming, id, name, &events, commands),
    )
    .await
    .unwrap_or(Err(Error::HandshakeTimeout));

    match session {
        Ok(session) => {
            session.run().await;
            let _ = events.send((id, SessionEvent::Disconnected));
        }
        Err(error) => {
            let _ = events.send((id, SessionEvent::HandshakeFailed(error)));
        }
    }
}

async fn handshake(
    incoming: Incoming,
    id: u64,
    name: String,
    events: &mpsc::UnboundedSender<(u64, SessionEvent)>,
    mut commands: mpsc::UnboundedReceiver<SessionCommand>,
) -> Result<HostSession> {
    let connection = incoming.await?;
    let client_id = connection.remote_id();
    let _ = events.send((id, SessionEvent::Identified { client_id }));
    let Some(SessionCommand::Accept { forwards }) = commands.recv().await else {
        connection.close(CLOSE_NOT_ALLOWED, b"not allowed");
        return Err(Error::NotAllowed(client_id));
    };

    let (mut control_send, mut control_recv) = connection.accept_bi().await?;
    let ClientHello { name: client_name } = read_message(&mut control_recv).await?;
    let forward_ports = forwards
        .iter()
        .map(|forward| (forward.id, forward.port))
        .collect();
    let host_info = HostInfo { forwards };
    write_message(&mut control_send, &HostHello { name, host_info }).await?;
    let client = Peer {
        id: client_id,
        name: sanitize_name(&client_name, client_id),
    };
    let _ = events.send((id, SessionEvent::Hello { client }));

    let (stream_events_tx, stream_events) = mpsc::unbounded_channel();
    Ok(HostSession {
        id,
        events: events.clone(),
        path: None,
        connection,
        control_send,
        control_recv: message_reader(control_recv),
        commands,
        forwards: forward_ports,
        streams: HashMap::new(),
        stream_events_tx,
        stream_events,
    })
}

struct HostSession {
    id: u64,
    events: mpsc::UnboundedSender<(u64, SessionEvent)>,
    path: Option<ConnectionPath>,
    connection: Connection,
    control_send: SendStream,
    control_recv: MessageReader,
    commands: mpsc::UnboundedReceiver<SessionCommand>,
    forwards: HashMap<ForwardId, Port>,
    streams: HashMap<StreamId, StreamHandle>,
    stream_events_tx: mpsc::UnboundedSender<(StreamId, StreamEvent)>,
    stream_events: mpsc::UnboundedReceiver<(StreamId, StreamEvent)>,
}

impl HostSession {
    async fn run(mut self) {
        let mut path_poll = interval(PATH_POLL_INTERVAL);
        path_poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                message = next_message::<ClientMessage>(&mut self.control_recv) => match message {
                    Ok(message) => match message {},
                    Err(_) => break,
                },
                accepted = self.connection.accept_bi() => match accepted {
                    Ok((send, recv)) => {
                        let id = send.id();
                        let stream = stream::spawn(send, recv, self.stream_events_tx.clone());
                        self.streams.insert(id, stream);
                    }
                    Err(_) => break,
                },
                Some((id, event)) = self.stream_events.recv() => {
                    self.handle_stream_event(id, event);
                }
                _ = path_poll.tick() => self.poll_path(),
                command = self.commands.recv() => {
                    let message = match command {
                        Some(SessionCommand::ForwardOpened(forward)) => {
                            self.forwards.insert(forward.id, forward.port);
                            HostMessage::ForwardOpened(forward)
                        }
                        Some(SessionCommand::ForwardClosed(id)) => {
                            self.close_forward(id);
                            HostMessage::ForwardClosed(id)
                        }
                        Some(SessionCommand::Accept { .. }) => continue,
                        Some(SessionCommand::NotAllowed) => {
                            self.connection.close(CLOSE_NOT_ALLOWED, b"not allowed");
                            break;
                        }
                        None => {
                            self.connection.close(CLOSE_DISCONNECTED, b"host stopped");
                            break;
                        }
                    };
                    if write_message(&mut self.control_send, &message).await.is_err() {
                        break;
                    }
                }
            }
        }

        if self.connection.close_reason().is_none() {
            self.connection
                .close(CLOSE_PROTOCOL_ERROR, b"protocol error");
        }
    }

    fn poll_path(&mut self) {
        let path = ConnectionPath::current(&self.connection);
        if path == self.path {
            return;
        }
        self.path = path;
        if let Some(path) = path {
            let _ = self.events.send((self.id, SessionEvent::PathChanged(path)));
        }
    }

    fn handle_stream_event(&mut self, id: StreamId, event: StreamEvent) {
        match event {
            StreamEvent::Identified { forward } => {
                let Some(stream) = self.streams.get_mut(&id) else {
                    return;
                };
                match self.forwards.get(&forward) {
                    Some(port) if port.protocol == Protocol::Tcp => {
                        stream.connect(forward, port.number)
                    }
                    _ => stream.reject(),
                }
            }
            StreamEvent::Closed => {
                self.streams.remove(&id);
            }
        }
    }

    fn close_forward(&mut self, id: ForwardId) {
        self.forwards.remove(&id);
        for stream in self.streams.values() {
            if stream.forward == Some(id) {
                stream.close();
            }
        }
    }
}
