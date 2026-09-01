mod counter;
mod crud;
mod task;
mod websocket;

pub use counter::run_counter_benchmark;
pub use crud::run_crud_benchmark;
pub use task::run_task_benchmark;
pub use websocket::{WS_STAGES, run_websocket_benchmark};
