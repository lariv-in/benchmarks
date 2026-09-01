use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
struct RawTargetConfig {
    name: String,
    url: String,
    benchmarks: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
struct TomlConfig {
    targets: Vec<RawTargetConfig>,
    durations: Option<Vec<String>>,
    cooldowns: Option<Vec<String>>,
    workers: Option<Vec<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TargetConfig {
    pub name: String,
    pub url: String,
    benchmarks_mask: String,
}

impl TargetConfig {
    pub fn supports_benchmark(&self, bench: &str) -> bool {
        if self.benchmarks_mask.is_empty() {
            return true;
        }
        let b_lower = format!(",{},", bench.trim().to_ascii_lowercase());
        if self.benchmarks_mask.contains(&b_lower) {
            return true;
        }
        if b_lower == ",websocket," && self.benchmarks_mask.contains(",ws,") {
            return true;
        }
        if b_lower == ",ws," && self.benchmarks_mask.contains(",websocket,") {
            return true;
        }
        false
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RunConfig {
    pub target: TargetConfig,
    pub duration: Duration,
    pub cooldown: Duration,
    pub num_workers: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SubConfig {
    pub duration: Duration,
    pub cooldown: Duration,
    pub num_workers: usize,
}

fn parse_duration_list(values: Option<Vec<String>>, default: Duration) -> Result<Vec<Duration>> {
    let Some(values) = values else {
        return Ok(vec![default]);
    };
    if values.is_empty() {
        return Ok(vec![default]);
    }
    values
        .into_iter()
        .map(|s| humantime::parse_duration(&s).with_context(|| format!("invalid duration {s:?}")))
        .collect()
}

pub fn load_config(path: &str) -> Result<(Vec<TargetConfig>, Vec<Duration>, Vec<Duration>, Vec<usize>)> {
    let contents = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read config file {path}"))?;
    let toml_conf: TomlConfig = toml::from_str(&contents)
        .with_context(|| format!("failed to decode TOML file {path}"))?;

    let mut parsed_targets = Vec::new();
    for raw in toml_conf.targets {
        let mask = match raw.benchmarks {
            Some(benchmarks) if !benchmarks.is_empty() => {
                let items: Vec<String> = benchmarks
                    .into_iter()
                    .map(|b| b.trim().to_ascii_lowercase())
                    .collect();
                format!(",{},", items.join(","))
            }
            _ => String::new(),
        };
        parsed_targets.push(TargetConfig {
            name: raw.name,
            url: raw.url,
            benchmarks_mask: mask,
        });
    }

    let parsed_durations = parse_duration_list(toml_conf.durations, Duration::from_secs(5))?;
    let parsed_cooldowns = parse_duration_list(toml_conf.cooldowns, Duration::from_secs(2))?;

    let parsed_workers = match toml_conf.workers {
        Some(workers) if !workers.is_empty() => {
            for &w in &workers {
                if w == 0 {
                    bail!("invalid worker count {w}: must be positive");
                }
            }
            workers
        }
        _ => vec![10],
    };

    Ok((
        parsed_targets,
        parsed_durations,
        parsed_cooldowns,
        parsed_workers,
    ))
}

pub fn build_sub_configs(
    durations: &[Duration],
    cooldowns: &[Duration],
    workers: &[usize],
) -> Vec<SubConfig> {
    let mut sub_configs = Vec::new();
    for &duration in durations {
        for &cooldown in cooldowns {
            for &num_workers in workers {
                sub_configs.push(SubConfig {
                    duration,
                    cooldown,
                    num_workers,
                });
            }
        }
    }
    sub_configs
}
