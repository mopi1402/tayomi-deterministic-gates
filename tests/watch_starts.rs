// A gate that keeps a watch: how a watch starts, starts again, and leaves the one of another version.
mod common;
use common::watch::*;
use common::*;

use serde_json::json;

/// A watch of another version, removed when the test ends, as the finally of the TypeScript test does.
struct Removed(OtherWatch);

impl Drop for Removed {
    fn drop(&mut self) {
        self.0.remove();
    }
}

// "fails a watch whose sync file does not exist, and says so"
#[test]
fn fails_a_watch_whose_sync_file_does_not_exist_and_says_so() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs"], json!({ "sync": "missing.sync" })));
    assert_fails_a_clean_turn(&agent, &repo, r"its watch\.sync, missing\.sync, does not exist");
}

// "judges each of two sessions that stop at the same instant on the watch they share"
#[test]
fn judges_each_of_two_sessions_that_stop_at_the_same_instant_on_the_watch_they_share() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    let other = session();
    agent.prompt(&repo);
    other.prompt(&repo);
    write_file(&repo, "a.ts", "broken");
    let stops = std::thread::scope(|scope| {
        let first = scope.spawn(|| agent.stop(&repo));
        let second = scope.spawn(|| other.stop(&repo));
        [first.join().expect("the first stop"), second.join().expect("the second stop")]
    });
    for stopped in &stops {
        assert_sent_back_for(stopped, "a.ts");
    }
}

// "sends the agent back with the last lines of a watch that exited, and starts it again at the next prompt"
#[test]
fn sends_the_agent_back_with_the_last_lines_of_a_watch_that_exited_and_starts_it_again_at_the_next_prompt() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "crash");
    let stopped = agent.stop(&repo);
    assert_eq!(field(&stopped, "decision"), Some(json!("block")));
    assert!(
        matches(
            &said(&stopped, "reason"),
            r"^## tests\nThis gate broke instead of reporting: .*\nThe watch stopped\. Its last lines:\n(.+\n)*crashing on a\.ts$",
            "m"
        ),
        "reason: {}",
        said(&stopped, "reason")
    );
    write_file(&repo, "a.ts", "fixed");
    agent.prompt(&repo);
    write_file(&repo, "b.ts", "broken");
    let again = agent.stop(&repo);
    assert!(matches(&said(&again, "reason"), r"^## tests\nFAIL b\.ts$", "m"), "reason: {}", said(&again, "reason"));
}

// "starts the watch as soon as the session starts"
#[test]
fn starts_the_watch_as_soon_as_the_session_starts() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs", "events.log"], json!({})));
    assert_eq!(agent.start(&repo, "startup"), None);
    assert_eq!(events(&repo, 1), ["started"]);
}

// "stops the watch another version of the engine started for the gate, once its last session uses the one of this version"
#[test]
fn stops_the_watch_another_version_of_the_engine_started_for_the_gate_once_its_last_session_uses_the_one_of_this_version()
 {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    let mut older = Removed(watch_of_another_version(&repo, &[&agent.id]));
    agent.prompt(&repo);
    assert!(older.0.stopped_within(3000));
}

// "keeps the watch of another version that another session still uses, and the one of another repo"
#[test]
fn keeps_the_watch_of_another_version_that_another_session_still_uses_and_the_one_of_another_repo() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    let mut shared = Removed(watch_of_another_version(&repo, &[&agent.id, "neighbour"]));
    let mut elsewhere = Removed(watch_of_another_version(&agent.repo(), &[&agent.id]));
    agent.prompt(&repo);
    assert!(!shared.0.stopped_within(1000));
    assert!(!elsewhere.0.stopped_within(0));
}
