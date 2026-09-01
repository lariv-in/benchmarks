use std::io::Read;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use bytes::Bytes;
use flate2::read::GzDecoder;
use http_body_util::{BodyExt, Full};
use hyper::{Method, Request, StatusCode, Uri};
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;

use crate::conn::{SharedConnTracker, TrackingConnector};
use crate::metrics::{RpsBuckets, SharedMetrics, WorkerMetrics};

pub type HttpClient = Client<TrackingConnector, Full<Bytes>>;

pub fn build_client(num_workers: usize, tracker: SharedConnTracker) -> HttpClient {
    let connector = TrackingConnector::new(tracker);
    Client::builder(TokioExecutor::new())
        .pool_idle_timeout(Duration::from_secs(300))
        .pool_max_idle_per_host(num_workers.max(1))
        .build(connector)
}

pub struct RequestResult {
    pub status: StatusCode,
    pub body: Option<Vec<u8>>,
}

pub async fn do_request(
    client: &HttpClient,
    method: Method,
    url: &str,
    body: Option<&[u8]>,
    is_json: bool,
    metrics: &SharedMetrics,
    bench_start: Instant,
    rps_buckets: &RpsBuckets,
) -> RequestResult {
    let uri: Uri = match url.parse() {
        Ok(uri) => uri,
        Err(_) => {
            metrics.errors.fetch_add(1, Ordering::Relaxed);
            return RequestResult {
                status: StatusCode::from_u16(0).unwrap(),
                body: None,
            };
        }
    };

    let body_bytes = body.map(Bytes::copy_from_slice).unwrap_or_default();
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header("Cookie", "environment=%7B%7D")
        .header("Accept-Encoding", "gzip");
    if is_json {
        request = request.header("Content-Type", "application/json");
    }
    let request = match request.body(Full::new(body_bytes.clone())) {
        Ok(req) => req,
        Err(_) => {
            metrics.errors.fetch_add(1, Ordering::Relaxed);
            return RequestResult {
                status: StatusCode::from_u16(0).unwrap(),
                body: None,
            };
        }
    };

    let bytes_sent = estimate_request_bytes(&request, body.as_ref().map(|b| b.len()).unwrap_or(0));

    let start = Instant::now();
    let response = match client.request(request).await {
        Ok(resp) => resp,
        Err(_) => {
            metrics.errors.fetch_add(1, Ordering::Relaxed);
            return RequestResult {
                status: StatusCode::from_u16(0).unwrap(),
                body: None,
            };
        }
    };
    let latency = start.elapsed().as_nanos() as i64;

    let (parts, incoming) = response.into_parts();
    let status = parts.status;
    let headers = parts.headers.clone();

    let raw_body = match incoming.collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(_) => {
            metrics.errors.fetch_add(1, Ordering::Relaxed);
            return RequestResult {
                status: StatusCode::from_u16(0).unwrap(),
                body: None,
            };
        }
    };

    let bytes_received = estimate_response_bytes(&headers, raw_body.len());

    let resp_body = if headers
        .get("content-encoding")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("gzip"))
    {
        match decompress_gzip(&raw_body) {
            Ok(decompressed) => decompressed,
            Err(_) => {
                metrics.errors.fetch_add(1, Ordering::Relaxed);
                return RequestResult {
                    status: StatusCode::from_u16(0).unwrap(),
                    body: None,
                };
            }
        }
    } else {
        raw_body.to_vec()
    };

    metrics.total_requests.fetch_add(1, Ordering::Relaxed);
    metrics
        .total_bytes_sent
        .fetch_add(bytes_sent, Ordering::Relaxed);
    metrics
        .total_bytes_received
        .fetch_add(bytes_received, Ordering::Relaxed);
    WorkerMetrics::update_max(&metrics.max_bytes_sent, bytes_sent);
    WorkerMetrics::update_max(&metrics.max_bytes_received, bytes_received);
    WorkerMetrics::update_max(&metrics.max_latency, latency);
    metrics.total_latency.fetch_add(latency, Ordering::Relaxed);

    if status.is_success() {
        metrics.success_requests.fetch_add(1, Ordering::Relaxed);
    } else {
        metrics.failed_requests.fetch_add(1, Ordering::Relaxed);
    }

    rps_buckets.record(bench_start);

    let body_copy = if status == StatusCode::CREATED {
        Some(resp_body)
    } else {
        None
    };

    RequestResult {
        status,
        body: body_copy,
    }
}

fn estimate_request_bytes(request: &Request<Full<Bytes>>, body_len: usize) -> i64 {
    let mut size = body_len as i64;
    size += request.method().as_str().len() as i64 + 1;
    size += request.uri().to_string().len() as i64 + 12;
    for (name, value) in request.headers() {
        size += name.as_str().len() as i64 + 2;
        size += value.len() as i64 + 2;
    }
    size
}

fn estimate_response_bytes(headers: &hyper::HeaderMap, body_len: usize) -> i64 {
    let mut size = body_len as i64 + 16;
    for (name, value) in headers.iter() {
        size += name.as_str().len() as i64 + 2;
        size += value.len() as i64 + 2;
    }
    size
}

fn decompress_gzip(data: &[u8]) -> Result<Vec<u8>> {
    let mut decoder = GzDecoder::new(data);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out)?;
    Ok(out)
}

pub async fn send_truncate_request(client: &HttpClient, url: &str) -> Result<()> {
    let result = do_request(
        client,
        Method::POST,
        url,
        None,
        false,
        &Arc::new(WorkerMetrics::default()),
        Instant::now(),
        &RpsBuckets::new(Duration::from_secs(1)),
    )
    .await;

    if result.status == StatusCode::NO_CONTENT || result.status == StatusCode::OK {
        Ok(())
    } else {
        anyhow::bail!("unexpected status code: {}", result.status)
    }
}
