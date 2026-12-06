use serde::{Serialize, de::DeserializeOwned};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{Error, Result};

pub(crate) async fn write_message<T: Serialize>(
    writer: &mut (impl AsyncWrite + Unpin),
    message: &T,
) -> Result<()> {
    let bytes = postcard::to_allocvec(message)?;
    let len = u16::try_from(bytes.len()).map_err(|_| Error::MessageTooLarge)?;
    writer.write_u16(len).await?;
    writer.write_all(&bytes).await?;
    Ok(())
}

pub(crate) async fn read_message<T: DeserializeOwned>(
    reader: &mut (impl AsyncRead + Unpin),
) -> Result<T> {
    let len = reader.read_u16().await?;
    let mut bytes = vec![0; len.into()];
    reader.read_exact(&mut bytes).await?;
    Ok(postcard::from_bytes(&bytes)?)
}
