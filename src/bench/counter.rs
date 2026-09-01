use std::sync::Arc;
use std::time::Instant;

use hyper::Method;
use tokio::task::JoinSet;
use tokio::time::timeout;

use crate::client::{build_client, do_request};
use crate::conn::SharedConnTracker;
use crate::config::RunConfig;
use crate::metrics::{finalize_stats, RpsBuckets, SharedMetrics, WorkerMetrics};
use crate::payloads::COUNTER_BODY;

async fn execute_counter_request(
    client: &crate::client::HttpClient,
    base_url: &str,
    metrics: &SharedMetrics,
    bench_start: Instant,
    rps_buckets: &RpsBuckets,
) {
    let _ = do_request(
        client,
        Method::POST,
        &format!("{base_url}/api/counter/"),
        Some(COUNTER_BODY),
        true,
        metrics,
        bench_start,
        rps_buckets,
    )
    .await;
}

pub async fn run_counter_benchmark(config: &RunConfig) -> crate::metrics::BenchmarkStats {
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
                execute_counter_request(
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
