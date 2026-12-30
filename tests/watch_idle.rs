// A gate that keeps a watch: the watch stops when its repo is idle, with that delay shortened.
mod common;
use common::watch::*;
use common::*;

use serde_json::json;
use std::sync::Once;
use std::time::{Duration, SystemTime};

static SHORTENED: Once = Once::new();

/// Called first by each test of this file: the idle delay of the watches is 3 s for all of them, set once before any
/// of them reads the environment, so they run together. No test counts on something happening before an instant: a
/// machine that runs every test file at once only makes them longer.
fn idle_after_3s() {
    supervised();
    SHORTENED.call_once(|| unsafe { std::env::set_var("GATES_WATCH_IDLE_MS", "3000") });
}

/// A repo with a watch that writes its life in events.log, started by the start of the session.
fn started(agent: &Agent) -> String {
    let repo = watched_with(agent, gate_with(&["watch.mjs", "events.log"], json!({})));
    agent.start(&repo, "startup");
    assert_eq!(events(&repo, 1), ["started"]);
    repo
}

/// The life of the watch once idleness stopped it: the delay and the time between two looks of its supervisor are
/// longer together than a test waits for a line otherwise.
fn stopped_for_idleness(repo: &str) -> Vec<String> {
    events_within(repo, 2, 10_000)
}

/// The file whose date tells the supervisor of the watch when its repo was last used.
fn activity(repo: &str) -> String {
    let version = deterministic_gates::engine::engine_version().unwrap_or_default();
    join(&watch_folder(repo, &version), "activity")
}

fn recorded_at(repo: &str) -> SystemTime {
    std::fs::metadata(activity(repo)).and_then(|meta| meta.modified()).expect("an activity recorded")
}

// "stops the watch once its repo has had no prompt nor stop for the idle delay, and starts it at the next prompt"
#[test]
fn stops_the_watch_once_its_repo_has_had_no_prompt_nor_stop_for_the_idle_delay_and_starts_it_at_the_next_prompt() {
    idle_after_3s();
    let agent = session();
    let repo = started(&agent);
    assert_eq!(stopped_for_idleness(&repo), ["started", "stopped"]);
    agent.prompt(&repo);
    assert_eq!(events(&repo, 3), ["started", "stopped", "started"]);
}

#[test]
fn keeps_the_watch_past_the_idle_delay_while_the_last_activity_of_its_repo_is_more_recent() {
    idle_after_3s();
    let agent = session();
    let repo = started(&agent);
    // An activity dated a minute from now stays recent however long the test takes.
    let file = std::fs::File::options().write(true).open(activity(&repo)).expect("an activity recorded");
    file.set_modified(SystemTime::now() + Duration::from_secs(60)).expect("a date set");
    // The delay, and the quarter of it the supervisor lets pass between two looks.
    sleep(4500);
    assert_eq!(events(&repo, 1), ["started"]);
}

#[test]
fn records_a_prompt_as_activity_of_the_repo() {
    idle_after_3s();
    let agent = session();
    let repo = started(&agent);
    let before = recorded_at(&repo);
    sleep(20);
    agent.prompt(&repo);
    assert!(recorded_at(&repo) > before);
}

// "counts a stop that skips the gate as activity, which keeps the watch from stopping for idleness"
#[test]
fn records_a_stop_that_skips_the_gate_as_activity_of_the_repo() {
    idle_after_3s();
    let agent = session();
    let repo = started(&agent);
    let before = recorded_at(&repo);
    sleep(20);
    write_file(&repo, "notes.md", "words");
    agent.stop(&repo);
    assert!(recorded_at(&repo) > before);
}

// "starts again at the stop a watch stopped for idleness during a long turn, and judges the turn on it"
#[test]
fn starts_again_at_the_stop_a_watch_stopped_for_idleness_during_a_long_turn_and_judges_the_turn_on_it() {
    idle_after_3s();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs", "events.log"], json!({})));
    agent.prompt(&repo);
    assert_eq!(stopped_for_idleness(&repo), ["started", "stopped"]);
    write_file(&repo, "a.ts", "broken");
    assert_sent_back_for(&agent.stop(&repo), "a.ts");
}
