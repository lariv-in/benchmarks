mod bench;
mod client;
mod config;
mod conn;
mod export;
mod id_pool;
mod metrics;
mod payloads;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use clap::Parser;
use config::{build_sub_configs, load_config, RunConfig};
use export::save_metrics_json;
use metrics::BenchmarkStats;

use crate::bench::{
    WS_STAGES, run_counter_benchmark, run_crud_benchmark, run_task_benchmark, run_websocket_benchmark,
};
use crate::client::{build_client, send_truncate_request};
use crate::conn::{ConnTracker, SharedConnTracker};

#[derive(Parser, Debug)]
#[command(name = "benchmark-harness")]
struct Cli {
    #[arg(long, default_value = "config.toml")]
    config: String,

    #[arg(long)]
    ws: bool,

    #[arg(long)]
    crud: bool,

    #[arg(long)]
    counter: bool,

    #[arg(long)]
    task: bool,

    #[arg(long)]
    all: bool,
}

fn resolve_flags(cli: &Cli) -> (bool, bool, bool, bool) {
    let any_flag = cli.all || cli.crud || cli.counter || cli.task || cli.ws;
    if !any_flag {
        return (true, true, true, true);
    }
    (
        cli.all || cli.crud,
        cli.all || cli.counter,
        cli.all || cli.task,
        cli.all || cli.ws,
    )
}

fn format_duration(d: &Duration) -> String {
    humantime::format_duration(*d).to_string()
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let (run_crud, run_counter, run_task, run_ws) = resolve_flags(&cli);

    tracing::info!("Starting Rust Benchmarking Utility");
    tracing::info!("Loading configuration from: {}", cli.config);

    let (targets, durations, cooldowns, workers) = load_config(&cli.config)?;
    let sub_configs = build_sub_configs(&durations, &cooldowns, &workers);

    tracing::info!("Loaded Targets:   {}", targets.len());
    for t in &targets {
        tracing::info!(" - {}: {}", t.name, t.url);
    }
    tracing::info!("Durations:  {:?}", durations.iter().map(format_duration).collect::<Vec<_>>());
    tracing::info!("Cooldowns:  {:?}", cooldowns.iter().map(format_duration).collect::<Vec<_>>());
    tracing::info!("Workers:    {:?}", workers);

    let mut crud_results: HashMap<RunConfig, BenchmarkStats> = HashMap::new();
    let mut counter_results: HashMap<RunConfig, BenchmarkStats> = HashMap::new();
    let mut task_results: HashMap<RunConfig, BenchmarkStats> = HashMap::new();
    let mut ws_results: HashMap<String, HashMap<RunConfig, BenchmarkStats>> = HashMap::new();

    if run_crud {
        for target in &targets {
            if !target.supports_benchmark("crud") {
                continue;
            }
            for sub in &sub_configs {
                let config = RunConfig {
                    target: target.clone(),
                    duration: sub.duration,
                    cooldown: sub.cooldown,
                    num_workers: sub.num_workers,
                };

                tracing::info!("================================================================================");
                tracing::info!(
                    "STARTING CRUD BENCHMARK: Target={} ({}) | Workers={} | Duration={} | Cooldown={}",
                    config.target.name,
                    config.target.url,
                    config.num_workers,
                    format_duration(&config.duration),
                    format_duration(&config.cooldown),
                );

                let stats = run_crud_benchmark(&config).await;
                crud_results.insert(config.clone(), stats.clone());

                tracing::info!(
                    "CRUD BENCHMARK FINISHED. Requests: {} | Avg RPS: {:.2} | Avg Latency: {}ms | Avg Conn: {:.2}",
                    stats.total_requests,
                    stats.avg_rps,
                    stats.avg_latency / 1_000_000,
                    stats.avg_connections,
                );

                tracing::info!("Sleeping for 1 second before database truncation...");
                tokio::time::sleep(Duration::from_secs(1)).await;

                let truncate_url = format!("{}/api/truncate/", config.target.url);
                tracing::info!("Truncating database via endpoint: {truncate_url}");
                let tracker: SharedConnTracker = Arc::new(parking_lot::Mutex::new(
                    ConnTracker::new(std::time::Instant::now()),
                ));
                let client = build_client(1, tracker);
                match send_truncate_request(&client, &truncate_url).await {
                    Ok(()) => tracing::info!("Database truncated successfully."),
                    Err(err) => tracing::warn!("Warning: failed to truncate database: {err}"),
                }

                let remaining = config.cooldown.saturating_sub(Duration::from_secs(1));
                if !remaining.is_zero() {
                    tracing::info!("Sleeping for remaining cooldown: {}", format_duration(&remaining));
                    tokio::time::sleep(remaining).await;
                }
            }
        }
    }

    if run_counter {
        for target in &targets {
            if !target.supports_benchmark("counter") {
                continue;
            }
            for sub in &sub_configs {
                let config = RunConfig {
                    target: target.clone(),
                    duration: sub.duration,
                    cooldown: sub.cooldown,
                    num_workers: sub.num_workers,
                };

                tracing::info!("================================================================================");
                tracing::info!(
                    "STARTING COUNTER BENCHMARK: Target={} ({}) | Workers={} | Duration={} | Cooldown={}",
                    config.target.name,
                    config.target.url,
                    config.num_workers,
                    format_duration(&config.duration),
                    format_duration(&config.cooldown),
                );

                let stats = run_counter_benchmark(&config).await;
                counter_results.insert(config.clone(), stats.clone());

                tracing::info!(
                    "COUNTER BENCHMARK FINISHED. Requests: {} | Avg RPS: {:.2} | Avg Latency: {}ms | Avg Conn: {:.2}",
                    stats.total_requests,
                    stats.avg_rps,
                    stats.avg_latency / 1_000_000,
                    stats.avg_connections,
                );

                if !config.cooldown.is_zero() {
                    tracing::info!("Sleeping for cooldown: {}", format_duration(&config.cooldown));
                    tokio::time::sleep(config.cooldown).await;
                }
            }
        }
    }

    if run_task {
        for target in &targets {
            if !target.supports_benchmark("task") {
                continue;
            }
            for sub in &sub_configs {
                let config = RunConfig {
                    target: target.clone(),
                    duration: sub.duration,
                    cooldown: sub.cooldown,
                    num_workers: sub.num_workers,
                };

                tracing::info!("================================================================================");
                tracing::info!(
                    "STARTING AI BENCHMARK: Target={} ({}) | Workers={} | Duration={} | Cooldown={}",
                    config.target.name,
                    config.target.url,
                    config.num_workers,
                    format_duration(&config.duration),
                    format_duration(&config.cooldown),
                );

                let stats = run_task_benchmark(&config).await;
                task_results.insert(config.clone(), stats.clone());

                tracing::info!(
                    "AI BENCHMARK FINISHED. Tasks Completed: {} | Increments / RPS: {:.2} | Avg Latency: {}ms | Avg Conn: {:.2}",
                    stats.total_requests,
                    stats.avg_rps,
                    stats.avg_latency / 1_000_000,
                    stats.avg_connections,
                );

                if !config.cooldown.is_zero() {
                    tracing::info!("Sleeping for cooldown: {}", format_duration(&config.cooldown));
                    tokio::time::sleep(config.cooldown).await;
                }
            }
        }
    }

    if run_ws {
        for stage in WS_STAGES {
            let stage_name = stage.name();
            ws_results.entry(stage_name.clone()).or_default();
            for target in &targets {
                if !target.supports_benchmark("websocket") {
                    continue;
                }
                if target.name.to_ascii_lowercase().contains("wsgi") {
                    continue;
                }
                for sub in &sub_configs {
                    let config = RunConfig {
                        target: target.clone(),
                        duration: sub.duration,
                        cooldown: sub.cooldown,
                        num_workers: sub.num_workers,
                    };

                    tracing::info!("================================================================================");
                    tracing::info!(
                        "STARTING WEBSOCKET BENCHMARK ({stage_name}): Target={} ({}) | Workers={} | Duration={} | Cooldown={}",
                        config.target.name,
                        config.target.url,
                        config.num_workers,
                        format_duration(&config.duration),
                        format_duration(&config.cooldown),
                    );

                    let stats =
                        run_websocket_benchmark(&config, stage.client, stage.server).await;
                    ws_results
                        .get_mut(&stage_name)
                        .expect("stage map initialized")
                        .insert(config.clone(), stats.clone());

                    tracing::info!(
                        "WEBSOCKET BENCHMARK ({stage_name}) FINISHED. Requests: {} | Avg RPS: {:.2} | Avg Latency: {}ms | Avg Conn: {:.2}",
                        stats.total_requests,
                        stats.avg_rps,
                        stats.avg_latency / 1_000_000,
                        stats.avg_connections,
                    );

                    if !config.cooldown.is_zero() {
                        tracing::info!("Sleeping for cooldown: {}", format_duration(&config.cooldown));
                        tokio::time::sleep(config.cooldown).await;
                    }
                }
            }
        }
    }

    save_metrics_json(
        "benchmark_metrics.json",
        &crud_results,
        &counter_results,
        &task_results,
        &ws_results,
    )?;

    tracing::info!("Benchmarks completed successfully.");
    Ok(())
}
