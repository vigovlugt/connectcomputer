use std::io;

use futures_util::StreamExt;
use iroh::{EndpointId, endpoint::RecvStream};
use serde::{Serialize, de::DeserializeOwned};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio_util::codec::{FramedRead, LengthDelimitedCodec};

use crate::{Error, Result, shared::constants::MAX_NAME_CHARS};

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

pub(crate) fn sanitize_name(name: &str, id: EndpointId) -> String {
    let name: String = name
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect();
    let name: String = name.trim().chars().take(MAX_NAME_CHARS).collect();
    let name = name.trim_end();
    if name.is_empty() {
        id.fmt_short().to_string()
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;

    use super::*;

    fn id() -> EndpointId {
        SecretKey::from_bytes(&[7; 32]).public()
    }

    #[test]
    fn keeps_normal_names() {
        assert_eq!(sanitize_name("bobs-laptop", id()), "bobs-laptop");
    }

    #[test]
    fn strips_control_characters() {
        assert_eq!(sanitize_name("evil\x1b[31mname\x07", id()), "evil[31mname");
    }

    #[test]
    fn collapses_whitespace_and_trims() {
        assert_eq!(sanitize_name("  my\tpc\n ", id()), "my pc");
    }

    #[test]
    fn truncates_long_names() {
        let name = "é".repeat(MAX_NAME_CHARS + 10);
        assert_eq!(sanitize_name(&name, id()).chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn falls_back_to_short_id() {
        assert_eq!(sanitize_name(" \x1b\n", id()), id().fmt_short().to_string());
    }
}
