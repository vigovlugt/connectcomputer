use std::{
    fs, io,
    path::{Path, PathBuf},
};

use iroh::SecretKey;

use crate::{Error, Result};

const APP_DIR: &str = "connect-computer";
const FILE_NAME: &str = "endpoint-key";

/// Default location of the secret key, based on the user data directory:
/// - Linux: `$XDG_DATA_HOME/connect-computer/endpoint-key` or `~/.local/share/connect-computer/endpoint-key`
/// - macOS: `~/Library/Application Support/connect-computer/endpoint-key`
/// - Windows: `%APPDATA%\connect-computer\endpoint-key` (e.g. `C:\Users\<user>\AppData\Roaming\connect-computer\endpoint-key`)
pub fn default_path() -> Result<PathBuf> {
    let dir = dirs::data_dir().ok_or(Error::NoDataDir)?;
    Ok(dir.join(APP_DIR).join(FILE_NAME))
}

pub fn load(path: Option<&Path>) -> Result<SecretKey> {
    match path {
        Some(path) => load_or_create(path),
        None => load_or_create(&default_path()?),
    }
}

pub fn load_or_create(path: &Path) -> Result<SecretKey> {
    match fs::read(path) {
        Ok(bytes) => {
            let bytes: [u8; 32] = bytes
                .try_into()
                .map_err(|_| Error::InvalidSecretKey(path.to_owned()))?;
            Ok(SecretKey::from_bytes(&bytes))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            let key = SecretKey::generate();
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|source| Error::SecretKeyIo {
                    path: path.to_owned(),
                    source,
                })?;
            }
            fs::write(path, key.to_bytes()).map_err(|source| Error::SecretKeyIo {
                path: path.to_owned(),
                source,
            })?;
            Ok(key)
        }
        Err(source) => Err(Error::SecretKeyIo {
            path: path.to_owned(),
            source,
        }),
    }
}
