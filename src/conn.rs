use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Instant;

use hyper::rt::{Read as HyperRead, ReadBufCursor, Write as HyperWrite};
use hyper::Uri;
use hyper_util::client::legacy::connect::{Connected, Connection, HttpConnector};
use hyper_util::rt::TokioIo;
use parking_lot::Mutex;
use tokio::net::TcpStream;
use tower_service::Service;

type ConnectorError = <HttpConnector as Service<Uri>>::Error;

pub struct ConnTracker {
    start_time: Instant,
    active: i64,
    max: i64,
    total_conn_ns: i64,
    last_update: Instant,
}

impl ConnTracker {
    pub fn new(start: Instant) -> Self {
        Self {
            start_time: start,
            active: 0,
            max: 0,
            total_conn_ns: 0,
            last_update: start,
        }
    }

    fn accumulate(&mut self, now: Instant) {
        self.total_conn_ns += self.active * now.duration_since(self.last_update).as_nanos() as i64;
        self.last_update = now;
    }

    pub fn incr(&mut self) {
        let now = Instant::now();
        self.accumulate(now);
        self.active += 1;
        if self.active > self.max {
            self.max = self.active;
        }
    }

    pub fn decr(&mut self) {
        let now = Instant::now();
        self.accumulate(now);
        if self.active > 0 {
            self.active -= 1;
        }
    }

    pub fn finalize(&mut self, end: Instant) -> (f64, i64) {
        self.accumulate(end);
        let elapsed_ns = end.duration_since(self.start_time).as_nanos() as i64;
        let avg = if elapsed_ns > 0 {
            self.total_conn_ns as f64 / elapsed_ns as f64
        } else {
            0.0
        };
        (avg, self.max)
    }
}

pub type SharedConnTracker = Arc<Mutex<ConnTracker>>;

pub struct TrackedStream {
    inner: TokioIo<TcpStream>,
    tracker: SharedConnTracker,
    closed: AtomicBool,
}

impl TrackedStream {
    pub fn new(inner: TokioIo<TcpStream>, tracker: SharedConnTracker) -> Self {
        tracker.lock().incr();
        Self {
            inner,
            tracker,
            closed: AtomicBool::new(false),
        }
    }

    fn close_if_needed(&self) {
        if !self.closed.swap(true, Ordering::AcqRel) {
            self.tracker.lock().decr();
        }
    }
}

impl Drop for TrackedStream {
    fn drop(&mut self) {
        self.close_if_needed();
    }
}

impl HyperRead for TrackedStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: ReadBufCursor<'_>,
    ) -> Poll<Result<(), std::io::Error>> {
        Pin::new(&mut self.get_mut().inner).poll_read(cx, buf)
    }
}

impl HyperWrite for TrackedStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, std::io::Error>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), std::io::Error>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), std::io::Error>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[std::io::IoSlice<'_>],
    ) -> Poll<Result<usize, std::io::Error>> {
        Pin::new(&mut self.get_mut().inner).poll_write_vectored(cx, bufs)
    }
}

impl Connection for TrackedStream {
    fn connected(&self) -> Connected {
        self.inner.connected()
    }
}

#[derive(Clone)]
pub struct TrackingConnector {
    inner: HttpConnector,
    tracker: SharedConnTracker,
}

impl TrackingConnector {
    pub fn new(tracker: SharedConnTracker) -> Self {
        let mut inner = HttpConnector::new();
        inner.set_nodelay(true);
        Self { inner, tracker }
    }
}

impl Service<Uri> for TrackingConnector {
    type Response = TrackedStream;
    type Error = ConnectorError;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, dst: Uri) -> Self::Future {
        let tracker = Arc::clone(&self.tracker);
        let fut = self.inner.call(dst);
        Box::pin(async move {
            let stream = fut.await?;
            Ok(TrackedStream::new(stream, tracker))
        })
    }
}
