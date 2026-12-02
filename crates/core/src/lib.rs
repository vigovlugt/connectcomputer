use std::path::Path;

use iroh::{Endpoint, endpoint::presets};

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

    pub async fn host(&self, _port: u16, _protocol: Protocol) -> Result<()> {
        let endpoint = self.endpoint()?;
        endpoint.online().await;
        while let Some(incoming) = endpoint.accept().await {
            tokio::spawn(async move {
                if let Ok(connection) = incoming.await {
                    connection.closed().await;
                }
            });
        }
        Ok(())
    }

    pub async fn connect(&self, computer_id: EndpointId) -> Result<()> {
        let connection = self.endpoint()?.connect(computer_id, ALPN).await?;
        connection.closed().await;
        Ok(())
    }

    pub fn endpoint(&self) -> Result<&Endpoint> {
        self.endpoint.as_ref().ok_or(Error::NotInitialized)
    }
}
