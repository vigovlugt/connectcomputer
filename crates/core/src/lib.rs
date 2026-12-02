use std::{collections::HashSet, fmt, path::Path, time::Duration};

use iroh::{
    Endpoint,
    endpoint::{RecvStream, SendStream, VarInt, presets},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, copy_bidirectional, join},
    net::TcpStream,
};

mod client;
mod error;
mod host;
pub mod secret_key;

pub use client::{Client, ClientEvent, ClientSession, PortMapping};
pub use error::{Error, Result};
pub use host::{Host, HostEvent, HostSession, IncomingClient};
pub use iroh::{EndpointId, endpoint::StreamId};

pub const ALPN: &[u8] = b"connect-computer/1";

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const EVENT_CAPACITY: usize = 1024;
const STREAM_FAILED: VarInt = VarInt::from_u32(1);
const PORT_CLOSED: VarInt = VarInt::from_u32(2);
const CLOSE_NOT_ALLOWED: VarInt = VarInt::from_u32(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Protocol {
    Tcp,
    Udp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Port {
    pub number: u16,
    pub protocol: Protocol,
}

impl fmt::Display for Port {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let protocol = match self.protocol {
            Protocol::Tcp => "tcp",
            Protocol::Udp => "udp",
        };
        write!(f, "{}/{}", self.number, protocol)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ClientInfo {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostInfo {
    pub ports: Vec<Port>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamInfo {
    pub port: Port,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Traffic {
    pub sent: u64,
    pub received: u64,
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

    pub fn host(&self, ports: Vec<Port>, allowed: Option<HashSet<EndpointId>>) -> Result<Host> {
        Ok(Host::new(
            self.endpoint()?.clone(),
            HostInfo { ports },
            allowed,
        ))
    }

    pub fn client(&self) -> Result<Client> {
        Ok(Client::new(self.endpoint()?.clone()))
    }

    pub async fn close(&self) {
        if let Some(endpoint) = &self.endpoint {
            endpoint.close().await;
        }
    }

    pub fn endpoint(&self) -> Result<&Endpoint> {
        self.endpoint.as_ref().ok_or(Error::NotInitialized)
    }
}

async fn write_message<T: Serialize>(
    writer: &mut (impl AsyncWrite + Unpin),
    message: &T,
) -> Result<()> {
    let bytes = postcard::to_allocvec(message)?;
    let len = u16::try_from(bytes.len()).map_err(|_| Error::MessageTooLarge)?;
    writer.write_u16(len).await?;
    writer.write_all(&bytes).await?;
    Ok(())
}

async fn read_message<T: DeserializeOwned>(reader: &mut (impl AsyncRead + Unpin)) -> Result<T> {
    let len = reader.read_u16().await?;
    let mut bytes = vec![0; len.into()];
    reader.read_exact(&mut bytes).await?;
    Ok(postcard::from_bytes(&bytes)?)
}

async fn copy_stream(
    send: &mut SendStream,
    recv: &mut RecvStream,
    tcp: &mut TcpStream,
) -> Result<Traffic> {
    let mut quic = join(recv, send);
    match copy_bidirectional(&mut quic, tcp).await {
        Ok((received, sent)) => Ok(Traffic { sent, received }),
        Err(error) => {
            let _ = quic.writer_mut().reset(STREAM_FAILED);
            Err(error.into())
        }
    }
}
