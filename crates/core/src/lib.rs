mod client;
mod computer;
mod data_dir;
mod error;
mod host;
pub mod secret_key;
mod shared;
pub mod update;

pub use client::{Client, ClientEvent, ClientHandle, PortMapping};
pub use computer::Computer;
pub use data_dir::data_dir;
pub use error::{Error, Result};
pub use host::{Host, HostEvent, HostHandle};
pub use iroh::EndpointId;
pub use shared::{
    constants::ALPN,
    path::{ConnectionPath, PathKind},
    protocol::{Forward, ForwardId, HostInfo, Peer, Port, Protocol},
};
