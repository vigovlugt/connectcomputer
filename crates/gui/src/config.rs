use std::{fs, io, path::PathBuf};

use connect_computer_core::{EndpointId, Port, data_dir};
use gpui_kit::{App, BorrowAppContext, Global};
use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "gui-config.json";

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub host: HostConfig,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HostConfig {
    pub ports: Vec<Port>,
    pub allowed: Vec<EndpointId>,
    pub allow_all: bool,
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
