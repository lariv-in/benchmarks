use serde::Serialize;
use serde_json::{Value, json};

#[derive(Serialize)]
struct WsSmallPayload {
    #[serde(rename = "type")]
    payload_type: &'static str,
    timestamp: i64,
    client_id: &'static str,
    seq: i32,
    payload: &'static str,
}

#[derive(Serialize)]
struct WsMetric {
    id: i32,
    name: String,
    value: f64,
    status: &'static str,
}

#[derive(Serialize)]
struct WsMediumPayload {
    #[serde(rename = "type")]
    payload_type: &'static str,
    timestamp: i64,
    meta: std::collections::HashMap<&'static str, &'static str>,
    metrics: Vec<WsMetric>,
}

#[derive(Serialize)]
struct WsAuthor {
    name: &'static str,
    email: &'static str,
}

#[derive(Serialize)]
struct WsRecord {
    id: String,
    title: String,
    body: &'static str,
    tags: Vec<&'static str>,
    author: WsAuthor,
}

#[derive(Serialize)]
struct WsLargePayload {
    #[serde(rename = "type")]
    payload_type: &'static str,
    sync_id: &'static str,
    records_count: i32,
    records: Vec<WsRecord>,
}

fn build_small_payload() -> Value {
    json!(WsSmallPayload {
        payload_type: "ping",
        timestamp: 1783993200123,
        client_id: "client_8b31a",
        seq: 1024,
        payload: "hello",
    })
}

fn build_medium_payload() -> Value {
    let mut meta = std::collections::HashMap::new();
    meta.insert("session_id", "sess_812da1823abf");
    meta.insert("user_role", "editor");
    meta.insert("version", "1.4.0");

    let metrics: Vec<WsMetric> = (0..50)
        .map(|i| WsMetric {
            id: i + 1,
            name: format!("metric_name_indicator_{}", i + 1),
            value: i as f64 * 1.5,
            status: "ok",
        })
        .collect();

    json!(WsMediumPayload {
        payload_type: "dashboard_update",
        timestamp: 1783993200123,
        meta,
        metrics,
    })
}

fn build_large_payload() -> Value {
    const DUMMY_BODY: &str = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum.";

    let records: Vec<WsRecord> = (0..500)
        .map(|i| WsRecord {
            id: format!("rec_{:04}", i + 1),
            title: format!("Random Article Title {:04}", i + 1),
            body: DUMMY_BODY,
            tags: vec!["performance", "benchmark", "websocket", "go"],
            author: WsAuthor {
                name: "Jane Doe",
                email: "jane.doe@example.com",
            },
        })
        .collect();

    json!(WsLargePayload {
        payload_type: "bulk_sync",
        sync_id: "sync_91238ba18",
        records_count: 500,
        records,
    })
}

fn client_payload(size: &str) -> Value {
    match size {
        "medium" => build_medium_payload(),
        "large" => build_large_payload(),
        _ => build_small_payload(),
    }
}

pub fn build_ws_request_bytes(client_size: &str, server_size: &str) -> Vec<u8> {
    let payload = json!({
        "query": server_size,
        "data": client_payload(client_size),
    });
    serde_json::to_vec(&payload).expect("ws request json")
}

pub const COUNTER_BODY: &[u8] = br#"{"counter":42}"#;
pub const TASK_SUBMIT_BODY: &[u8] = b"42";
