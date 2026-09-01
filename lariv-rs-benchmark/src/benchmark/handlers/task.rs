use std::sync::{
    Arc, LazyLock, Mutex, Once, OnceLock,
    atomic::{AtomicU64, Ordering},
    mpsc::{self, SyncSender},
};

use axum::{
    Json,
    body::Bytes,
    extract::Path,
    http::StatusCode,
    response::IntoResponse,
};
use parking_lot::RwLock;
use serde::Serialize;

struct TaskJob {
    id: String,
    val: i64,
}

#[derive(Clone, Serialize)]
struct TaskResult {
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<i64>,
}

static TASK_SEQ: AtomicU64 = AtomicU64::new(0);
static TASK_STORE: LazyLock<RwLock<std::collections::HashMap<String, TaskResult>>> =
    LazyLock::new(|| RwLock::new(std::collections::HashMap::new()));
static WORKER_INIT: Once = Once::new();
static TASK_TX: OnceLock<SyncSender<TaskJob>> = OnceLock::new();

fn init_worker_pool() {
    WORKER_INIT.call_once(|| {
        let (tx, rx) = mpsc::sync_channel(500_000);
        let rx = Arc::new(Mutex::new(rx));
        let _ = TASK_TX.set(tx);

        for _ in 0..32 {
            let rx = Arc::clone(&rx);
            std::thread::spawn(move || {
                loop {
                    let job = rx.lock().unwrap().recv();
                    match job {
                        Ok(job) => {
                            let result = TaskResult {
                                status: "completed".to_owned(),
                                result: Some(job.val + 1),
                            };
                            TASK_STORE.write().insert(job.id, result);
                        }
                        Err(_) => break,
                    }
                }
            });
        }
    });
}

pub fn reset_task_store() {
    TASK_STORE.write().clear();
}

pub async fn submit_task(body: Bytes) -> impl IntoResponse {
    init_worker_pool();

    let Some(val) = std::str::from_utf8(&body)
        .ok()
        .and_then(|text| text.trim().parse::<i64>().ok())
    else {
        return (StatusCode::BAD_REQUEST, "invalid integer payload").into_response();
    };

    let id_num = TASK_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    let id = id_num.to_string();

    TASK_STORE.write().insert(
        id.clone(),
        TaskResult {
            status: "pending".to_owned(),
            result: None,
        },
    );

    if let Some(tx) = TASK_TX.get() {
        let _ = tx.send(TaskJob {
            id: id.clone(),
            val,
        });
    }

    (StatusCode::OK, id).into_response()
}

pub async fn task_status(Path(id): Path<String>) -> impl IntoResponse {
    init_worker_pool();

    match TASK_STORE.read().get(&id).cloned() {
        Some(result) => Json(result).into_response(),
        None => (StatusCode::NOT_FOUND, "task not found").into_response(),
    }
}
