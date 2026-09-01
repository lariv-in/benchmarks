use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct BenchmarkStats {
    pub max_connections: i64,
    pub avg_connections: f64,
    pub max_rps: f64,
    pub avg_rps: f64,
    pub max_latency: i64,
    pub avg_latency: i64,
    pub avg_bytes_sent: f64,
    pub max_bytes_sent: i64,
    pub total_bytes_sent: i64,
    pub avg_bytes_received: f64,
    pub max_bytes_received: i64,
    pub total_bytes_received: i64,
    pub total_requests: i64,
    pub success_requests: i64,
    pub failed_requests: i64,
    pub errors: i64,
}

pub struct WorkerMetrics {
    pub total_requests: AtomicI64,
    pub success_requests: AtomicI64,
    pub failed_requests: AtomicI64,
    pub errors: AtomicI64,
    pub total_bytes_sent: AtomicI64,
    pub total_bytes_received: AtomicI64,
    pub max_bytes_sent: AtomicI64,
    pub max_bytes_received: AtomicI64,
    pub max_latency: AtomicI64,
    pub total_latency: AtomicI64,
}

impl Default for WorkerMetrics {
    fn default() -> Self {
        Self {
            total_requests: AtomicI64::new(0),
            success_requests: AtomicI64::new(0),
            failed_requests: AtomicI64::new(0),
            errors: AtomicI64::new(0),
            total_bytes_sent: AtomicI64::new(0),
            total_bytes_received: AtomicI64::new(0),
            max_bytes_sent: AtomicI64::new(0),
            max_bytes_received: AtomicI64::new(0),
            max_latency: AtomicI64::new(0),
            total_latency: AtomicI64::new(0),
        }
    }
}

impl WorkerMetrics {
    pub fn update_max(target: &AtomicI64, value: i64) {
        let mut current = target.load(Ordering::Relaxed);
        while value > current {
            match target.compare_exchange_weak(current, value, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => break,
                Err(observed) => current = observed,
            }
        }
    }
}

pub struct RpsBuckets {
    buckets: Vec<AtomicI64>,
}

impl RpsBuckets {
    pub fn new(duration: Duration) -> Self {
        let num_seconds = (duration.as_secs() as usize + 10).max(10);
        Self {
            buckets: (0..num_seconds).map(|_| AtomicI64::new(0)).collect(),
        }
    }

    pub fn record(&self, bench_start: Instant) {
        let bucket = bench_start.elapsed().as_secs() as usize;
        if bucket < self.buckets.len() {
            self.buckets[bucket].fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn max_rps(&self) -> f64 {
        self.buckets
            .iter()
            .map(|b| b.load(Ordering::Relaxed) as f64)
            .fold(0.0, f64::max)
    }
}

pub fn finalize_stats(
    metrics: &WorkerMetrics,
    rps_buckets: &RpsBuckets,
    bench_start: Instant,
    bench_end: Instant,
    avg_connections: f64,
    max_connections: i64,
) -> BenchmarkStats {
    let elapsed = bench_end.duration_since(bench_start);
    let elapsed_seconds = elapsed.as_secs_f64();

    let total_reqs = metrics.total_requests.load(Ordering::Relaxed);
    let avg_rps = if elapsed_seconds > 0.0 {
        total_reqs as f64 / elapsed_seconds
    } else {
        0.0
    };

    let avg_latency = if total_reqs > 0 {
        metrics.total_latency.load(Ordering::Relaxed) / total_reqs
    } else {
        0
    };

    let avg_bytes_sent = if total_reqs > 0 {
        metrics.total_bytes_sent.load(Ordering::Relaxed) as f64 / total_reqs as f64
    } else {
        0.0
    };

    let avg_bytes_received = if total_reqs > 0 {
        metrics.total_bytes_received.load(Ordering::Relaxed) as f64 / total_reqs as f64
    } else {
        0.0
    };

    BenchmarkStats {
        max_connections,
        avg_connections,
        max_rps: rps_buckets.max_rps(),
        avg_rps,
        max_latency: metrics.max_latency.load(Ordering::Relaxed),
        avg_latency,
        avg_bytes_sent,
        max_bytes_sent: metrics.max_bytes_sent.load(Ordering::Relaxed),
        total_bytes_sent: metrics.total_bytes_sent.load(Ordering::Relaxed),
        avg_bytes_received,
        max_bytes_received: metrics.max_bytes_received.load(Ordering::Relaxed),
        total_bytes_received: metrics.total_bytes_received.load(Ordering::Relaxed),
        total_requests: total_reqs,
        success_requests: metrics.success_requests.load(Ordering::Relaxed),
        failed_requests: metrics.failed_requests.load(Ordering::Relaxed),
        errors: metrics.errors.load(Ordering::Relaxed),
    }
}

pub type SharedMetrics = Arc<WorkerMetrics>;
