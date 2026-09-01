use std::collections::HashMap;

use axum::{
    body::Bytes,
    extract::Path,
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use lariv_rs::http::Cap;

use crate::benchmark::{
    layers::{
        parse_json_form, run_article_create, run_article_delete, run_article_detail,
        run_article_list, run_article_update,
    },
    state::BenchmarkState,
};

pub async fn list_articles(
    Cap(state): Cap<BenchmarkState>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    run_article_list(state, method, uri, headers).await
}

pub async fn create_article(
    Cap(state): Cap<BenchmarkState>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let form_values = match parse_json_form(&body) {
        Ok(values) => values,
        Err(err) => return (StatusCode::BAD_REQUEST, err).into_response(),
    };
    run_article_create(state, method, uri, headers, form_values).await
}

pub async fn get_article(
    Cap(state): Cap<BenchmarkState>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let mut path = HashMap::new();
    path.insert("id".into(), id.to_string());
    run_article_detail(state, method, uri, headers, path).await
}

pub async fn update_article(
    Cap(state): Cap<BenchmarkState>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: Bytes,
) -> Response {
    let form_values = match parse_json_form(&body) {
        Ok(values) => values,
        Err(err) => return (StatusCode::BAD_REQUEST, err).into_response(),
    };
    let mut path = HashMap::new();
    path.insert("id".into(), id.to_string());
    run_article_update(state, method, uri, headers, path, form_values).await
}

pub async fn delete_article(
    Cap(state): Cap<BenchmarkState>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let mut path = HashMap::new();
    path.insert("id".into(), id.to_string());
    run_article_delete(state, method, uri, headers, path).await
}
