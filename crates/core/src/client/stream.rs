use std::net::SocketAddr;

use iroh::endpoint::{Connection, RecvStream, SendStream};
use tokio::{
    io::{Join, copy_bidirectional, join},
    net::TcpStream,
    sync::mpsc,
    task::JoinHandle,
};

use crate::{
    Error, ForwardId, Result,
    shared::{
        protocol::{RESET_FORWARD_CLOSED, RESET_STREAM_FAILED, StreamHeader},
        utils::write_message,
    },
};

enum StreamCommand {
    Close,
}

pub(super) enum StreamEvent {
    Opened,
    Closed { error: Option<Error> },
}

pub(super) struct StreamHandle {
    commands: mpsc::UnboundedSender<StreamCommand>,
    task: JoinHandle<()>,
}

impl StreamHandle {
    pub(super) async fn close(self) {
        let _ = self.commands.send(StreamCommand::Close);
        let _ = self.task.await;
    }
}

pub(super) fn spawn(
    connection: Connection,
    forward: ForwardId,
    tcp: TcpStream,
    peer: SocketAddr,
    events: mpsc::UnboundedSender<(SocketAddr, StreamEvent)>,
) -> StreamHandle {
    let (commands_tx, commands) = mpsc::unbounded_channel();
    let stream = Stream {
        connection,
        forward,
        tcp,
        peer,
        events,
        commands,
    };
    StreamHandle {
        commands: commands_tx,
        task: tokio::spawn(stream.run()),
    }
}

struct Stream {
    connection: Connection,
    forward: ForwardId,
    tcp: TcpStream,
    peer: SocketAddr,
    events: mpsc::UnboundedSender<(SocketAddr, StreamEvent)>,
    commands: mpsc::UnboundedReceiver<StreamCommand>,
}

impl Stream {
    async fn run(mut self) {
        let _ = self.events.send((self.peer, StreamEvent::Opened));
        let error = self.forward_tcp().await.err();
        let _ = self.events.send((self.peer, StreamEvent::Closed { error }));
    }

    async fn forward_tcp(&mut self) -> Result<()> {
        let (send, recv) = tokio::select! {
            opened = self.connection.open_bi() => opened?,
            _ = self.commands.recv() => return Ok(()),
        };
        let mut quic = join(recv, send);
        let header = StreamHeader {
            forward: self.forward,
        };
        let result = tokio::select! {
            result = copy_with_header(&mut quic, &mut self.tcp, header) => result,
            _ = self.commands.recv() => {
                let _ = quic.writer_mut().reset(RESET_FORWARD_CLOSED);
                return Ok(());
            }
        };
        if result.is_err() {
            let _ = quic.writer_mut().reset(RESET_STREAM_FAILED);
        }
        result
    }
}

async fn copy_with_header(
    quic: &mut Join<RecvStream, SendStream>,
    tcp: &mut TcpStream,
    header: StreamHeader,
) -> Result<()> {
    write_message(quic.writer_mut(), &header).await?;
    copy_bidirectional(quic, tcp).await?;
    Ok(())
}
