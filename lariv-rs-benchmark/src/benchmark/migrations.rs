use sea_orm_migration::prelude::*;

use super::BenchmarkTag;

mod m20260803_000001_create_articles_table;

#[derive(Clone, Copy, Default)]
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![Box::new(m20260803_000001_create_articles_table::Migration)]
    }
}

lariv_rs::define_register_migrations! {
    plugin: BenchmarkTag;
    migrator: Migrator;
}
