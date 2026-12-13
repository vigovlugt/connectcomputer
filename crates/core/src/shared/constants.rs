use std::time::Duration;

pub const ALPN: &[u8] = b"connectcomputer/3";

pub(crate) const MAX_NAME_CHARS: usize = 64;
pub(crate) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const EVENT_CAPACITY: usize = 1024;
pub(crate) const PATH_POLL_INTERVAL: Duration = Duration::from_secs(1);
pub(crate) const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);
