#![feature(impl_trait_in_assoc_type)]
#![recursion_limit = "512"]

mod benchmark;

use std::net::SocketAddr;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use lariv_rs::{
    app::{App, MountedApp},
    config::{AppConfig, AppConfigTag, ConfigCapability, ConfigTag},
    http::{HttpTag, MountRoutes, ProvideRequestCaps, into_axum_router},
    traits::get::GetByTag,
};
use tower::{Layer, make::Shared};
use tower_http::{compression::CompressionLayer, normalize_path::NormalizePathLayer};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("warn".parse()?))
        .init();

    let args: Vec<String> = std::env::args().collect();
    if args.len() > 1 && args[1] == "serve" {
        return serve_with_compression().await;
    }

    let app = App::new_web_app();
    let app = benchmark::install(app);
    let app = app.load_config("config.toml").await?;
    let app = app.mount();
    app.run().await
}

async fn serve_with_compression() -> anyhow::Result<()> {
    let app = App::new_web_app();
    let app = benchmark::install(app);
    let app = app.load_config("config.toml").await?;
    let mounted = app.mount();
    mounted.run_migrations().await?;
    serve_benchmark(&mounted).await
}

async fn serve_benchmark<M, CfgIdx, Configs, AppCfgIdx, HttpIdx, Routes, SlotIdx>(
    app: &MountedApp<M>,
) -> anyhow::Result<()>
where
    M: GetByTag<ConfigTag, CfgIdx, Value = ConfigCapability<Configs>>,
    Configs: GetByTag<AppConfigTag, AppCfgIdx, Value = AppConfig>,
    M: GetByTag<HttpTag, HttpIdx, Value = std::sync::Arc<lariv_rs::http::HttpCapability<Routes>>>,
    M: GetByTag<
            lariv_rs::components::slots::SlotTag,
            SlotIdx,
            Value = lariv_rs::components::SharedChromeFolder,
        >,
    M: ProvideRequestCaps + Clone + Send + Sync + 'static,
    Routes: MountRoutes + Clone,
{
    let bind = app
        .get_capability_output::<ConfigTag, CfgIdx>()
        .get::<AppConfigTag, AppCfgIdx>()
        .bind_addr()
        .to_string();

    let router = into_axum_router(app).layer(CompressionLayer::new());
    let service = NormalizePathLayer::trim_trailing_slash().layer(router);

    let addr: SocketAddr = bind.parse()?;
    tracing::info!(%addr, "listening");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, Shared::new(service)).await?;
    Ok(())
}
