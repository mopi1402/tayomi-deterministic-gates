// The engine of deterministic-gates, as the library its program and its tests are built on.
#[cfg(not(unix))]
compile_error!("this port reads processes and signals as a Unix system gives them");

pub mod check;
pub mod command;
pub mod compare;
pub mod config;
pub mod engine;
pub mod head;
pub mod helpers;
pub mod hook;
pub mod js;
pub mod outcome;
pub mod projects;
pub mod report;
pub mod report_cache;
pub mod run;
pub mod send_back;
pub mod snapshot;
pub mod turn_state;
pub mod waive;
pub mod watch;
