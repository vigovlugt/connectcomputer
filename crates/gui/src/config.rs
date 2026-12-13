use std::{
    fs, io,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use connectcomputer_core::{EndpointId, Port, PortMapping, data_dir};
use gpui_kit::{App, BorrowAppContext, Global};
use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "gui-config.json";
const RECENT_HOSTS: usize = 10;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub host: HostConfig,
    pub client: ClientConfig,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HostConfig {
    pub ports: Vec<Port>,
    pub allowed: Vec<EndpointId>,
    pub allow_all: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClientConfig {
    pub recent: Vec<RemoteConfig>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct RemoteConfig {
    pub id: EndpointId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub mappings: Vec<PortMapping>,
    #[serde(default)]
    pub last_connected: u64,
}

impl ClientConfig {
    pub fn name(&self, id: EndpointId) -> Option<String> {
        self.recent
            .iter()
            .find(|remote| remote.id == id)
            .and_then(|remote| remote.name.clone())
    }

    pub fn mappings(&self, id: EndpointId) -> Vec<PortMapping> {
        self.recent
            .iter()
            .find(|remote| remote.id == id)
            .map(|remote| remote.mappings.clone())
            .unwrap_or_default()
    }
}

impl Global for Config {}

impl Config {
    fn path() -> Option<PathBuf> {
        data_dir().ok().map(|dir| dir.join(FILE_NAME))
    }

    fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                eprintln!("ignoring invalid {}: {error}", path.display());
                Self::default()
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                eprintln!("failed to read {}: {error}", path.display());
                Self::default()
            }
        }
    }

    fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        let result = path
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| {
                let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
                fs::write(&path, json)
            });
        if let Err(error) = result {
            eprintln!("failed to write {}: {error}", path.display());
        }
    }
}

pub fn init(cx: &mut App) {
    cx.set_global(Config::load());
}

pub fn update_host(host: HostConfig, cx: &mut App) {
    cx.update_global(|config: &mut Config, _| {
        config.host = host;
        config.save();
    });
}

pub fn update_remote(
    id: EndpointId,
    name: Option<String>,
    mappings: Vec<PortMapping>,
    cx: &mut App,
) {
    cx.update_global(|config: &mut Config, _| {
        let name = name.or_else(|| config.client.name(id));
        let recent = &mut config.client.recent;
        recent.retain(|remote| remote.id != id);
        recent.insert(
            0,
            RemoteConfig {
                id,
                name,
                mappings,
                last_connected: now(),
            },
        );
        recent.truncate(RECENT_HOSTS);
        config.save();
    });
}

pub fn forget_remote(id: EndpointId, cx: &mut App) {
    cx.update_global(|config: &mut Config, _| {
        config.client.recent.retain(|remote| remote.id != id);
        config.save();
    });
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}
