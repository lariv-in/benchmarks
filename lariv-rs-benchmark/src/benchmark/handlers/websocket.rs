use std::sync::LazyLock;

use axum::{
    extract::ws::{Message, WebSocket, WebSocketUpgrade},
    response::IntoResponse,
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct WsSmallResponse {
    #[serde(rename = "type")]
    kind: String,
    timestamp: i64,
    client_id: String,
    seq: i32,
    payload: String,
}

#[derive(Serialize, Deserialize)]
struct WsMetric {
    id: i32,
    name: String,
    value: f64,
    status: String,
}

#[derive(Serialize, Deserialize)]
struct WsMediumResponse {
    #[serde(rename = "type")]
    kind: String,
    timestamp: i64,
    meta: std::collections::HashMap<String, String>,
    metrics: Vec<WsMetric>,
}

#[derive(Serialize, Deserialize)]
struct WsAuthor {
    name: String,
    email: String,
}

#[derive(Serialize, Deserialize)]
struct WsRecord {
    id: String,
    title: String,
    body: String,
    tags: Vec<String>,
    author: WsAuthor,
}

#[derive(Serialize, Deserialize)]
struct WsLargeResponse {
    #[serde(rename = "type")]
    kind: String,
    sync_id: String,
    records_count: i32,
    records: Vec<WsRecord>,
}

#[derive(Deserialize)]
struct WsRequest {
    query: String,
    #[allow(dead_code)]
    data: serde_json::Value,
}

static SMALL_RESPONSE: LazyLock<WsSmallResponse> = LazyLock::new(|| WsSmallResponse {
    kind: "ping".to_owned(),
    timestamp: 1_783_993_200_123,
    client_id: "client_8b31a".to_owned(),
    seq: 1024,
    payload: "hello".to_owned(),
});

static MEDIUM_RESPONSE: LazyLock<WsMediumResponse> = LazyLock::new(|| {
    let meta = std::collections::HashMap::from([
        ("session_id".to_owned(), "sess_812da1823abf".to_owned()),
        ("user_role".to_owned(), "editor".to_owned()),
        ("version".to_owned(), "1.4.0".to_owned()),
    ]);
    let metrics = (0..50)
        .map(|i| WsMetric {
            id: i + 1,
            name: format!("metric_name_indicator_{i}"),
            value: i as f64 * 1.5,
            status: "ok".to_owned(),
        })
        .collect();

    WsMediumResponse {
        kind: "dashboard_update".to_owned(),
        timestamp: 1_783_993_200_123,
        meta,
        metrics,
    }
});

static LARGE_RESPONSE: LazyLock<WsLargeResponse> = LazyLock::new(|| {
    let dummy_body = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum.";
    let records = (0..500)
        .map(|i| WsRecord {
            id: format!("rec_{:04}", i + 1),
            title: format!("Random Article Title {:04}", i + 1),
            body: dummy_body.to_owned(),
            tags: vec![
                "performance".to_owned(),
                "benchmark".to_owned(),
                "websocket".to_owned(),
                "go".to_owned(),
            ],
            author: WsAuthor {
                name: "Jane Doe".to_owned(),
                email: "jane.doe@example.com".to_owned(),
            },
        })
        .collect();

    WsLargeResponse {
        kind: "bulk_sync".to_owned(),
        sync_id: "sync_91238ba18".to_owned(),
        records_count: 500,
        records,
    }
});

pub async fn ws_handler(ws: WebSocketUpgrade) -> impl IntoResponse {
    ws.on_upgrade(handle_socket)
}

async fn handle_socket(mut socket: WebSocket) {
    while let Some(message) = socket.next().await {
        let Ok(Message::Text(text)) = message else {
            break;
        };

        let Ok(req) = serde_json::from_str::<WsRequest>(&text) else {
            break;
        };

        let response = match req.query.as_str() {
            "medium" => serde_json::to_string(&*MEDIUM_RESPONSE),
            "large" => serde_json::to_string(&*LARGE_RESPONSE),
            _ => serde_json::to_string(&*SMALL_RESPONSE),
        };

        let Ok(response) = response else {
            break;
        };

        if socket
            .send(Message::Text(response.into()))
            .await
            .is_err()
        {
            break;
        }
    }
}
