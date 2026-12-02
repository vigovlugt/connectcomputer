use std::path::Path;

use iroh::{Endpoint, endpoint::presets};
use tokio::{
    io::{copy_bidirectional, join},
    net::{TcpListener, TcpStream},
};

mod error;
pub mod secret_key;

pub use error::{Error, Result};
pub use iroh::EndpointId;

pub const ALPN: &[u8] = b"connect-computer/0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Tcp,
    Udp,
}

#[derive(Default)]
pub struct Application {
    endpoint: Option<Endpoint>,
}

impl Application {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn bind(&mut self, endpoint_key_file: Option<&Path>) -> Result<()> {
        let secret_key = match endpoint_key_file {
            Some(path) => secret_key::load_or_create(path)?,
            None => secret_key::load_or_create(&secret_key::default_path()?)?,
        };
        let endpoint = Endpoint::builder(presets::N0)
            .secret_key(secret_key)
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await?;
        self.endpoint = Some(endpoint);
        Ok(())
    }

    pub async fn online(&self) -> Result<()> {
        self.endpoint()?.online().await;
        Ok(())
    }

    pub async fn host(&self, port: u16, _protocol: Protocol) -> Result<()> {
        let endpoint = self.endpoint()?;
        endpoint.online().await;
        while let Some(incoming) = endpoint.accept().await {
            tokio::spawn(async move {
                let Ok(connection) = incoming.await else {
                    return;
                };
                while let Ok((send, recv)) = connection.accept_bi().await {
                    tokio::spawn(async move {
                        let mut tcp = TcpStream::connect(("localhost", port)).await?;
                        copy_bidirectional(&mut join(recv, send), &mut tcp).await?;
                        Ok::<_, Error>(())
                    });
                }
            });
        }
        Ok(())
    }

    pub async fn connect(&self, computer_id: EndpointId) -> Result<()> {
        let connection = self.endpoint()?.connect(computer_id, ALPN).await?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        println!("listening on {}", listener.local_addr()?);
        loop {
            let (mut tcp, _) = listener.accept().await?;
            let (send, recv) = connection.open_bi().await?;
            tokio::spawn(async move {
                copy_bidirectional(&mut join(recv, send), &mut tcp).await?;
                Ok::<_, Error>(())
            });
        }
    }

    pub fn endpoint(&self) -> Result<&Endpoint> {
        self.endpoint.as_ref().ok_or(Error::NotInitialized)
    }
}
