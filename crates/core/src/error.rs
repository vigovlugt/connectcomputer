use std::path::PathBuf;

use iroh::endpoint::{
    BindError, ConnectError, ConnectingError, ConnectionError, TransportErrorCode,
};

const TLS_ALERT_NO_APPLICATION_PROTOCOL: u8 = 120;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to bind endpoint")]
    Bind(#[from] BindError),
    #[error("failed to connect to computer")]
    Connect(#[source] ConnectError),
    #[error("failed to accept connection")]
    Accept(#[source] ConnectingError),
    #[error("connection to computer lost")]
    Connection(#[source] ConnectionError),
    #[error(
        "the other computer is running a different version of connectcomputer; make sure both computers run the same version"
    )]
    VersionMismatch,
    #[error("the other computer did not respond in time; make sure it is hosting")]
    HandshakeTimeout,
    #[error("the host is not running")]
    HostStopped,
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
    #[error("failed to listen on 127.0.0.1:{port}")]
    Listen {
        port: u16,
        #[source]
        source: std::io::Error,
    },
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

impl From<ConnectError> for Error {
    fn from(error: ConnectError) -> Self {
        let connection_error = match &error {
            ConnectError::Connecting {
                source: ConnectingError::ConnectionError { source, .. },
                ..
            } => Some(source),
            ConnectError::Connection { source, .. } => Some(source),
            _ => None,
        };
        if connection_error.is_some_and(is_version_mismatch) {
            Error::VersionMismatch
        } else {
            Error::Connect(error)
        }
    }
}

impl From<ConnectingError> for Error {
    fn from(error: ConnectingError) -> Self {
        match &error {
            ConnectingError::ConnectionError { source, .. } if is_version_mismatch(source) => {
                Error::VersionMismatch
            }
            _ => Error::Accept(error),
        }
    }
}

impl From<ConnectionError> for Error {
    fn from(error: ConnectionError) -> Self {
        if is_version_mismatch(&error) {
            Error::VersionMismatch
        } else {
            Error::Connection(error)
        }
    }
}

fn is_version_mismatch(error: &ConnectionError) -> bool {
    let code = TransportErrorCode::crypto(TLS_ALERT_NO_APPLICATION_PROTOCOL);
    match error {
        ConnectionError::ConnectionClosed(close) => close.error_code == code,
        ConnectionError::TransportError(error) => error.code == code,
        _ => false,
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
