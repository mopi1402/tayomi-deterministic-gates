// A check for a tool to read, such as a CI or a script.
use crate::check::CheckedTurn;
use crate::js::round;
use crate::outcome::Outcome;
use serde_json::{Value, json};

fn gate_result(outcome: &Outcome) -> Value {
    let (name, duration_ms) = (&outcome.name, round(outcome.ms));
    if outcome.ok {
        return json!({ "name": name, "status": "passed", "durationMs": duration_ms });
    }
    if outcome.timed_out {
        return json!({ "name": name, "status": "timed-out", "durationMs": duration_ms });
    }
    let status = if outcome.broken { "broken" } else { "failed" };
    json!({ "name": name, "status": status, "durationMs": duration_ms, "report": outcome.output })
}

/**
 * A check for a tool to read, such as a CI or a script, where the summary is for its owner and the send-back for the
 * agent: whether it passed, which a gate out of time keeps it from, each gate with its status and its whole report,
 * and the notes of the check.
 */
pub fn results(turn: &CheckedTurn) -> Value {
    let mut gates: Vec<Value> = turn.outcomes.iter().map(gate_result).collect();
    gates.extend(turn.skipped.iter().map(|name| json!({ "name": name, "status": "skipped" })));
    gates.extend(turn.not_judged.iter().map(|name| json!({ "name": name, "status": "not-judged" })));
    let notes: Vec<&str> = turn.note.as_deref().map(|note| note.split('\n').collect()).unwrap_or_default();
    json!({
        "ok": turn.outcomes.iter().all(|outcome| outcome.ok),
        "durationMs": round(turn.ms),
        "gates": gates,
        "notes": notes,
    })
}
