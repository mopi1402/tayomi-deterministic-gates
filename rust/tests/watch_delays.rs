// The port of src/hook/watch-delays.test.ts: a gate that keeps a watch, with its delays shortened.
mod common;
use common::*;

use serde_json::json;

/// Takes the shortened wait between two touches away when the test ends, as the finally of the TypeScript test does.
struct Resync;

impl Drop for Resync {
    fn drop(&mut self) {
        unsafe { std::env::remove_var("GATES_WATCH_RESYNC_MS") };
    }
}

// The wait between two touches is shortened through the environment, which every stop meanwhile reads: one at a time.

// "fails a watch that never opens a cycle for its sync file, and says to give it another"
#[test]
fn fails_a_watch_that_never_opens_a_cycle_for_its_sync_file_and_says_to_give_it_another() {
    let _serial = serial();
    let agent = session();
    unsafe { std::env::set_var("GATES_WATCH_RESYNC_MS", "30") };
    let _reset = Resync;
    // A sync file the watch does not look at, as a tsconfig Angular 21 does not rebuild for.
    let repo = watched_with(&agent, gate_with(&["watch.mjs"], json!({ "sync": "other.sync" })));
    write_file(&repo, "other.sync", "");
    assert_fails_a_clean_turn(
        &agent,
        &repo,
        r"opens no cycle when the date of its watch\.sync, other\.sync, changes",
    );
}

// The idle delay is shortened through the environment, which every watch started meanwhile reads: one at a time.

// "stops the watch once its repo has had no prompt nor stop for the idle delay, and starts it at the next prompt"
#[test]
fn stops_the_watch_once_its_repo_has_had_no_prompt_nor_stop_for_the_idle_delay_and_starts_it_at_the_next_prompt() {
    let _serial = serial();
    let agent = session();
    idle_after(2000, || {
        let repo = started_a_while_ago(&agent);
        agent.prompt(&repo);
        sleep(800);
        // Longer than the delay since the session started, shorter since the prompt.
        assert_eq!(events(&repo, 1), ["started"]);
        assert_eq!(events(&repo, 2), ["started", "stopped"]);
        agent.prompt(&repo);
        assert_eq!(events(&repo, 3), ["started", "stopped", "started"]);
    });
}

// "counts a stop that skips the gate as activity, which keeps the watch from stopping for idleness"
#[test]
fn counts_a_stop_that_skips_the_gate_as_activity_which_keeps_the_watch_from_stopping_for_idleness() {
    let _serial = serial();
    let agent = session();
    idle_after(2000, || {
        let repo = started_a_while_ago(&agent);
        write_file(&repo, "notes.md", "words");
        agent.stop(&repo);
        sleep(800);
        // Longer than the delay since the session started, shorter since the stop.
        assert_eq!(events(&repo, 1), ["started"]);
    });
}

// "starts again at the stop a watch stopped for idleness during a long turn, and judges the turn on it"
#[test]
fn starts_again_at_the_stop_a_watch_stopped_for_idleness_during_a_long_turn_and_judges_the_turn_on_it() {
    let _serial = serial();
    let agent = session();
    idle_after(1000, || {
        let repo = watched_with(&agent, gate_with(&["watch.mjs", "events.log"], json!({})));
        agent.prompt(&repo);
        assert_eq!(events(&repo, 2), ["started", "stopped"]);
        write_file(&repo, "a.ts", "broken");
        assert_sent_back_for(&agent.stop(&repo), "a.ts");
    });
}
