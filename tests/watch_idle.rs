// A gate that keeps a watch: the watch stops when its repo is idle, with that delay shortened.
mod common;
use common::*;

use serde_json::json;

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
