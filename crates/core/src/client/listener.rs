use std::{
    collections::HashMap,
    mem,
    net::{Ipv4Addr, SocketAddr},
};

use iroh::endpoint::Connection;
use tokio::{net::TcpListener, sync::mpsc, task::JoinHandle, time::sleep};

use super::stream::{self, StreamEvent, StreamHandle};
use crate::{Error, Forward, Result, shared::constants::ACCEPT_RETRY_DELAY};

enum ListenerCommand {
    Stop,
}

pub(super) enum ListenerEvent {
    StreamOpened {
        peer: SocketAddr,
    },
    StreamClosed {
        peer: SocketAddr,
        error: Option<Error>,
    },
}

pub(super) struct ListenerHandle {
    pub(super) forward: Forward,
    pub(super) local_addr: SocketAddr,
    commands: mpsc::UnboundedSender<ListenerCommand>,
    task: JoinHandle<()>,
}

impl ListenerHandle {
    pub(super) async fn stop(self) {
        let _ = self.commands.send(ListenerCommand::Stop);
        let _ = self.task.await;
    }
}

pub(super) async fn spawn(
    forward: Forward,
    local_port: u16,
    connection: Connection,
    events: mpsc::UnboundedSender<(Forward, ListenerEvent)>,
) -> Result<ListenerHandle> {
    let tcp_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, local_port))
        .await
        .map_err(|source| Error::Listen {
            port: local_port,
            source,
        })?;
    let local_addr = tcp_listener.local_addr()?;
    let (commands_tx, commands) = mpsc::unbounded_channel();
    let (stream_events_tx, stream_events) = mpsc::unbounded_channel();
    let listener = Listener {
        tcp_listener,
        forward,
        connection,
        events,
        commands,
        streams: HashMap::new(),
        stream_events_tx,
        stream_events,
    };
    Ok(ListenerHandle {
        forward,
        local_addr,
        commands: commands_tx,
        task: tokio::spawn(listener.run()),
    })
}

struct Listener {
    tcp_listener: TcpListener,
    forward: Forward,
    connection: Connection,
    events: mpsc::UnboundedSender<(Forward, ListenerEvent)>,
    commands: mpsc::UnboundedReceiver<ListenerCommand>,
    streams: HashMap<SocketAddr, StreamHandle>,
    stream_events_tx: mpsc::UnboundedSender<(SocketAddr, StreamEvent)>,
    stream_events: mpsc::UnboundedReceiver<(SocketAddr, StreamEvent)>,
}

impl Listener {
    async fn run(mut self) {
        loop {
            tokio::select! {
                accepted = self.tcp_listener.accept() => match accepted {
                    Ok((tcp, peer)) => {
                        let stream = stream::spawn(
                            self.connection.clone(),
                            self.forward.id,
                            tcp,
                            peer,
                            self.stream_events_tx.clone(),
                        );
                        self.streams.insert(peer, stream);
                    }
                    Err(_) => sleep(ACCEPT_RETRY_DELAY).await,
                },
                Some((peer, event)) = self.stream_events.recv() => {
                    self.handle_stream_event(peer, event);
                }
                command = self.commands.recv() => match command {
                    Some(ListenerCommand::Stop) | None => break,
                },
            }
        }

        for stream in mem::take(&mut self.streams).into_values() {
            stream.close().await;
        }
        while let Ok((peer, event)) = self.stream_events.try_recv() {
            self.handle_stream_event(peer, event);
        }
    }

    fn handle_stream_event(&mut self, peer: SocketAddr, event: StreamEvent) {
        let event = match event {
            StreamEvent::Opened => ListenerEvent::StreamOpened { peer },
            StreamEvent::Closed { error } => {
                self.streams.remove(&peer);
                ListenerEvent::StreamClosed { peer, error }
            }
        };
        let _ = self.events.send((self.forward, event));
    }
}
