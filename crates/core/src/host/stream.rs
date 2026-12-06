use iroh::endpoint::{RecvStream, SendStream, StreamId, VarInt};
use tokio::{
    io::{Join, copy_bidirectional, join},
    net::TcpStream,
    sync::mpsc,
};

use crate::{
    ForwardId,
    shared::{
        protocol::{
            RESET_FORWARD_CLOSED, RESET_STREAM_FAILED, RESET_UNKNOWN_FORWARD, StreamHeader,
        },
        utils::read_message,
    },
};

enum StreamCommand {
    Connect { port: u16 },
    Reject,
    Close,
}

pub(super) enum StreamEvent {
    Identified { forward: ForwardId },
    Closed,
}

pub(super) struct StreamHandle {
    pub(super) forward: Option<ForwardId>,
    commands: mpsc::UnboundedSender<StreamCommand>,
}

impl StreamHandle {
    pub(super) fn connect(&mut self, forward: ForwardId, port: u16) {
        self.forward = Some(forward);
        let _ = self.commands.send(StreamCommand::Connect { port });
    }

    pub(super) fn reject(&self) {
        let _ = self.commands.send(StreamCommand::Reject);
    }

    pub(super) fn close(&self) {
        let _ = self.commands.send(StreamCommand::Close);
    }
}

pub(super) fn spawn(
    send: SendStream,
    recv: RecvStream,
    events: mpsc::UnboundedSender<(StreamId, StreamEvent)>,
) -> StreamHandle {
    let (commands_tx, commands) = mpsc::unbounded_channel();
    let stream = Stream {
        id: send.id(),
        quic: join(recv, send),
        events,
        commands,
    };
    tokio::spawn(stream.run());
    StreamHandle {
        forward: None,
        commands: commands_tx,
    }
}

struct Stream {
    id: StreamId,
    quic: Join<RecvStream, SendStream>,
    events: mpsc::UnboundedSender<(StreamId, StreamEvent)>,
    commands: mpsc::UnboundedReceiver<StreamCommand>,
}

impl Stream {
    async fn run(mut self) {
        if let Some(code) = self.forward_tcp().await {
            let _ = self.quic.writer_mut().reset(code);
        }
        let _ = self.events.send((self.id, StreamEvent::Closed));
    }

    async fn forward_tcp(&mut self) -> Option<VarInt> {
        let header = tokio::select! {
            header = read_message::<StreamHeader>(self.quic.reader_mut()) => match header {
                Ok(header) => header,
                Err(_) => return Some(RESET_STREAM_FAILED),
            },
            _ = self.commands.recv() => return Some(RESET_FORWARD_CLOSED),
        };

        let _ = self.events.send((
            self.id,
            StreamEvent::Identified {
                forward: header.forward,
            },
        ));
        let port = match self.commands.recv().await {
            Some(StreamCommand::Connect { port }) => port,
            Some(StreamCommand::Reject) => return Some(RESET_UNKNOWN_FORWARD),
            Some(StreamCommand::Close) | None => return Some(RESET_FORWARD_CLOSED),
        };

        let mut tcp = tokio::select! {
            tcp = TcpStream::connect(("localhost", port)) => match tcp {
                Ok(tcp) => tcp,
                Err(_) => return Some(RESET_STREAM_FAILED),
            },
            _ = self.commands.recv() => return Some(RESET_FORWARD_CLOSED),
        };

        tokio::select! {
            result = copy_bidirectional(&mut self.quic, &mut tcp) => {
                result.err().map(|_| RESET_STREAM_FAILED)
            }
            _ = self.commands.recv() => Some(RESET_FORWARD_CLOSED),
        }
    }
}
