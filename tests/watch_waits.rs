// A gate that keeps a watch: a watch that is slow to answer, or does not answer in time.
mod common;
use common::*;

use serde_json::json;

// "waits for a watch that is slow to see a change, and judges the turn on the cycle it asked for"
#[test]
fn waits_for_a_watch_that_is_slow_to_see_a_change_and_judges_the_turn_on_the_cycle_it_asked_for() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs", "", "1000"], json!({})));
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "broken");
    assert_sent_back_for(&agent.stop(&repo), "a.ts");
}

// "judges a change to a file the watch never reads on the cycle the watch answers with"
#[test]
fn judges_a_change_to_a_file_the_watch_never_reads_on_the_cycle_the_watch_answers_with() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    let stopped = stop_on_unread_file(&agent, &repo);
    // The watch answers the engine as for any other turn, so the gate is judged, not out of time.
    let_go_showing(&stopped, r"1\/1 gates green");
}

// "shows out of time, never green, a watch that opens no cycle when asked, whatever its last cycle says"
#[test]
fn shows_out_of_time_never_green_a_watch_that_opens_no_cycle_when_asked_whatever_its_last_cycle_says() {
    let _serial = serial();
    let agent = session();
    // A sync file the watch does not look at: it never answers, so no cycle is known to hold the turn.
    let mut entry = gate_with(&["watch.mjs"], json!({ "sync": "other.sync" }));
    entry["timeoutSeconds"] = json!(3);
    let repo = watched_with(&agent, entry);
    write_file(&repo, "other.sync", "");
    let stopped = stop_on_unread_file(&agent, &repo);
    let_go_showing(&stopped, r"0\/1 gates green in .* · 1 out of time");
}

// "judges, at the next stop the watch answers, the files of a turn it was out of time for"
#[test]
fn judges_at_the_next_stop_the_watch_answers_the_files_of_a_turn_it_was_out_of_time_for() {
    let _serial = serial();
    let agent = session();
    // A first cycle much longer than the time of the gate: the stop of the first turn is out of time, even when a
    // busy machine makes the prompt before it slow.
    let mut entry = gate_with(&["watch.mjs", "", "300", "5500"], json!({}));
    entry["timeoutSeconds"] = json!(2);
    let repo = watched_with(&agent, entry);
    write_file(&repo, "a.ts", "fine");
    agent.prompt(&repo);
    // Broken once the watch has read it, and before it looks for changes: it never sees this change by itself.
    sleep(1000);
    write_file(&repo, "a.ts", "broken");
    let late = agent.stop(&repo);
    assert!(matches(&shown(&late), r"1 out of time", ""), "shown: {}", shown(&late));
    sleep(3000);
    // The next turn changes another file: the one the watch still owes a cycle for is asked for again with it.
    agent.prompt(&repo);
    write_file(&repo, "b.ts", "fine");
    assert_sent_back_for(&agent.stop(&repo), "a.ts");
}
