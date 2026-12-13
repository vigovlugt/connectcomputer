use std::{fmt, time::Duration};

use iroh::endpoint::Connection;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PathKind {
    Direct,
    Relayed,
}

impl fmt::Display for PathKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PathKind::Direct => "Direct",
            PathKind::Relayed => "Relayed",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ConnectionPath {
    pub kind: PathKind,
    pub latency: Duration,
}

impl ConnectionPath {
    pub(crate) fn current(connection: &Connection) -> Option<Self> {
        let paths = connection.paths();
        let path = paths.iter().find(|path| path.is_selected())?;
        let kind = if path.is_relay() {
            PathKind::Relayed
        } else {
            PathKind::Direct
        };
        let millis = path.rtt().as_millis().try_into().unwrap_or(u64::MAX);
        Some(Self {
            kind,
            latency: Duration::from_millis(millis),
        })
    }
}

impl fmt::Display for ConnectionPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.latency.as_millis() {
            0 => write!(f, "{} · <1 ms", self.kind),
            millis => write!(f, "{} · {millis} ms", self.kind),
        }
    }
}
