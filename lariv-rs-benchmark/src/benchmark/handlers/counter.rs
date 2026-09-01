use axum::{Json, response::IntoResponse};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub struct CounterPayload {
    pub counter: i32,
}

pub async fn increment_counter(Json(mut payload): Json<CounterPayload>) -> impl IntoResponse {
    payload.counter += 1;
    Json(payload)
}
