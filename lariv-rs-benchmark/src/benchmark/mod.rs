pub mod entities;
pub mod handlers;
pub mod layers;
pub mod migrations;
pub mod routes;
pub mod state;

use frunk::{HCons, hlist::HList};

use lariv_rs::plugin_install::define_plugin_install;
use lariv_rs::{
    app::App,
    capability::{CapStore, define_passthrough_cap},
    db::{DbCap, DbTag},
    hooks::AttachState,
    traits::{
        add::{AddCapability, CapTagAbsent},
        get::GetByCapTag,
    },
};

use state::BenchmarkState;

pub struct BenchmarkTag;

define_passthrough_cap!(BenchmarkStateCap, BenchmarkTag, BenchmarkState);

define_plugin_install! {
    plugin: BenchmarkTag;
    steps: [
        migrations(migrations::Hook),
        http(routes::Hook),
        state(StateHook),
    ]
}

#[derive(Clone, Copy, Default)]
pub struct StateHook;

impl<L, DbIdx, TagProof> AttachState<L, (DbIdx, TagProof)> for StateHook
where
    L: GetByCapTag<DbTag, DbIdx, Value = DbCap>,
    L: HList + CapTagAbsent<BenchmarkTag, TagProof>,
{
    type Output = HCons<BenchmarkStateCap, L>;

    fn attach_state(app: App<L>) -> App<Self::Output> {
        let conn = app.get_capability::<DbTag, DbIdx>().items.conn.clone();
        app.add_capability(CapStore::with_items(BenchmarkState::new(conn)))
    }
}
