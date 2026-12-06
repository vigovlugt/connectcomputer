use std::io;

use futures_util::StreamExt;
use iroh::endpoint::RecvStream;
use serde::{Serialize, de::DeserializeOwned};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio_util::codec::{FramedRead, LengthDelimitedCodec};

use crate::{Error, Result};

pub(crate) type MessageReader = FramedRead<RecvStream, LengthDelimitedCodec>;

pub(crate) fn message_reader(recv: RecvStream) -> MessageReader {
    let codec = LengthDelimitedCodec::builder()
        .length_field_length(2)
        .new_codec();
    FramedRead::new(recv, codec)
}

pub(crate) async fn next_message<T: DeserializeOwned>(reader: &mut MessageReader) -> Result<T> {
    let frame = reader
        .next()
        .await
        .ok_or(io::Error::from(io::ErrorKind::UnexpectedEof))??;
    Ok(postcard::from_bytes(&frame)?)
}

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
