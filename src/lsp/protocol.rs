//! Minimal LSP stdio framing: `Content-Length: N\r\n\r\n<utf-8 json>`.

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Headers are tiny; anything larger is a broken or hostile peer.
const MAX_HEADER_BYTES: usize = 8 * 1024;
/// One response larger than this is treated as a protocol failure.
const MAX_CONTENT_BYTES: usize = 64 * 1024 * 1024;

/// Read one frame. Returns `Ok(None)` on clean EOF.
pub async fn read_frame<R>(reader: &mut R) -> std::io::Result<Option<Vec<u8>>>
where
    R: AsyncBufRead + Unpin,
{
    let mut content_length: Option<usize> = None;
    let mut header_bytes = 0usize;

    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).await?;
        if read == 0 {
            return Ok(None);
        }
        header_bytes += read;
        if header_bytes > MAX_HEADER_BYTES {
            return Err(invalid_data("LSP header too large"));
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse::<usize>().ok();
            }
        }
    }

    let length = content_length.ok_or_else(|| invalid_data("missing Content-Length"))?;
    if length > MAX_CONTENT_BYTES {
        return Err(invalid_data("LSP frame too large"));
    }

    let mut payload = vec![0u8; length];
    reader.read_exact(&mut payload).await?;
    Ok(Some(payload))
}

/// Write one frame and flush it.
pub async fn write_frame<W>(writer: &mut W, payload: &[u8]) -> std::io::Result<()>
where
    W: AsyncWrite + Unpin,
{
    writer.write_all(format!("Content-Length: {}\r\n\r\n", payload.len()).as_bytes()).await?;
    writer.write_all(payload).await?;
    writer.flush().await
}

fn invalid_data(message: &'static str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message)
}
