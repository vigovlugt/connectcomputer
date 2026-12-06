use iroh::{
    EndpointId,
    endpoint::{Connection, Incoming, SendStream},
};
use tokio::{sync::mpsc, time::timeout};

use crate::{
    Error, Forward, ForwardId, HostInfo, Result,
    shared::{
        constants::HANDSHAKE_TIMEOUT,
        protocol::{
            CLOSE_NOT_ALLOWED, CLOSE_PROTOCOL_ERROR, ClientHello, ClientMessage, HostHello,
            HostMessage,
        },
        utils::{MessageReader, message_reader, next_message, read_message, write_message},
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
    pub(super) commands: mpsc::UnboundedSender<SessionCommand>,
}

#[derive(Debug)]
pub(super) enum SessionEvent {
    Identified { client_id: EndpointId },
    HandshakeFailed(Error),
    Disconnected,
}

pub(super) async fn serve(
    incoming: Incoming,
    id: u64,
    events: mpsc::UnboundedSender<(u64, SessionEvent)>,
    commands: mpsc::UnboundedReceiver<SessionCommand>,
) {
    let session = timeout(
        HANDSHAKE_TIMEOUT,
        handshake(incoming, id, &events, commands),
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
    let ClientHello {} = read_message(&mut control_recv).await?;
    let host_info = HostInfo { forwards };
    write_message(&mut control_send, &HostHello { host_info }).await?;

    Ok(HostSession {
        connection,
        control_send,
        control_recv: message_reader(control_recv),
        commands,
    })
}

struct HostSession {
    connection: Connection,
    control_send: SendStream,
    control_recv: MessageReader,
    commands: mpsc::UnboundedReceiver<SessionCommand>,
}

impl HostSession {
    async fn run(mut self) {
        loop {
            tokio::select! {
                message = next_message::<ClientMessage>(&mut self.control_recv) => match message {
                    Ok(message) => match message {},
                    Err(_) => break,
                },
                command = self.commands.recv() => {
                    let message = match command {
                        Some(SessionCommand::ForwardOpened(forward)) => HostMessage::ForwardOpened(forward),
                        Some(SessionCommand::ForwardClosed(id)) => HostMessage::ForwardClosed(id),
                        Some(SessionCommand::Accept { .. }) => continue,
                        Some(SessionCommand::NotAllowed) => {
                            self.connection.close(CLOSE_NOT_ALLOWED, b"not allowed");
                            break;
                        }
                        None => break,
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
}
