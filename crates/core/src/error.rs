use std::path::PathBuf;

use iroh::endpoint::{BindError, ConnectError, ConnectionError};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to bind endpoint")]
    Bind(#[from] BindError),
    #[error("failed to connect to computer")]
    Connect(#[from] ConnectError),
    #[error("connection to computer lost")]
    Connection(#[from] ConnectionError),
    #[error("i/o error")]
    Io(#[from] std::io::Error),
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
