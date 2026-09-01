use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use bytes::Bytes;
use flate2::read::GzDecoder;
use http_body_util::{BodyExt, Full};
use hyper::{Method, Request, StatusCode, Uri};
use std::io::Read;
use tokio::task::JoinSet;
use tokio::time::timeout;

use crate::client::build_client;
use crate::conn::SharedConnTracker;
use crate::config::RunConfig;
use crate::metrics::{finalize_stats, RpsBuckets, SharedMetrics, WorkerMetrics};
use crate::payloads::TASK_SUBMIT_BODY;

async fn execute_task_cycle(
    client: &crate::client::HttpClient,
    base_url: &str,
    metrics: &SharedMetrics,
    bench_start: Instant,
    rps_buckets: &RpsBuckets,
) {
    let cycle_start = Instant::now();
    let submit_url = format!("{base_url}/api/task/");

    let submit_result = raw_request(client, Method::POST, &submit_url, Some(TASK_SUBMIT_BODY)).await;
    let (status, submit_body, mut bytes_sent, mut bytes_recv) = match submit_result {
        Some(v) => v,
        None => {
            metrics.errors.fetch_add(1, Ordering::Relaxed);
            metrics.failed_requests.fetch_add(1, Ordering::Relaxed);
            return;
        }
    };

    if status != StatusCode::OK {
        metrics.errors.fetch_add(1, Ordering::Relaxed);
        metrics.failed_requests.fetch_add(1, Ordering::Relaxed);
        return;
    }

    let task_id = String::from_utf8_lossy(&submit_body).trim().to_string();
    if task_id.is_empty() {
        metrics.errors.fetch_add(1, Ordering::Relaxed);
        metrics.failed_requests.fetch_add(1, Ordering::Relaxed);
        return;
    }

    let status_url = format!("{base_url}/api/task/{task_id}/");
    loop {
        let poll_result = raw_request(client, Method::GET, &status_url, None).await;
        let (poll_status, poll_body, poll_sent, poll_recv) = match poll_result {
            Some(v) => v,
            None => {
                metrics.errors.fetch_add(1, Ordering::Relaxed);
                metrics.failed_requests.fetch_add(1, Ordering::Relaxed);
                return;
            }
        };

        bytes_sent += poll_sent;
        bytes_recv += poll_recv;

        if poll_status == StatusCode::OK {
            if let Ok(result) = serde_json::from_slice::<serde_json::Value>(&poll_body) {
                let (st, res_val) = extract_task_status(&result);
                if st == "completed" && res_val == 43 {
                    let cycle_latency = cycle_start.elapsed().as_nanos() as i64;
                    metrics.total_requests.fetch_add(1, Ordering::Relaxed);
                    metrics.success_requests.fetch_add(1, Ordering::Relaxed);
                    metrics.total_bytes_sent.fetch_add(bytes_sent, Ordering::Relaxed);
                    metrics
                        .total_bytes_received
                        .fetch_add(bytes_recv, Ordering::Relaxed);
                    metrics.total_latency.fetch_add(cycle_latency, Ordering::Relaxed);
                    WorkerMetrics::update_max(&metrics.max_latency, cycle_latency);
                    WorkerMetrics::update_max(&metrics.max_bytes_sent, bytes_sent);
                    WorkerMetrics::update_max(&metrics.max_bytes_received, bytes_recv);
                    rps_buckets.record(bench_start);
                    return;
                }
            }
        } else {
            metrics.errors.fetch_add(1, Ordering::Relaxed);
            metrics.failed_requests.fetch_add(1, Ordering::Relaxed);
            return;
        }
    }
}

fn extract_task_status(result: &serde_json::Value) -> (String, i64) {
    let mut st = result
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut res_val = result.get("result").and_then(|v| v.as_i64()).unwrap_or(0);

    if let Some(message) = result.get("message") {
        if let Some(s) = message.get("status").and_then(|v| v.as_str()) {
            st = s.to_string();
        }
        if let Some(r) = message.get("result").and_then(|v| v.as_i64()) {
            res_val = r;
        }
    }

    (st, res_val)
}

async fn raw_request(
    client: &crate::client::HttpClient,
    method: Method,
    url: &str,
    body: Option<&[u8]>,
) -> Option<(StatusCode, Vec<u8>, i64, i64)> {
    let uri: Uri = url.parse().ok()?;
    let body_bytes = body.map(Bytes::copy_from_slice).unwrap_or_default();
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("Cookie", "environment=%7B%7D")
        .header("Accept-Encoding", "gzip");
    if body.is_some() {
        // Spec is a raw integer body ("42"), not a JSON object. Frappe's
        // whitelist layer returns 417 Invalid request arguments when this
        // is labeled application/json.
        builder = builder.header("Content-Type", "text/plain");
    }
    let request = builder.body(Full::new(body_bytes.clone())).ok()?;

    let bytes_sent = body_bytes.len() as i64 + 128;
    let response = client.request(request).await.ok()?;
    let (parts, incoming) = response.into_parts();
    let status = parts.status;
    let headers = parts.headers.clone();
    let raw_body = incoming.collect().await.ok()?.to_bytes();
    let bytes_recv = raw_body.len() as i64 + 128;

    let resp_body = if headers
        .get("content-encoding")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("gzip"))
    {
        let mut decoder = GzDecoder::new(raw_body.as_ref());
        let mut out = Vec::new();
        decoder.read_to_end(&mut out).ok()?;
        out
    } else {
        raw_body.to_vec()
    };

    Some((status, resp_body, bytes_sent, bytes_recv))
}

pub async fn run_task_benchmark(config: &RunConfig) -> crate::metrics::BenchmarkStats {
    let bench_start = Instant::now();
    let tracker: SharedConnTracker = Arc::new(parking_lot::Mutex::new(
        crate::conn::ConnTracker::new(bench_start),
    ));
    let client = build_client(config.num_workers, Arc::clone(&tracker));
    let metrics: SharedMetrics = Arc::new(WorkerMetrics::default());
    let rps_buckets = Arc::new(RpsBuckets::new(config.duration));

    let mut join_set = JoinSet::new();
    for _ in 0..config.num_workers {
        let client = client.clone();
        let base_url = config.target.url.clone();
        let metrics = Arc::clone(&metrics);
        let rps_buckets = Arc::clone(&rps_buckets);
        join_set.spawn(async move {
            loop {
                execute_task_cycle(
                    &client,
                    &base_url,
                    &metrics,
                    bench_start,
                    &rps_buckets,
                )
                .await;
            }
        });
    }

    let _ = timeout(config.duration, async {
        while join_set.join_next().await.is_some() {}
    })
    .await;
    join_set.abort_all();

    let bench_end = Instant::now();
    let (avg_connections, max_connections) = tracker.lock().finalize(bench_end);
    finalize_stats(
        &metrics,
        &rps_buckets,
        bench_start,
        bench_end,
        avg_connections,
        max_connections,
    )
}
