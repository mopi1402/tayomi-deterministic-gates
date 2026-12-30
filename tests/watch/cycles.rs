// The turn is judged on the last cycle of the watch.
use crate::common::watch::*;
use crate::common::*;
use crate::sim::Sim;
use crate::world::Habits;
use crate::{judged, simulated};
use deterministic_gates::config::Gate;
use deterministic_gates::outcome::Outcome;
use deterministic_gates::watch::report;
use serde_json::json;

// "sends the agent back with the failing lines of the last cycle of the watch the prompt started"
#[test]
fn fails_on_the_failing_lines_of_the_last_cycle_of_the_watch_the_prompt_started() {
    let (gate, sim) = simulated(gate(), Habits::default());
    sim.prompt();
    sim.write("a.ts", "broken");
    let stopped = judged(&sim, &gate, &["a.ts"], None);
    assert!(!stopped.ok && !stopped.broken && !stopped.timed_out);
    assert_eq!(stopped.output, "FAIL a.ts\ndone");
}

// "starts the watch at the stop when no hook started it, and judges the turn on it"
#[test]
fn starts_the_watch_at_the_stop_when_no_hook_started_it_and_judges_the_turn_on_it() {
    let (gate, sim) = simulated(gate(), Habits::default());
    sim.write("a.ts", "broken");
    assert_eq!(judged(&sim, &gate, &["a.ts"], None).output, "FAIL a.ts\ndone");
    assert_eq!(sim.started(), 1);
}

// "passes a turn that fixes the failure, judged on the last cycle alone"
#[test]
fn passes_a_turn_that_fixes_the_failure_judged_on_the_last_cycle_alone() {
    let (gate, sim) = simulated(gate(), Habits::default());
    sim.prompt();
    sim.write("a.ts", "broken");
    assert!(!judged(&sim, &gate, &["a.ts"], None).ok);
    sim.write("a.ts", "fixed");
    let stopped = judged(&sim, &gate, &["a.ts"], None);
    assert!(stopped.ok, "{}", stopped.output);
    assert_eq!(stopped.report.as_deref(), Some("done"));
}

/// A compared watch whose repo held a failure as the turn started, with its report of the turn start.
fn compared_from_a_failure() -> (Gate, Sim, Option<String>) {
    let (gate, sim) = simulated(compared(), Habits::default());
    sim.write("old.ts", "broken");
    sim.prompt();
    let start = report(&sim, &gate, gate.watch.as_ref().expect("a watch")).expect("a report");
    (gate, sim, start)
}

// "sends the agent back with only the lines a compared watch added since the turn started"
#[test]
fn fails_on_only_the_lines_a_compared_watch_added_since_the_turn_started() {
    let (gate, sim, start) = compared_from_a_failure();
    assert_eq!(start.as_deref(), Some("FAIL old.ts\ndone"));
    sim.write("a.ts", "broken");
    let stopped = judged(&sim, &gate, &["a.ts"], start.as_deref());
    assert!(!stopped.ok);
    assert_eq!(stopped.output, "FAIL a.ts");
}

// "passes a turn whose compared watch prints only the failures the turn started with"
#[test]
fn passes_a_turn_whose_compared_watch_prints_only_the_failures_the_turn_started_with() {
    let (gate, sim, start) = compared_from_a_failure();
    sim.write("a.ts", "fine");
    let stopped = judged(&sim, &gate, &["a.ts"], start.as_deref());
    assert!(stopped.ok, "{}", stopped.output);
}

// "sends the agent back with the lines a failed build prints after the line that ends its cycle"
#[test]
fn fails_on_the_lines_a_failed_build_prints_after_the_line_that_ends_its_cycle() {
    let (gate, sim) = simulated(gate(), Habits::default());
    sim.prompt();
    sim.write("a.ts", "syntax");
    let stopped = judged(&sim, &gate, &["a.ts"], None);
    assert!(!stopped.ok);
    assert_eq!(stopped.output, "build failed\nerror: a.ts");
}

// "sends the agent back with the last lines of a watch that exited"
#[test]
fn breaks_on_a_watch_that_exited_with_its_last_lines() {
    let (gate, sim) = simulated(gate(), Habits::default());
    sim.prompt();
    sim.write("a.ts", "crash");
    let stopped: Outcome = judged(&sim, &gate, &["a.ts"], None);
    assert!(stopped.broken && !stopped.ok);
    assert!(
        matches(&stopped.output, r"^The watch stopped\. Its last lines:\n[^]*crashing on a\.ts$", ""),
        "{}",
        stopped.output
    );
}

// "shows out of time, without sending the agent back, a watch whose cycle is still open when time runs out"
#[test]
fn is_out_of_time_and_not_red_on_a_watch_whose_cycle_is_still_open_when_time_runs_out() {
    let mut entry = gate_with(&["watch.mjs"], json!({ "cycleEnd": "^never$" }));
    entry["timeoutSeconds"] = json!(2);
    let (gate, sim) = simulated(entry, Habits::default());
    sim.prompt();
    sim.write("a.ts", "broken");
    let stopped = judged(&sim, &gate, &["a.ts"], None);
    assert!(stopped.timed_out && !stopped.ok && !stopped.broken);
    assert_eq!(stopped.ms, 2000.0);
}
