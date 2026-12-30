// What a check says: a summary to its owner, the failed reports to the agent, and results to a tool.
mod agent;
mod failed;
mod results;
mod summary;

pub use agent::{failures, tools_to_install};
pub use failed::{excerpt, reports};
pub use results::results;
pub use summary::{broken, duration, summary, tools_missing};
