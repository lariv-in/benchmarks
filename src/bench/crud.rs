use std::sync::Arc;
use std::time::Instant;

use hyper::Method;
use hyper::StatusCode;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use tokio::task::JoinSet;
use tokio::time::timeout;

use crate::client::{build_client, do_request};
use crate::conn::SharedConnTracker;
use crate::config::RunConfig;
use crate::id_pool::SafeIdPool;
use crate::metrics::{finalize_stats, RpsBuckets, SharedMetrics, WorkerMetrics};

fn random_string(rng: &mut StdRng, length: usize) -> String {
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    (0..length)
        .map(|_| CHARS[rng.random_range(0..CHARS.len())] as char)
        .collect()
}

async fn execute_request(
    client: &crate::client::HttpClient,
    base_url: &str,
    pool: &SafeIdPool,
    rng: &mut StdRng,
    metrics: &SharedMetrics,
    bench_start: Instant,
    rps_buckets: &RpsBuckets,
) {
    let workflow = rng.random_range(1..=3);

    match workflow {
        1 => {
            let action = rng.random_range(1..=3);
            if action == 1 || pool.len() == 0 {
                create_article(client, base_url, "W1", pool, rng, metrics, bench_start, rps_buckets)
                    .await;
            } else if action == 2 {
                if let Some(id) = pool.get_random_newest(50, rng) {
                    update_article(
                        client, base_url, "W1_UPD", id, rng, metrics, bench_start, rps_buckets,
                    )
                    .await;
                } else {
                    create_article(
                        client, base_url, "W1", pool, rng, metrics, bench_start, rps_buckets,
                    )
                    .await;
                }
            } else if pool.len() > 100 {
                if let Some(id) = pool.remove_oldest() {
                    delete_article(client, base_url, id, metrics, bench_start, rps_buckets).await;
                }
            } else {
                create_article(client, base_url, "W1", pool, rng, metrics, bench_start, rps_buckets)
                    .await;
            }
        }
        2 => {
            let action = rng.random_range(1..=3);
            if action == 1 {
                create_article(client, base_url, "W2", pool, rng, metrics, bench_start, rps_buckets)
                    .await;
            } else if action == 2 {
                let _ = do_request(
                    client,
                    Method::GET,
                    &format!("{base_url}/api/articles/"),
                    None,
                    false,
                    metrics,
                    bench_start,
                    rps_buckets,
                )
                .await;
            } else if pool.len() > 100 {
                if let Some(id) = pool.remove_oldest() {
                    delete_article(client, base_url, id, metrics, bench_start, rps_buckets).await;
                }
            } else {
                let _ = do_request(
                    client,
                    Method::GET,
                    &format!("{base_url}/api/articles/"),
                    None,
                    false,
                    metrics,
                    bench_start,
                    rps_buckets,
                )
                .await;
            }
        }
        _ => {
            let action = rng.random_range(1..=3);
            if action == 1 {
                create_article(client, base_url, "W3", pool, rng, metrics, bench_start, rps_buckets)
                    .await;
            } else if action == 2 {
                let filter_char = (b'a' + rng.random_range(0..26)) as char;
                let _ = do_request(
                    client,
                    Method::GET,
                    &format!("{base_url}/api/articles/?title={filter_char}"),
                    None,
                    false,
                    metrics,
                    bench_start,
                    rps_buckets,
                )
                .await;
            } else if pool.len() > 100 {
                if let Some(id) = pool.remove_oldest() {
                    delete_article(client, base_url, id, metrics, bench_start, rps_buckets).await;
                }
            } else {
                let _ = do_request(
                    client,
                    Method::GET,
                    &format!("{base_url}/api/articles/"),
                    None,
                    false,
                    metrics,
                    bench_start,
                    rps_buckets,
                )
                .await;
            }
        }
    }
}

async fn create_article(
    client: &crate::client::HttpClient,
    base_url: &str,
    prefix: &str,
    pool: &SafeIdPool,
    rng: &mut StdRng,
    metrics: &SharedMetrics,
    bench_start: Instant,
    rps_buckets: &RpsBuckets,
) {
    let title = format!("{prefix}_{}", random_string(rng, 5));
    let content = format!("Content_{}", random_string(rng, 10));
    let body = format!(r#"{{"title":"{title}","content":"{content}"}}"#);
    let result = do_request(
        client,
        Method::POST,
        &format!("{base_url}/api/articles/"),
        Some(body.as_bytes()),
        true,
        metrics,
        bench_start,
        rps_buckets,
    )
    .await;
    if result.status == StatusCode::CREATED {
        if let Some(resp_body) = result.body {
            if let Ok(resp) = serde_json::from_slice::<serde_json::Value>(&resp_body) {
                if let Some(id) = resp.get("id").and_then(|v| v.as_u64()) {
                    if id > 0 {
                        pool.add(id as u32);
                    }
                }
            }
        }
    }
}

async fn update_article(
    client: &crate::client::HttpClient,
    base_url: &str,
    prefix: &str,
    id: u32,
    rng: &mut StdRng,
    metrics: &SharedMetrics,
    bench_start: Instant,
    rps_buckets: &RpsBuckets,
) {
    let title = format!("{prefix}_{}", random_string(rng, 5));
    let content = format!("Content_UPD_{}", random_string(rng, 10));
    let body = format!(r#"{{"title":"{title}","content":"{content}"}}"#);
    let _ = do_request(
        client,
        Method::PUT,
        &format!("{base_url}/api/articles/{id}/"),
        Some(body.as_bytes()),
        true,
        metrics,
        bench_start,
        rps_buckets,
    )
    .await;
}

async fn delete_article(
    client: &crate::client::HttpClient,
    base_url: &str,
    id: u32,
    metrics: &SharedMetrics,
    bench_start: Instant,
    rps_buckets: &RpsBuckets,
) {
    let _ = do_request(
        client,
        Method::DELETE,
        &format!("{base_url}/api/articles/{id}/"),
        None,
        false,
        metrics,
        bench_start,
        rps_buckets,
    )
    .await;
}

pub async fn run_crud_benchmark(config: &RunConfig) -> crate::metrics::BenchmarkStats {
    let bench_start = Instant::now();
    let tracker: SharedConnTracker = Arc::new(parking_lot::Mutex::new(
        crate::conn::ConnTracker::new(bench_start),
    ));
    let client = build_client(config.num_workers, Arc::clone(&tracker));
    let id_pool = Arc::new(SafeIdPool::new());
    let metrics: SharedMetrics = Arc::new(WorkerMetrics::default());
    let rps_buckets = Arc::new(RpsBuckets::new(config.duration));

    let mut join_set = JoinSet::new();
    for i in 0..config.num_workers {
        let client = client.clone();
        let base_url = config.target.url.clone();
        let id_pool = Arc::clone(&id_pool);
        let metrics = Arc::clone(&metrics);
        let rps_buckets = Arc::clone(&rps_buckets);
        let seed = bench_start.elapsed().as_nanos() as u64 + i as u64;
        join_set.spawn(async move {
            let mut rng = StdRng::seed_from_u64(seed);
            loop {
                execute_request(
                    &client,
                    &base_url,
                    &id_pool,
                    &mut rng,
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
