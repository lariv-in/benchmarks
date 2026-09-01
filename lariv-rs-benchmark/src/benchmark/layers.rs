//! Benchmark CRUD view/layer stack — mirrors Go `benchmark/views.go` (DummyForm, LayerList,
//! LayerCreate, LayerDetail, LayerUpdate, LayerDelete, HTTPMethodOverride, JSONResponse).

use std::collections::HashMap;
use std::future::Future;

use axum::{
    body::Body,
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use chrono::Utc;
use frunk::{HCons, HNil, hlist::HList};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
};
use serde_json::Value;

use lariv_rs::components::ObjectList;
use lariv_rs::layers::{
    DeleteEntity, HasDeleteState, HasLoadState, LayerContrib, LayerRequest, LayerStep, LoadById,
    ViewLayer, cons_tagged,
};
use lariv_rs::tag::Tagged;
use lariv_rs::traits::get::GetByTag;

use crate::benchmark::{
    entities::{ArticleEntity, article},
    state::BenchmarkState,
};

/// Context key for list results (Go `articles`).
pub struct ArticlesTag;

/// Context key for a single article (Go `article`).
pub struct ArticleTag;

const LIST_PAGE_SIZE: u32 = 12;

/// Context key for parsed form field values. Kept locally after lariv-rs dropped
/// the generic create/update layers in favor of typed HTML forms.
pub struct FormValuesTag;

/// Context key for form field errors.
pub struct FormErrorsTag;

/// Create a record from form values held on the run context.
pub trait CreateEntity: Send + Sync {
    type Model: Clone + Send + Sync + 'static;
    type State: Sync;

    fn create_from_form(
        state: &Self::State,
        values: &HashMap<String, String>,
    ) -> impl Future<Output = Result<Self::Model, String>> + Send;

    fn created_id(model: &Self::Model) -> i64;
}

pub trait HasCreateState<C: CreateEntity> {
    fn create_state(&self) -> &C::State;
}

/// Update an existing model from form values.
pub trait UpdateEntity: Send + Sync {
    type Model: Clone + Send + Sync + 'static;
    type State: Sync;

    fn update_from_form(
        state: &Self::State,
        model: Self::Model,
        values: &HashMap<String, String>,
    ) -> impl Future<Output = Result<Self::Model, String>> + Send;
}

pub trait HasUpdateState<U: UpdateEntity> {
    fn update_state(&self) -> &U::State;
}

pub trait HasFormMapsRef {
    fn form_values(&self) -> &HashMap<String, String>;
}

// ---------------------------------------------------------------------------
// JSON form parsing (Go DummyForm.ParseForm)
// ---------------------------------------------------------------------------

pub fn parse_json_form(body: &[u8]) -> Result<HashMap<String, String>, String> {
    if body.is_empty() {
        return Ok(HashMap::new());
    }
    let value: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    let Some(obj) = value.as_object() else {
        return Err("expected JSON object".into());
    };
    let mut map = HashMap::new();
    for (k, v) in obj {
        map.insert(k.clone(), json_value_to_string(v));
    }
    Ok(map)
}

fn json_value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

pub fn parse_query(uri: &Uri) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Some(q) = uri.query() {
        for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
            map.insert(k.into_owned(), v.into_owned());
        }
    }
    map
}

pub fn layer_request(
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    path: HashMap<String, String>,
) -> LayerRequest {
    let mut req = LayerRequest::new(method, uri, headers);
    for (k, v) in path {
        req.path.insert(k, v);
    }
    req
}

fn json_response(status: StatusCode, body: impl Into<Body>) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.into())
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn error_response(status: StatusCode, message: impl Into<String>) -> Response {
    json_response(
        status,
        Body::from(format!("\"{}\"", message.into().replace('"', "\\\""))),
    )
}

// ---------------------------------------------------------------------------
// View context
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct BenchmarkViewCtx {
    pub state: BenchmarkState,
    pub form_values: HashMap<String, String>,
    pub created_id: Option<i64>,
    pub article: Option<article::Model>,
}

impl BenchmarkViewCtx {
    pub fn new(state: BenchmarkState, form_values: HashMap<String, String>) -> Self {
        Self {
            state,
            form_values,
            created_id: None,
            article: None,
        }
    }
}

impl HasLoadState<ArticleLoader> for BenchmarkViewCtx {
    fn load_state(&self) -> &BenchmarkState {
        &self.state
    }
}

impl HasCreateState<ArticleCreator> for BenchmarkViewCtx {
    fn create_state(&self) -> &BenchmarkState {
        &self.state
    }
}

impl HasUpdateState<ArticleUpdater> for BenchmarkViewCtx {
    fn update_state(&self) -> &BenchmarkState {
        &self.state
    }
}

impl HasDeleteState<ArticleDeleter> for BenchmarkViewCtx {
    fn delete_state(&self) -> &BenchmarkState {
        &self.state
    }
}

impl HasFormMapsRef for BenchmarkViewCtx {
    fn form_values(&self) -> &HashMap<String, String> {
        &self.form_values
    }
}

// ---------------------------------------------------------------------------
// Entity adapters (LoadById / CreateEntity / UpdateEntity / DeleteEntity)
// ---------------------------------------------------------------------------

pub struct ArticleLoader;

impl LoadById for ArticleLoader {
    type Model = article::Model;
    type State = BenchmarkState;

    async fn load_by_id(state: &Self::State, id: i64) -> Option<Self::Model> {
        ArticleEntity::find_by_id(id)
            .one(&state.db)
            .await
            .ok()
            .flatten()
    }
}

pub struct ArticleCreator;

impl CreateEntity for ArticleCreator {
    type Model = article::Model;
    type State = BenchmarkState;

    async fn create_from_form(
        state: &Self::State,
        values: &HashMap<String, String>,
    ) -> Result<Self::Model, String> {
        let title = values.get("title").cloned().unwrap_or_default();
        let content = values.get("content").cloned().unwrap_or_default();
        let now = Utc::now().fixed_offset();
        let model = article::ActiveModel {
            title: Set(title),
            content: Set(content),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        };
        model.insert(&state.db).await.map_err(|e| e.to_string())
    }

    fn created_id(model: &Self::Model) -> i64 {
        model.id
    }
}

pub struct ArticleUpdater;

impl UpdateEntity for ArticleUpdater {
    type Model = article::Model;
    type State = BenchmarkState;

    async fn update_from_form(
        state: &Self::State,
        model: Self::Model,
        values: &HashMap<String, String>,
    ) -> Result<Self::Model, String> {
        let title = values
            .get("title")
            .cloned()
            .unwrap_or_else(|| model.title.clone());
        let content = values
            .get("content")
            .cloned()
            .unwrap_or_else(|| model.content.clone());
        let mut active: article::ActiveModel = model.into();
        active.title = Set(title);
        active.content = Set(content);
        active.updated_at = Set(Utc::now().fixed_offset());
        active.update(&state.db).await.map_err(|e| e.to_string())
    }
}

pub struct ArticleDeleter;

impl DeleteEntity for ArticleDeleter {
    type Model = article::Model;
    type State = BenchmarkState;

    async fn delete_model(state: &Self::State, model: Self::Model) -> Result<(), String> {
        ArticleEntity::delete_by_id(model.id)
            .exec(&state.db)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn success_url() -> &'static str {
        ""
    }
}

async fn load_articles_list(
    state: &BenchmarkState,
    title: &str,
    page: u32,
) -> ObjectList<article::Model> {
    let mut query = ArticleEntity::find();
    if !title.is_empty() {
        query = query.filter(article::Column::Title.contains(title));
    }
    let page = page.max(1);
    let paginator = query.paginate(&state.db, LIST_PAGE_SIZE as u64);
    let total = paginator.num_items().await.unwrap_or(0);
    let items = paginator
        .fetch_page((page as u64).saturating_sub(1))
        .await
        .unwrap_or_default();
    ObjectList::from_page(items, page, LIST_PAGE_SIZE, total)
}

// ---------------------------------------------------------------------------
// Custom layers (no redirect — benchmark JSON API, matching Go SuccessURL=nil)
// ---------------------------------------------------------------------------

/// Go `HTTPMethodOverrideLayer`: PUT/DELETE become POST for update/delete stacks.
#[derive(Clone, Copy, Debug, Default)]
pub struct MethodOverrideLayer;

impl LayerContrib for MethodOverrideLayer {
    type Contrib = HNil;
}

impl<Ctx, Acc> ViewLayer<Ctx, Acc> for MethodOverrideLayer
where
    Acc: HList + Send,
    Ctx: Send,
{
    type AccOut = Acc;

    fn run<'a>(
        &'a self,
        _ctx: &'a mut Ctx,
        req: &'a mut LayerRequest,
        acc: Acc,
    ) -> impl Future<Output = LayerStep<Self::AccOut>> + Send + 'a
    where
        Acc: Send + 'a,
    {
        async move {
            if req.method == Method::PUT || req.method == Method::DELETE {
                req.method = Method::POST;
            }
            LayerStep::Continue(acc)
        }
    }
}

/// Go `LayerList[Article]` with `?title=` filter (mirrors GORM ILIKE whitelist on Title).
#[derive(Clone, Copy, Debug, Default)]
pub struct ArticleListLayer;

impl LayerContrib for ArticleListLayer {
    type Contrib = HCons<Tagged<ArticlesTag, ObjectList<article::Model>>, HNil>;
}

impl<Ctx, Acc> ViewLayer<Ctx, Acc> for ArticleListLayer
where
    Acc: HList + Send,
    Ctx: HasLoadState<ArticleLoader> + Send,
{
    type AccOut = HCons<Tagged<ArticlesTag, ObjectList<article::Model>>, Acc>;

    fn run<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        req: &'a mut LayerRequest,
        acc: Acc,
    ) -> impl Future<Output = LayerStep<Self::AccOut>> + Send + 'a
    where
        Acc: Send + 'a,
    {
        async move {
            let query = parse_query(&req.uri);
            let title = query.get("title").cloned().unwrap_or_default();
            let page = query.get("page").and_then(|p| p.parse().ok()).unwrap_or(1);
            let list = load_articles_list(ctx.load_state(), &title, page).await;
            LayerStep::Continue(cons_tagged::<ArticlesTag, _, _>(list, acc))
        }
    }
}

/// Go `LayerDetail[Article]` — 404 response instead of redirect when missing.
#[derive(Clone, Copy, Debug)]
pub struct BenchmarkDetailLayer {
    pub path_param: &'static str,
}

impl BenchmarkDetailLayer {
    pub const fn new() -> Self {
        Self { path_param: "id" }
    }
}

impl Default for BenchmarkDetailLayer {
    fn default() -> Self {
        Self::new()
    }
}

impl LayerContrib for BenchmarkDetailLayer {
    type Contrib = HCons<Tagged<ArticleTag, article::Model>, HNil>;
}

impl<Acc> ViewLayer<BenchmarkViewCtx, Acc> for BenchmarkDetailLayer
where
    Acc: HList + Send,
{
    type AccOut = HCons<Tagged<ArticleTag, article::Model>, Acc>;

    fn run<'a>(
        &'a self,
        ctx: &'a mut BenchmarkViewCtx,
        req: &'a mut LayerRequest,
        acc: Acc,
    ) -> impl Future<Output = LayerStep<Self::AccOut>> + Send + 'a
    where
        Acc: Send + 'a,
    {
        async move {
            let Some(id) = req.path_i64(self.path_param) else {
                return LayerStep::Done(StatusCode::NOT_FOUND.into_response());
            };
            let Some(model) = ArticleLoader::load_by_id(ctx.load_state(), id).await else {
                return LayerStep::Done(StatusCode::NOT_FOUND.into_response());
            };
            ctx.article = Some(model.clone());
            LayerStep::Continue(cons_tagged::<ArticleTag, _, _>(model, acc))
        }
    }
}

/// Go `LayerCreate[Article]` without SuccessURL — sets `$id` and continues.
#[derive(Clone, Copy, Debug, Default)]
pub struct ArticleCreateLayer;

impl LayerContrib for ArticleCreateLayer {
    type Contrib = HCons<
        Tagged<FormValuesTag, HashMap<String, String>>,
        HCons<Tagged<FormErrorsTag, HashMap<String, String>>, HNil>,
    >;
}

impl<Acc> ViewLayer<BenchmarkViewCtx, Acc> for ArticleCreateLayer
where
    Acc: HList + Send,
{
    type AccOut = HCons<
        Tagged<FormValuesTag, HashMap<String, String>>,
        HCons<Tagged<FormErrorsTag, HashMap<String, String>>, Acc>,
    >;

    fn run<'a>(
        &'a self,
        ctx: &'a mut BenchmarkViewCtx,
        req: &'a mut LayerRequest,
        acc: Acc,
    ) -> impl Future<Output = LayerStep<Self::AccOut>> + Send + 'a
    where
        Acc: Send + 'a,
    {
        async move {
            if req.method != Method::POST {
                return LayerStep::Continue(with_form_maps(HashMap::new(), HashMap::new(), acc));
            }
            let values = ctx.form_values().clone();
            let errors = HashMap::new();
            match ArticleCreator::create_from_form(ctx.create_state(), &values).await {
                Ok(model) => {
                    ctx.created_id = Some(ArticleCreator::created_id(&model));
                    LayerStep::Continue(with_form_maps(values, errors, acc))
                }
                Err(e) => LayerStep::Done(error_response(StatusCode::INTERNAL_SERVER_ERROR, e)),
            }
        }
    }
}

/// Go `LayerUpdate[Article]` without SuccessURL — continues with updated row in ctx.
#[derive(Clone, Copy, Debug, Default)]
pub struct ArticleUpdateLayer;

impl LayerContrib for ArticleUpdateLayer {
    type Contrib = HCons<
        Tagged<FormValuesTag, HashMap<String, String>>,
        HCons<Tagged<FormErrorsTag, HashMap<String, String>>, HNil>,
    >;
}

impl<Tail> ViewLayer<BenchmarkViewCtx, HCons<Tagged<ArticleTag, article::Model>, Tail>>
    for ArticleUpdateLayer
where
    Tail: HList + Send,
{
    type AccOut = HCons<
        Tagged<FormValuesTag, HashMap<String, String>>,
        HCons<
            Tagged<FormErrorsTag, HashMap<String, String>>,
            HCons<Tagged<ArticleTag, article::Model>, Tail>,
        >,
    >;

    fn run<'a>(
        &'a self,
        ctx: &'a mut BenchmarkViewCtx,
        req: &'a mut LayerRequest,
        acc: HCons<Tagged<ArticleTag, article::Model>, Tail>,
    ) -> impl Future<Output = LayerStep<Self::AccOut>> + Send + 'a
    where
        HCons<Tagged<ArticleTag, article::Model>, Tail>: Send + 'a,
    {
        async move {
            if req.method != Method::POST {
                return LayerStep::Continue(with_form_maps(HashMap::new(), HashMap::new(), acc));
            }
            let model = acc.head.value.clone();
            let values = ctx.form_values().clone();
            let errors = HashMap::new();
            match ArticleUpdater::update_from_form(ctx.update_state(), model, &values).await {
                Ok(updated) => {
                    ctx.article = Some(updated);
                    LayerStep::Continue(with_form_maps(values, errors, acc))
                }
                Err(e) => LayerStep::Done(error_response(StatusCode::INTERNAL_SERVER_ERROR, e)),
            }
        }
    }
}

/// Go `LayerDelete[Article]` without SuccessURL — continues to JSON 204 layer.
#[derive(Clone, Copy, Debug, Default)]
pub struct ArticleDeleteLayer;

impl LayerContrib for ArticleDeleteLayer {
    type Contrib = HNil;
}

impl<Tail> ViewLayer<BenchmarkViewCtx, HCons<Tagged<ArticleTag, article::Model>, Tail>>
    for ArticleDeleteLayer
where
    Tail: HList + Send,
{
    type AccOut = HCons<Tagged<ArticleTag, article::Model>, Tail>;

    fn run<'a>(
        &'a self,
        ctx: &'a mut BenchmarkViewCtx,
        req: &'a mut LayerRequest,
        acc: HCons<Tagged<ArticleTag, article::Model>, Tail>,
    ) -> impl Future<Output = LayerStep<Self::AccOut>> + Send + 'a
    where
        HCons<Tagged<ArticleTag, article::Model>, Tail>: Send + 'a,
    {
        async move {
            if req.method != Method::POST {
                return LayerStep::Continue(acc);
            }
            let model = acc.head.value.clone();
            match ArticleDeleter::delete_model(ctx.delete_state(), model).await {
                Ok(()) => LayerStep::Continue(acc),
                Err(e) => LayerStep::Done(error_response(StatusCode::INTERNAL_SERVER_ERROR, e)),
            }
        }
    }
}

fn with_form_maps<Acc>(
    values: HashMap<String, String>,
    errors: HashMap<String, String>,
    acc: Acc,
) -> HCons<
    Tagged<FormValuesTag, HashMap<String, String>>,
    HCons<Tagged<FormErrorsTag, HashMap<String, String>>, Acc>,
> {
    cons_tagged::<FormValuesTag, _, _>(values, cons_tagged::<FormErrorsTag, _, _>(errors, acc))
}

// ---------------------------------------------------------------------------
// JSON response layers (Go JSONResponseLayer[Article])
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct JsonListResponseLayer;

impl LayerContrib for JsonListResponseLayer {
    type Contrib = HNil;
}

impl ViewLayer<BenchmarkViewCtx, HCons<Tagged<ArticlesTag, ObjectList<article::Model>>, HNil>>
    for JsonListResponseLayer
{
    type AccOut = HCons<Tagged<ArticlesTag, ObjectList<article::Model>>, HNil>;

    fn run<'a>(
        &'a self,
        _ctx: &'a mut BenchmarkViewCtx,
        _req: &'a mut LayerRequest,
        acc: HCons<Tagged<ArticlesTag, ObjectList<article::Model>>, HNil>,
    ) -> impl Future<Output = LayerStep<Self::AccOut>> + Send + 'a
    where
        HCons<Tagged<ArticlesTag, ObjectList<article::Model>>, HNil>: Send + 'a,
    {
        async move {
            let list = acc.get_by_tag();
            let body = serde_json::to_string(&list.items).unwrap_or_else(|_| "[]".into());
            LayerStep::Done(json_response(StatusCode::OK, Body::from(body)))
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct JsonCreatedResponseLayer;

impl LayerContrib for JsonCreatedResponseLayer {
    type Contrib = HNil;
}

impl<Acc> ViewLayer<BenchmarkViewCtx, Acc> for JsonCreatedResponseLayer
where
    Acc: HList + Send,
{
    type AccOut = Acc;

    fn run<'a>(
        &'a self,
        ctx: &'a mut BenchmarkViewCtx,
        _req: &'a mut LayerRequest,
        _acc: Acc,
    ) -> impl Future<Output = LayerStep<Self::AccOut>> + Send + 'a
    where
        Acc: Send + 'a,
    {
        async move {
            let Some(id) = ctx.created_id else {
                return LayerStep::Done(error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "create did not set id",
                ));
            };
            let Some(article) = ArticleLoader::load_by_id(ctx.load_state(), id).await else {
                return LayerStep::Done(error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "created record missing",
                ));
            };
            let body = serde_json::to_string(&article).unwrap_or_else(|_| "{}".into());
            LayerStep::Done(json_response(StatusCode::CREATED, Body::from(body)))
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct JsonEntityResponseLayer;

impl LayerContrib for JsonEntityResponseLayer {
    type Contrib = HNil;
}

impl<Acc> ViewLayer<BenchmarkViewCtx, Acc> for JsonEntityResponseLayer
where
    Acc: HList + Send,
{
    type AccOut = Acc;

    fn run<'a>(
        &'a self,
        ctx: &'a mut BenchmarkViewCtx,
        _req: &'a mut LayerRequest,
        _acc: Acc,
    ) -> impl Future<Output = LayerStep<Self::AccOut>> + Send + 'a
    where
        Acc: Send + 'a,
    {
        async move {
            let Some(article) = ctx.article.as_ref() else {
                return LayerStep::Done(error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "article missing from context",
                ));
            };
            let id = article.id;
            let Some(updated) = ArticleLoader::load_by_id(ctx.load_state(), id).await else {
                return LayerStep::Done(StatusCode::NOT_FOUND.into_response());
            };
            let body = serde_json::to_string(&updated).unwrap_or_else(|_| "{}".into());
            LayerStep::Done(json_response(StatusCode::OK, Body::from(body)))
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct JsonNoContentResponseLayer;

impl LayerContrib for JsonNoContentResponseLayer {
    type Contrib = HNil;
}

impl<Acc> ViewLayer<BenchmarkViewCtx, Acc> for JsonNoContentResponseLayer
where
    Acc: HList + Send,
{
    type AccOut = Acc;

    fn run<'a>(
        &'a self,
        _ctx: &'a mut BenchmarkViewCtx,
        _req: &'a mut LayerRequest,
        _acc: Acc,
    ) -> impl Future<Output = LayerStep<Self::AccOut>> + Send + 'a
    where
        Acc: Send + 'a,
    {
        async move { LayerStep::Done(StatusCode::NO_CONTENT.into_response()) }
    }
}

fn finish_stack(step: LayerStep<impl HList>) -> Response {
    match step {
        LayerStep::Continue(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "layer stack ended without response",
        )
            .into_response(),
        LayerStep::Done(response) => response,
    }
}

async fn run_list_stack(ctx: &mut BenchmarkViewCtx, req: &mut LayerRequest) -> Response {
    let acc = match ArticleListLayer.run(ctx, req, HNil).await {
        LayerStep::Done(r) => return r,
        LayerStep::Continue(acc) => acc,
    };
    finish_stack(JsonListResponseLayer.run(ctx, req, acc).await)
}

async fn run_create_stack(ctx: &mut BenchmarkViewCtx, req: &mut LayerRequest) -> Response {
    let acc = match ArticleCreateLayer.run(ctx, req, HNil).await {
        LayerStep::Done(r) => return r,
        LayerStep::Continue(acc) => acc,
    };
    finish_stack(JsonCreatedResponseLayer.run(ctx, req, acc).await)
}

async fn run_detail_stack(ctx: &mut BenchmarkViewCtx, req: &mut LayerRequest) -> Response {
    let acc = match BenchmarkDetailLayer::new().run(ctx, req, HNil).await {
        LayerStep::Done(r) => return r,
        LayerStep::Continue(acc) => acc,
    };
    finish_stack(JsonEntityResponseLayer.run(ctx, req, acc).await)
}

async fn run_update_stack(ctx: &mut BenchmarkViewCtx, req: &mut LayerRequest) -> Response {
    let acc = match MethodOverrideLayer.run(ctx, req, HNil).await {
        LayerStep::Done(r) => return r,
        LayerStep::Continue(acc) => acc,
    };
    let acc = match BenchmarkDetailLayer::new().run(ctx, req, acc).await {
        LayerStep::Done(r) => return r,
        LayerStep::Continue(acc) => acc,
    };
    let acc = match ArticleUpdateLayer.run(ctx, req, acc).await {
        LayerStep::Done(r) => return r,
        LayerStep::Continue(acc) => acc,
    };
    finish_stack(JsonEntityResponseLayer.run(ctx, req, acc).await)
}

async fn run_delete_stack(ctx: &mut BenchmarkViewCtx, req: &mut LayerRequest) -> Response {
    let acc = match MethodOverrideLayer.run(ctx, req, HNil).await {
        LayerStep::Done(r) => return r,
        LayerStep::Continue(acc) => acc,
    };
    let acc = match BenchmarkDetailLayer::new().run(ctx, req, acc).await {
        LayerStep::Done(r) => return r,
        LayerStep::Continue(acc) => acc,
    };
    let acc = match ArticleDeleteLayer.run(ctx, req, acc).await {
        LayerStep::Done(r) => return r,
        LayerStep::Continue(acc) => acc,
    };
    finish_stack(JsonNoContentResponseLayer.run(ctx, req, acc).await)
}

pub async fn run_article_list(
    state: BenchmarkState,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let mut ctx = BenchmarkViewCtx::new(state, HashMap::new());
    let mut req = layer_request(method, uri, headers, HashMap::new());
    run_list_stack(&mut ctx, &mut req).await
}

pub async fn run_article_create(
    state: BenchmarkState,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    form_values: HashMap<String, String>,
) -> Response {
    let mut ctx = BenchmarkViewCtx::new(state, form_values);
    let mut req = layer_request(method, uri, headers, HashMap::new());
    run_create_stack(&mut ctx, &mut req).await
}

pub async fn run_article_detail(
    state: BenchmarkState,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    path: HashMap<String, String>,
) -> Response {
    let mut ctx = BenchmarkViewCtx::new(state, HashMap::new());
    let mut req = layer_request(method, uri, headers, path);
    run_detail_stack(&mut ctx, &mut req).await
}

pub async fn run_article_update(
    state: BenchmarkState,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    path: HashMap<String, String>,
    form_values: HashMap<String, String>,
) -> Response {
    let mut ctx = BenchmarkViewCtx::new(state, form_values);
    let mut req = layer_request(method, uri, headers, path);
    run_update_stack(&mut ctx, &mut req).await
}

pub async fn run_article_delete(
    state: BenchmarkState,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    path: HashMap<String, String>,
) -> Response {
    let mut ctx = BenchmarkViewCtx::new(state, HashMap::new());
    let mut req = layer_request(method, uri, headers, path);
    run_delete_stack(&mut ctx, &mut req).await
}
