use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::config::RunConfig;
use crate::metrics::BenchmarkStats;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedRecord {
    pub target: String,
    pub url: String,
    pub duration: String,
    pub cooldown: String,
    pub workers: usize,
    pub stats: BenchmarkStats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedWsRecord {
    pub stage: String,
    pub target: String,
    pub url: String,
    pub duration: String,
    pub cooldown: String,
    pub workers: usize,
    pub stats: BenchmarkStats,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ExportedData {
    pub crud: Vec<ExportedRecord>,
    pub counter: Vec<ExportedRecord>,
    pub task: Vec<ExportedRecord>,
    pub websocket: Vec<ExportedWsRecord>,
}

#[derive(Hash, PartialEq, Eq, Clone)]
struct RecordKey {
    target: String,
    workers: usize,
    duration: String,
    cooldown: String,
}

#[derive(Hash, PartialEq, Eq, Clone)]
struct WsRecordKey {
    stage: String,
    target: String,
    workers: usize,
    duration: String,
    cooldown: String,
}

fn format_duration(d: std::time::Duration) -> String {
    humantime::format_duration(d).to_string()
}

fn config_to_record(config: &RunConfig, stats: BenchmarkStats) -> ExportedRecord {
    ExportedRecord {
        target: config.target.name.clone(),
        url: config.target.url.clone(),
        duration: format_duration(config.duration),
        cooldown: format_duration(config.cooldown),
        workers: config.num_workers,
        stats,
    }
}

fn update_records(
    existing: Vec<ExportedRecord>,
    new_results: &HashMap<RunConfig, BenchmarkStats>,
) -> Vec<ExportedRecord> {
    let mut record_map: HashMap<RecordKey, ExportedRecord> = HashMap::new();
    let mut order = Vec::new();

    for rec in existing {
        let key = RecordKey {
            target: rec.target.clone(),
            workers: rec.workers,
            duration: rec.duration.clone(),
            cooldown: rec.cooldown.clone(),
        };
        if !record_map.contains_key(&key) {
            order.push(key.clone());
        }
        record_map.insert(key, rec);
    }

    for (config, stats) in new_results {
        let key = RecordKey {
            target: config.target.name.clone(),
            workers: config.num_workers,
            duration: format_duration(config.duration),
            cooldown: format_duration(config.cooldown),
        };
        let rec = config_to_record(config, stats.clone());
        if !record_map.contains_key(&key) {
            order.push(key.clone());
        }
        record_map.insert(key, rec);
    }

    order
        .into_iter()
        .filter_map(|k| record_map.remove(&k))
        .collect()
}

fn update_ws_records(
    existing: Vec<ExportedWsRecord>,
    new_results: &HashMap<String, HashMap<RunConfig, BenchmarkStats>>,
) -> Vec<ExportedWsRecord> {
    let mut record_map: HashMap<WsRecordKey, ExportedWsRecord> = HashMap::new();
    let mut order = Vec::new();

    for rec in existing {
        let key = WsRecordKey {
            stage: rec.stage.clone(),
            target: rec.target.clone(),
            workers: rec.workers,
            duration: rec.duration.clone(),
            cooldown: rec.cooldown.clone(),
        };
        if !record_map.contains_key(&key) {
            order.push(key.clone());
        }
        record_map.insert(key, rec);
    }

    for (stage, configs_map) in new_results {
        for (config, stats) in configs_map {
            let key = WsRecordKey {
                stage: stage.clone(),
                target: config.target.name.clone(),
                workers: config.num_workers,
                duration: format_duration(config.duration),
                cooldown: format_duration(config.cooldown),
            };
            let rec = ExportedWsRecord {
                stage: stage.clone(),
                target: config.target.name.clone(),
                url: config.target.url.clone(),
                duration: format_duration(config.duration),
                cooldown: format_duration(config.cooldown),
                workers: config.num_workers,
                stats: stats.clone(),
            };
            if !record_map.contains_key(&key) {
                order.push(key.clone());
            }
            record_map.insert(key, rec);
        }
    }

    order
        .into_iter()
        .filter_map(|k| record_map.remove(&k))
        .collect()
}

pub fn save_metrics_json(
    filename: &str,
    crud_results: &HashMap<RunConfig, BenchmarkStats>,
    counter_results: &HashMap<RunConfig, BenchmarkStats>,
    task_results: &HashMap<RunConfig, BenchmarkStats>,
    ws_results: &HashMap<String, HashMap<RunConfig, BenchmarkStats>>,
) -> anyhow::Result<()> {
    let mut data = ExportedData::default();

    if let Ok(existing_bytes) = std::fs::read(filename) {
        if let Ok(parsed) = serde_json::from_slice::<ExportedData>(&existing_bytes) {
            data = parsed;
        } else {
            tracing::warn!("failed to parse existing metrics JSON, starting fresh");
        }
    }

    if !crud_results.is_empty() {
        data.crud = update_records(data.crud, crud_results);
    }
    if !counter_results.is_empty() {
        data.counter = update_records(data.counter, counter_results);
    }
    if !task_results.is_empty() {
        data.task = update_records(data.task, task_results);
    }
    if !ws_results.is_empty() {
        data.websocket = update_ws_records(data.websocket, ws_results);
    }

    let json_data = serde_json::to_string_pretty(&data)?;
    std::fs::write(filename, json_data)?;
    tracing::info!("Saved metrics JSON to: {filename}");
    Ok(())
}

#[allow(dead_code)]
fn merge_json_objects(_existing: &Map<String, Value>, _new: &Map<String, Value>) {}
