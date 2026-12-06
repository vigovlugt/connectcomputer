use std::path::PathBuf;

use crate::{Error, Result};

const APP_DIR: &str = "connect-computer";

pub fn data_dir() -> Result<PathBuf> {
    let dir = dirs::data_dir().ok_or(Error::NoDataDir)?;
    Ok(dir.join(APP_DIR))
}
