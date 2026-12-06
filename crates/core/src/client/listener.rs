use std::net::{Ipv4Addr, SocketAddr};

use tokio::{net::TcpListener, task::JoinHandle, time::sleep};

use crate::{Error, Forward, Result, shared::constants::ACCEPT_RETRY_DELAY};

pub(super) struct Listener {
    pub(super) forward: Forward,
    pub(super) local_addr: SocketAddr,
    task: JoinHandle<()>,
}

impl Listener {
    pub(super) async fn bind(forward: Forward, local_port: u16) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, local_port))
            .await
            .map_err(|source| Error::Listen {
                port: local_port,
                source,
            })?;
        let local_addr = listener.local_addr()?;
        let task = tokio::spawn(accept_loop(listener));
        Ok(Self {
            forward,
            local_addr,
            task,
        })
    }

    pub(super) async fn stop(mut self) {
        self.task.abort();
        let _ = (&mut self.task).await;
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn accept_loop(listener: TcpListener) {
    loop {
        if listener.accept().await.is_err() {
            sleep(ACCEPT_RETRY_DELAY).await;
        }
    }
}
