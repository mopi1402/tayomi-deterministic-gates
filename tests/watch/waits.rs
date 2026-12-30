// A watch that is slow to answer, misses a change, or does not answer in time.
use crate::common::watch::*;
use crate::common::*;
use crate::world::Habits;
use crate::{judged, simulated};
use serde_json::json;

// "waits for a watch that is slow to see a change, and judges the turn on the cycle it asked for"
#[test]
fn waits_for_a_watch_that_is_slow_to_see_a_change_and_judges_the_turn_on_the_cycle_it_asked_for() {
    let (gate, sim) = simulated(gate(), Habits { poll_ms: 1000.0, ..Habits::default() });
    sim.prompt();
    sim.write("a.ts", "broken");
    assert_eq!(judged(&sim, &gate, &["a.ts"], None).output, "FAIL a.ts\ndone");
}

// "judges a change to a file the watch never reads on the cycle the watch answers with"
#[test]
fn judges_a_change_to_a_file_the_watch_never_reads_on_the_cycle_the_watch_answers_with() {
    let (gate, sim) = simulated(gate(), Habits::default());
    sim.prompt();
    sim.write("unused/b.ts", "broken");
    // The watch answers the engine as for any other turn, so the gate is judged, not out of time.
    let stopped = judged(&sim, &gate, &["unused/b.ts"], None);
    assert!(stopped.ok, "{}", stopped.output);
}

// "shows out of time, never green, a watch that opens no cycle when asked, whatever its last cycle says"
#[test]
fn is_out_of_time_never_green_on_a_watch_that_opens_no_cycle_when_asked_whatever_its_last_cycle_says() {
    // A sync file the watch does not look at: it never answers, so no cycle is known to hold the turn.
    let mut entry = gate_with(&["watch.mjs"], json!({ "sync": "other.sync" }));
    entry["timeoutSeconds"] = json!(3);
    let (gate, sim) = simulated(entry, Habits::default());
    sim.write("other.sync", "");
    sim.prompt();
    sim.write("unused/b.ts", "broken");
    let stopped = judged(&sim, &gate, &["unused/b.ts"], None);
    assert!(stopped.timed_out && !stopped.ok && !stopped.broken, "{}", stopped.output);
}

// "fails a watch that never opens a cycle for its sync file, and says to give it another"
#[test]
fn breaks_on_a_watch_that_never_opens_a_cycle_for_its_sync_file_and_says_to_give_it_another() {
    // A sync file the watch does not look at, as a tsconfig Angular 21 does not rebuild for.
    let (gate, sim) = simulated(gate_with(&["watch.mjs"], json!({ "sync": "other.sync" })), Habits::default());
    sim.write("other.sync", "");
    sim.prompt();
    sim.write("unused/b.ts", "fine");
    let stopped = judged(&sim, &gate, &["unused/b.ts"], None);
    assert!(stopped.broken, "{}", stopped.output);
    let why = r"opens no cycle when the date of its watch\.sync, other\.sync, changes";
    assert!(matches(&stopped.output, why, ""), "{}", stopped.output);
    // One look before the first touch, then five touches, each wait twice the one before: 1 + 2 + 4 + 8 + 16 s.
    assert_eq!(stopped.ms, 31_100.0);
}

// "judges, at the next stop the watch answers, the files of a turn it was out of time for"
#[test]
fn judges_at_the_next_stop_the_watch_answers_the_files_of_a_turn_it_was_out_of_time_for() {
    // A first cycle much longer than the time of the gate: the stop of the first turn is out of time.
    let mut entry = gate();
    entry["timeoutSeconds"] = json!(2);
    let (gate, sim) = simulated(entry, Habits { first_ms: 5500.0, ..Habits::default() });
    sim.write("a.ts", "fine");
    sim.prompt();
    // Broken once the watch has read it, and before it looks for changes: it never sees this change by itself.
    sim.pass(1000);
    sim.write("a.ts", "broken");
    assert!(judged(&sim, &gate, &["a.ts"], None).timed_out);
    sim.pass(3000);
    // The next turn changes another file: the one the watch still owes a cycle for is asked for again with it.
    sim.write("b.ts", "fine");
    assert_eq!(judged(&sim, &gate, &["b.ts"], None).output, "FAIL a.ts\ndone");
    // Paid: a later turn asks for its own files alone.
    assert!(sim.owes().is_empty());
}

// "judges a change made while the watch built for the first time, after it read the files, before it looked for changes"
#[test]
fn judges_a_change_made_while_the_watch_built_for_the_first_time_after_it_read_the_files_before_it_looked_for_changes()
{
    let (gate, sim) = simulated(gate(), Habits { first_ms: 1500.0, ..Habits::default() });
    sim.write("a.ts", "fine");
    sim.prompt();
    sim.pass(500);
    sim.write("a.ts", "broken");
    assert_eq!(judged(&sim, &gate, &["a.ts"], None).output, "FAIL a.ts\ndone");
}

// "judges a change the watch missed, when a change of another file opens the cycle its own touch did not"
#[test]
fn judges_a_change_the_watch_missed_when_a_change_of_another_file_opens_the_cycle_its_own_touch_did_not() {
    // The watch says its first cycle has ended 600 ms before it looks for changes: a touch made in between is lost.
    let habits = Habits { poll_ms: 100.0, first_ms: 1500.0, follow_ms: 600.0 };
    let (gate, sim) = simulated(gate(), habits);
    sim.write("a.ts", "fine");
    sim.write("other.ts", "fine");
    sim.prompt();
    sim.pass(500);
    sim.write("a.ts", "broken");
    // Another gate, or another session, keeps changing a file meanwhile: the watch opens a cycle for it, which is
    // no answer to a touch the watch did not see.
    sim.keeps_touching("other.ts", 250.0, 3000.0);
    assert_eq!(judged(&sim, &gate, &["a.ts"], None).output, "FAIL a.ts\ndone");
}
