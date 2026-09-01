use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use futures_util::{SinkExt, StreamExt};
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::ORIGIN;
use tokio_tungstenite::{connect_async, tungstenite::Message};

use crate::conn::SharedConnTracker;
use crate::config::RunConfig;
use crate::metrics::{WorkerMetrics, finalize_stats, RpsBuckets, SharedMetrics};
use crate::payloads::build_ws_request_bytes;

#[derive(Clone, Copy)]
pub struct WsStage {
    pub client: &'static str,
    pub server: &'static str,
}

impl WsStage {
    pub fn name(&self) -> String {
        format!("WS_{}_req_{}_resp", self.client, self.server)
    }
}

pub const WS_STAGES: [WsStage; 9] = [
    WsStage {
        client: "small",
        server: "small",
    },
    WsStage {
        client: "small",
        server: "medium",
    },
    WsStage {
        client: "small",
        server: "large",
    },
    WsStage {
        client: "medium",
        server: "small",
    },
    WsStage {
        client: "medium",
        server: "medium",
    },
    WsStage {
        client: "medium",
        server: "large",
    },
    WsStage {
        client: "large",
        server: "small",
    },
    WsStage {
        client: "large",
        server: "medium",
    },
    WsStage {
        client: "large",
        server: "large",
    },
];

fn to_ws_url(base_url: &str) -> String {
    if let Some(rest) = base_url.strip_prefix("http://") {
        format!("ws://{rest}/api/ws/")
    } else if let Some(rest) = base_url.strip_prefix("https://") {
        format!("wss://{rest}/api/ws/")
    } else {
        format!("{base_url}/api/ws/")
    }
}

fn origin_from_base(base_url: &str) -> String {
    base_url.trim_end_matches('/').to_string()
}

pub async fn run_websocket_benchmark(
    config: &RunConfig,
    client_size: &str,
    server_size: &str,
) -> crate::metrics::BenchmarkStats {
    let bench_start = Instant::now();
    let tracker: SharedConnTracker = Arc::new(parking_lot::Mutex::new(
        crate::conn::ConnTracker::new(bench_start),
    ));
    let metrics: SharedMetrics = Arc::new(WorkerMetrics::default());
    let rps_buckets = Arc::new(RpsBuckets::new(config.duration));
    let req_bytes = build_ws_request_bytes(client_size, server_size);
    let ws_url = to_ws_url(&config.target.url);
    let origin = origin_from_base(&config.target.url);

    let req_text = String::from_utf8(req_bytes.clone()).expect("ws payload is valid utf-8");

    let mut join_set = JoinSet::new();
    for _ in 0..config.num_workers {
        let ws_url = ws_url.clone();
        let origin = origin.clone();
        let metrics = Arc::clone(&metrics);
        let rps_buckets = Arc::clone(&rps_buckets);
        let tracker = Arc::clone(&tracker);
        let req_text = req_text.clone();
        join_set.spawn(async move {
            let connect_result = async {
                let mut request = ws_url.as_str().into_client_request()?;
                // Odoo's handshake requires Origin (RFC 6455 makes it optional
                // for non-browser clients). Send the HTTP origin so the upgrade
                // is accepted. Lariv/Frappe ignore unknown headers.
                if let Ok(value) = origin.parse() {
                    request.headers_mut().insert(ORIGIN, value);
                }
                connect_async(request).await
            }
            .await;
            let mut ws_stream = match connect_result {
                Ok((stream, _)) => {
                    tracker.lock().incr();
                    stream
                }
                Err(e) => {
                    let err_count = metrics.errors.fetch_add(1, Ordering::Relaxed) + 1;
                    if err_count == 1 {
                        tracing::warn!("Websocket connection failed to {ws_url}: {e}");
                    }
                    return;
                }
            };

            loop {
                let start = Instant::now();
                if ws_stream.send(Message::Text(req_text.clone().into())).await.is_err() {
                    metrics.errors.fetch_add(1, Ordering::Relaxed);
                    break;
                }

                let recv_result = ws_stream.next().await;
                let bytes_received = match recv_result {
                    Some(Ok(Message::Text(text))) => text.len() as i64,
                    Some(Ok(Message::Binary(bin))) => bin.len() as i64,
                    Some(Ok(_)) => continue,
                    Some(Err(_)) | None => {
                        metrics.errors.fetch_add(1, Ordering::Relaxed);
                        break;
                    }
                };

                let latency = start.elapsed().as_nanos() as i64;
                let bytes_sent = req_text.len() as i64;

                metrics.total_requests.fetch_add(1, Ordering::Relaxed);
                metrics.total_bytes_sent.fetch_add(bytes_sent, Ordering::Relaxed);
                metrics
                    .total_bytes_received
                    .fetch_add(bytes_received, Ordering::Relaxed);
                WorkerMetrics::update_max(&metrics.max_bytes_sent, bytes_sent);
                WorkerMetrics::update_max(&metrics.max_bytes_received, bytes_received);
                WorkerMetrics::update_max(&metrics.max_latency, latency);
                metrics.total_latency.fetch_add(latency, Ordering::Relaxed);
                metrics.success_requests.fetch_add(1, Ordering::Relaxed);
                rps_buckets.record(bench_start);
            }

            tracker.lock().decr();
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
