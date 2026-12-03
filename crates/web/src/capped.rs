//! A connection that may wait and last only so long and send only so much. Slow
//! visitors, and ones who never finish asking, are cut off.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{Instant, Sleep, sleep};

/// `S` is the connection. `H` is dropped with it, giving back its place.
pub struct Capped<S, H> {
    stream: S,
    _held: H,
    /// When it is cut off.
    end: Pin<Box<Sleep>>,
    /// How long it gets to read our answer, from when we start it.
    to_read: Duration,
    answering: bool,
    bytes_left: usize,
}

impl<S: Unpin, H: Unpin> Capped<S, H> {
    /// It must ask, and we start to answer, within `to_ask`. It may send
    /// about `bytes`.
    pub fn new(
        stream: S,
        held: H,
        to_ask: Duration,
        to_read: Duration,
        bytes: usize,
    ) -> Capped<S, H> {
        Capped {
            stream,
            _held: held,
            end: Box::pin(sleep(to_ask)),
            to_read,
            answering: false,
            bytes_left: bytes,
        }
    }

    /// An error once its time is up. Until then, wakes the task at the end.
    fn check_time(&mut self, cx: &mut Context<'_>) -> io::Result<()> {
        match self.end.as_mut().poll(cx) {
            Poll::Ready(()) => Err(io::ErrorKind::TimedOut.into()),
            Poll::Pending => Ok(()),
        }
    }
}

impl<S: AsyncRead + Unpin, H: Unpin> AsyncRead for Capped<S, H> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        self.check_time(cx)?;
        if self.bytes_left == 0 {
            return Poll::Ready(Err(io::ErrorKind::QuotaExceeded.into()));
        }
        let before = buf.filled().len();
        let polled = Pin::new(&mut self.stream).poll_read(cx, buf);
        let read = buf.filled().len().saturating_sub(before);
        // The last read may go over a little: no more than one buffer.
        self.bytes_left = self.bytes_left.saturating_sub(read);
        polled
    }
}

impl<S: AsyncWrite + Unpin, H: Unpin> AsyncWrite for Capped<S, H> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        if !self.answering {
            self.answering = true;
            let end = Instant::now() + self.to_read;
            self.end.as_mut().reset(end);
        }
        self.check_time(cx)?;
        Pin::new(&mut self.stream).poll_write(cx, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.check_time(cx)?;
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.check_time(cx)?;
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}
