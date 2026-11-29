//! Buffered protocol I/O with hard limits on what a client can make us hold.

use std::io;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

const READ_CHUNK: usize = 16 * 1024;
/// RFC 4954 allows authentication lines of up to this length.
pub(crate) const MAX_LINE: usize = 12_288;

#[derive(Debug, thiserror::Error)]
pub(crate) enum WireError {
    #[error("timed out")]
    TimedOut,
    #[error("line too long")]
    LineTooLong,
    #[error("connection closed by peer")]
    Closed,
    #[error(transparent)]
    Io(#[from] io::Error),
}

pub(crate) struct Wire<S> {
    stream: S,
    buffer: Vec<u8>,
    /// Bytes of `buffer` already consumed.
    consumed: usize,
    timeout: Duration,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Wire<S> {
    pub(crate) fn new(stream: S, timeout: Duration) -> Self {
        Self {
            stream,
            buffer: Vec::with_capacity(READ_CHUNK),
            consumed: 0,
            timeout,
        }
    }

    /// Unconsumed input.
    pub(crate) fn pending(&self) -> &[u8] {
        self.buffer.get(self.consumed..).unwrap_or_default()
    }

    pub(crate) fn consume(&mut self, count: usize) {
        self.consumed = (self.consumed + count).min(self.buffer.len());
    }

    /// Reads more input, waiting at most the idle timeout.
    pub(crate) async fn fill(&mut self) -> Result<(), WireError> {
        // Discard what has been consumed so the buffer does not grow forever.
        self.buffer.drain(..self.consumed);
        self.consumed = 0;
        let mut chunk = [0_u8; READ_CHUNK];
        let read = tokio::time::timeout(self.timeout, self.stream.read(&mut chunk))
            .await
            .map_err(|_| WireError::TimedOut)??;
        if read == 0 {
            return Err(WireError::Closed);
        }
        self.buffer
            .extend_from_slice(chunk.get(..read).unwrap_or_default());
        Ok(())
    }

    /// The next `CRLF`-terminated line, without its terminator. Safe to cancel:
    /// partial input stays buffered.
    pub(crate) async fn read_line(&mut self) -> Result<Vec<u8>, WireError> {
        let mut searched = 0;
        loop {
            let pending = self.pending();
            if let Some(end) = find_crlf(pending, searched) {
                if end > MAX_LINE {
                    return Err(WireError::LineTooLong);
                }
                let line = pending.get(..end).unwrap_or_default().to_vec();
                self.consume(end + 2);
                return Ok(line);
            }
            if pending.len() > MAX_LINE {
                return Err(WireError::LineTooLong);
            }
            // The last byte may be the `\r` of a terminator still arriving.
            searched = pending.len().saturating_sub(1);
            self.fill().await?;
        }
    }

    pub(crate) async fn send(&mut self, data: &str) -> Result<(), WireError> {
        let write = async {
            self.stream.write_all(data.as_bytes()).await?;
            self.stream.flush().await
        };
        tokio::time::timeout(self.timeout, write)
            .await
            .map_err(|_| WireError::TimedOut)??;
        Ok(())
    }

    /// Closes the write side so the peer sees a clean end of stream.
    pub(crate) async fn close(&mut self) {
        // The peer may already have gone away, which is fine.
        let _ = tokio::time::timeout(Duration::from_secs(2), self.stream.shutdown()).await;
    }
}

/// Position of the first `\r\n` at or after `from`.
pub(crate) fn find_crlf(data: &[u8], from: usize) -> Option<usize> {
    data.get(from..)?
        .windows(2)
        .position(|pair| pair == b"\r\n")
        .map(|position| position + from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire(stream: tokio::io::DuplexStream) -> Wire<tokio::io::DuplexStream> {
        Wire::new(stream, Duration::from_secs(5))
    }

    #[tokio::test]
    async fn reads_lines_split_across_packets() {
        let (mut client, server) = tokio::io::duplex(64);
        let mut wire = wire(server);
        let writer = tokio::spawn(async move {
            for piece in ["EH", "LO a\r", "\nNOOP\r\nbare\nline\r\n"] {
                client.write_all(piece.as_bytes()).await.unwrap();
                tokio::task::yield_now().await;
            }
            client
        });
        assert_eq!(wire.read_line().await.unwrap(), b"EHLO a");
        assert_eq!(wire.read_line().await.unwrap(), b"NOOP");
        // A bare line feed does not end a line.
        assert_eq!(wire.read_line().await.unwrap(), b"bare\nline");
        drop(writer.await.unwrap());
        assert!(matches!(wire.read_line().await, Err(WireError::Closed)));
    }

    #[tokio::test]
    async fn rejects_endless_lines() {
        let (mut client, server) = tokio::io::duplex(1 << 20);
        let mut wire = wire(server);
        client.write_all(&vec![b'a'; MAX_LINE + 10]).await.unwrap();
        assert!(matches!(
            wire.read_line().await,
            Err(WireError::LineTooLong)
        ));
    }
}
