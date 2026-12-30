// A gate that keeps a watch, judged on a simulated watch: no process, no folder, and a clock that moves only when the
// engine waits. The watch the engine really keeps has its own tests, in the watch_* files beside this folder.
#[path = "../common/mod.rs"]
mod common;
mod cycles;
mod sim;
mod waits;
mod world;

use deterministic_gates::config::{Gate, read_gates};
use deterministic_gates::outcome::Outcome;
use deterministic_gates::watch::judge;
use serde_json::{Value, json};
use sim::Sim;
use world::Habits;

/// The gate of an entry of a gates file, with its watch simulated.
pub fn simulated(entry: Value, habits: Habits) -> (Gate, Sim) {
    let file = json!({ "gates": [entry] }).to_string();
    let mut read = read_gates(Some(&file), None).expect("a gates file");
    assert!(read.refused.is_empty(), "{:?}", read.refused);
    let gate = read.gates.remove(0);
    let sim = Sim::of(&gate, habits);
    (gate, sim)
}

/// The turn that changed these files, judged on the simulated watch, with the report of the turn start if any.
pub fn judged(sim: &Sim, gate: &Gate, files: &[&str], start: Option<&str>) -> Outcome {
    let files: Vec<String> = files.iter().map(|file| file.to_string()).collect();
    let watch = gate.watch.as_ref().expect("a gate that keeps a watch");
    judge(sim, gate, watch, &files, start, false).expect("the watch is judged")
}
