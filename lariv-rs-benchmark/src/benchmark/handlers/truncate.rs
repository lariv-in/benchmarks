use axum::http::StatusCode;
use axum::response::IntoResponse;
use sea_orm::{ConnectionTrait, Statement};

use crate::benchmark::{
    handlers::task::reset_task_store,
    state::BenchmarkState,
};
use lariv_rs::http::Cap;

pub async fn truncate_articles(Cap(state): Cap<BenchmarkState>) -> impl IntoResponse {
    let backend = state.db.get_database_backend();
    let stmt = Statement::from_string(
        backend,
        "TRUNCATE TABLE articles RESTART IDENTITY CASCADE".to_owned(),
    );

    match state.db.execute(stmt).await {
        Ok(_) => {
            reset_task_store();
            StatusCode::NO_CONTENT.into_response()
        }
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}
