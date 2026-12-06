use iroh::{
    EndpointId,
    endpoint::{Connection, ConnectionError, RecvStream, SendStream},
};
use tokio::{
    sync::{broadcast, mpsc},
    time::timeout,
};

use super::handle::{ClientCommand, ClientHandle};
use crate::{
    ALPN, Computer, Error, Forward, HostInfo, Result,
    shared::{
        constants::{EVENT_CAPACITY, HANDSHAKE_TIMEOUT},
        protocol::{
            CLOSE_DISCONNECTED, CLOSE_NOT_ALLOWED, CLOSE_PROTOCOL_ERROR, ClientHello, HostHello,
            HostMessage,
        },
        utils::{read_message, write_message},
    },
};

#[derive(Debug, Clone)]
pub enum ClientEvent {
    ForwardOpened { forward: Forward },
    ForwardClosed { forward: Forward },
    Disconnected,
}

pub struct Client {
    connection: Connection,
    _control_send: SendStream,
    control_recv: RecvStream,
    host_info: HostInfo,
    commands_tx: mpsc::UnboundedSender<ClientCommand>,
    commands: mpsc::UnboundedReceiver<ClientCommand>,
    events: broadcast::Sender<ClientEvent>,
}

impl Client {
    pub async fn connect(computer: &Computer, host_id: EndpointId) -> Result<Self> {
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

        let (commands_tx, commands) = mpsc::unbounded_channel();
        Ok(Self {
            connection,
            _control_send: control_send,
            control_recv,
            host_info,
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
        let result = loop {
            tokio::select! {
                message = read_message(&mut self.control_recv) => match message {
                    Ok(message) => self.handle_host_message(message),
                    Err(error) => break self.disconnect_result(error),
                },
                Some(command) = self.commands.recv() => match command {
                    ClientCommand::Disconnect => {
                        self.connection.close(CLOSE_DISCONNECTED, b"disconnected");
                        break Ok(());
                    }
                },
            }
        };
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
