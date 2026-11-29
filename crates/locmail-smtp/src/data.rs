//! Receiving the body of a message after `DATA`.
//!
//! The message ends only at `<CR><LF>.<CR><LF>`. Bare line feeds and carriage
//! returns are ordinary content and can never terminate a message, which is the
//! ambiguity SMTP smuggling relies on.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::wire::{Wire, WireError, find_crlf};

const KIB: usize = 1024;
/// After the limit is exceeded, this much more is read so the client can be
/// told why; beyond it the connection is dropped.
const DRAIN_ALLOWANCE: usize = 4 * 1024 * 1024;
const BUDGET_WAIT: Duration = Duration::from_secs(20);

pub(crate) fn budget_permits(bytes: usize) -> usize {
    bytes
        .div_ceil(KIB)
        .min(Semaphore::MAX_PERMITS)
        .min(u32::MAX as usize)
}

pub(crate) enum Received {
    Message {
        raw: Vec<u8>,
        /// Holds the memory reservation until the message has been stored.
        reservation: Reservation,
    },
    TooLarge,
    /// The global memory budget stayed exhausted.
    NoCapacity,
}

pub(crate) struct Reservation(Option<OwnedSemaphorePermit>);

struct Collector {
    raw: Vec<u8>,
    limit: usize,
    /// Message bytes seen, including any that were discarded.
    seen: usize,
    budget: Arc<Semaphore>,
    reserved: Reservation,
    reserved_kib: usize,
    failure: Option<Failure>,
}

#[derive(Clone, Copy)]
enum Failure {
    TooLarge,
    NoCapacity,
}

impl Collector {
    async fn push(&mut self, bytes: &[u8]) -> Result<(), WireError> {
        self.seen = self.seen.saturating_add(bytes.len());
        if self.seen > self.limit.saturating_add(DRAIN_ALLOWANCE) {
            return Err(WireError::LineTooLong);
        }
        if self.failure.is_some() {
            return Ok(());
        }
        if self.seen > self.limit {
            self.fail(Failure::TooLarge);
            return Ok(());
        }
        let needed = (self.raw.len() + bytes.len()).div_ceil(KIB);
        if needed > self.reserved_kib {
            let Ok(extra) = u32::try_from(needed - self.reserved_kib) else {
                self.fail(Failure::TooLarge);
                return Ok(());
            };
            // Waiting stops reading from the socket, which makes TCP push back
            // on the sender.
            let acquired = tokio::time::timeout(
                BUDGET_WAIT,
                Arc::clone(&self.budget).acquire_many_owned(extra),
            )
            .await;
            let Ok(Ok(permit)) = acquired else {
                self.fail(Failure::NoCapacity);
                return Ok(());
            };
            match &mut self.reserved.0 {
                Some(existing) => existing.merge(permit),
                None => self.reserved.0 = Some(permit),
            }
            self.reserved_kib = needed;
        }
        self.raw.extend_from_slice(bytes);
        Ok(())
    }

    fn fail(&mut self, failure: Failure) {
        self.failure = Some(failure);
        self.raw = Vec::new();
        self.reserved = Reservation(None);
    }

    fn finish(self) -> Received {
        match self.failure {
            Some(Failure::TooLarge) => Received::TooLarge,
            Some(Failure::NoCapacity) => Received::NoCapacity,
            None => Received::Message {
                raw: self.raw,
                reservation: self.reserved,
            },
        }
    }
}

/// Reads one dot-terminated message, removing transparency dots.
pub(crate) async fn receive<S: AsyncRead + AsyncWrite + Unpin>(
    wire: &mut Wire<S>,
    limit: usize,
    budget: Arc<Semaphore>,
) -> Result<Received, WireError> {
    let mut collector = Collector {
        raw: Vec::new(),
        limit,
        seen: 0,
        budget,
        reserved: Reservation(None),
        reserved_kib: 0,
        failure: None,
    };
    // `DATA` itself ended with CRLF, so we start at the beginning of a line.
    let mut at_line_start = true;
    loop {
        let pending = wire.pending();
        if pending.is_empty() || (at_line_start && could_be_terminator(pending)) {
            wire.fill().await?;
            continue;
        }
        if at_line_start && pending.starts_with(b".\r\n") {
            wire.consume(3);
            return Ok(collector.finish());
        }
        // Transparency: a leading dot on any other line is removed.
        let skip = usize::from(at_line_start && pending.starts_with(b"."));
        let (take, ends_line) = match find_crlf(pending, 0) {
            Some(position) => (position + 2, true),
            // Keep a trailing `\r` until we know what follows it.
            None if pending.ends_with(b"\r") => (pending.len() - 1, false),
            None => (pending.len(), false),
        };
        if take == 0 {
            wire.fill().await?;
            continue;
        }
        let chunk = pending.get(skip..take).unwrap_or_default().to_vec();
        wire.consume(take);
        at_line_start = ends_line;
        collector.push(&chunk).await?;
    }
}

/// Whether more input is needed to tell if this line is the terminator.
fn could_be_terminator(pending: &[u8]) -> bool {
    pending.len() < 3 && b".\r\n".starts_with(pending)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt as _;

    /// Feeds `input` in pieces of `step` bytes.
    async fn run(input: &[u8], limit: usize, step: usize) -> Result<Received, WireError> {
        let (mut client, server) = tokio::io::duplex(1 << 16);
        let mut wire = Wire::new(server, Duration::from_secs(5));
        let input = input.to_vec();
        let writer = tokio::spawn(async move {
            for piece in input.chunks(step) {
                if client.write_all(piece).await.is_err() {
                    break;
                }
                tokio::task::yield_now().await;
            }
            client
        });
        let budget = Arc::new(Semaphore::new(budget_permits(limit)));
        let result = receive(&mut wire, limit, budget).await;
        drop(writer);
        result
    }

    async fn body(input: &str, step: usize) -> String {
        match run(input.as_bytes(), 1 << 20, step).await.unwrap() {
            Received::Message { raw, .. } => String::from_utf8(raw).unwrap(),
            _ => panic!("rejected"),
        }
    }

    #[tokio::test]
    async fn decodes_regardless_of_packet_boundaries() {
        let input = "Subject: x\r\n\r\n..leading dot\r\n.x\r\nmiddle . dot\r\n..\r\nend\r\n.\r\n";
        let expected = "Subject: x\r\n\r\n.leading dot\r\nx\r\nmiddle . dot\r\n.\r\nend\r\n";
        for step in [1, 2, 3, 5, 7, 1000] {
            assert_eq!(body(input, step).await, expected, "step {step}");
        }
    }

    #[tokio::test]
    async fn only_crlf_dot_crlf_terminates() {
        // Classic smuggling sequences must stay part of the message.
        for sequence in ["\n.\n", "\n.\r\n", "\r.\r", "\r\n.\n", "\r\n.\r"] {
            let input = format!("a{sequence}MAIL FROM:<evil@x>\r\nb\r\n.\r\n");
            for step in [1, 4, 100] {
                let output = body(&input, step).await;
                assert!(output.contains("MAIL FROM:<evil@x>"), "{sequence:?}");
                assert!(output.ends_with("b\r\n"), "{sequence:?}");
            }
        }
    }

    #[tokio::test]
    async fn accepts_an_empty_message() {
        assert_eq!(body(".\r\n", 1).await, "");
    }

    #[tokio::test]
    async fn enforces_the_size_limit_but_consumes_the_message() {
        let input = format!("{}\r\n.\r\n", "a".repeat(5_000));
        assert!(matches!(
            run(input.as_bytes(), 1_000, 100).await.unwrap(),
            Received::TooLarge
        ));
    }

    #[tokio::test]
    async fn drops_clients_that_never_stop_sending() {
        let input = vec![b'a'; DRAIN_ALLOWANCE + 100_000];
        assert!(matches!(
            run(&input, 1_000, 64 * 1024).await,
            Err(WireError::LineTooLong)
        ));
    }

    #[tokio::test]
    async fn releases_the_memory_budget() {
        let (mut client, server) = tokio::io::duplex(1 << 16);
        let mut wire = Wire::new(server, Duration::from_secs(5));
        client
            .write_all(format!("{}\r\n.\r\n", "a".repeat(8_000)).as_bytes())
            .await
            .unwrap();
        let budget = Arc::new(Semaphore::new(100));
        let received = receive(&mut wire, 1 << 20, Arc::clone(&budget))
            .await
            .unwrap();
        assert!(budget.available_permits() < 100);
        drop(received);
        assert_eq!(budget.available_permits(), 100);
    }
}
