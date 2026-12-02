use std::path::PathBuf;

use iroh::endpoint::{BindError, ConnectError, ConnectingError, ConnectionError};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to bind endpoint")]
    Bind(#[from] BindError),
    #[error("failed to connect to computer")]
    Connect(#[from] ConnectError),
    #[error("failed to accept connection")]
    Accept(#[from] ConnectingError),
    #[error("connection to computer lost")]
    Connection(#[from] ConnectionError),
    #[error("handshake timed out")]
    HandshakeTimeout,
    #[error("client {0} is not in the allow list")]
    NotAllowed(iroh::EndpointId),
    #[error(
        "the host does not allow this computer to connect; ask the host to add this endpoint id to its allow list"
    )]
    NotAllowedByHost,
    #[error("i/o error")]
    Io(#[from] std::io::Error),
    #[error("failed to encode or decode message")]
    Postcard(#[from] postcard::Error),
    #[error("message is too large to send")]
    MessageTooLarge,
    #[error("port {0} was closed by the host")]
    PortClosed(crate::Port),
    #[error("failed to listen on 127.0.0.1:{port}")]
    Listen {
        port: u16,
        #[source]
        source: std::io::Error,
    },
    #[error("application not initialized; call bind() first")]
    NotInitialized,
    #[error("could not determine the user data directory")]
    NoDataDir,
    #[error("secret key file {0} is invalid (expected 32 bytes)")]
    InvalidSecretKey(PathBuf),
    #[error("failed to read or write secret key file {path}")]
    SecretKeyIo {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
