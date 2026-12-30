// What the tests of the reports build again and again: the words of a repo for its gates, and a long report.

use super::gate_of;
use deterministic_gates::check::Wording;
use deterministic_gates::config::{Gate, Prompt};

// What the repo says of a gate, where the TypeScript tests give an object with its name and the fields they set.
pub fn worded(name: &str) -> Gate {
    gate_of(name, "", &[], false, 0.0)
}

pub fn wording_of(gates: Vec<Gate>) -> Wording {
    Wording { gates, ..Default::default() }
}

pub fn prompt(text: &str, replace: bool) -> Prompt {
    Prompt { text: text.into(), replace }
}

pub fn long() -> String {
    (0..200).map(|at| format!("main.go:{at}: a problem")).collect::<Vec<_>>().join("\n")
}
