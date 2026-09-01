use sea_orm::DatabaseConnection;

#[derive(Clone)]
pub struct BenchmarkState {
    pub db: DatabaseConnection,
}

impl BenchmarkState {
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }
}
