// What the tests of the gates files build again and again: a gates file, what is read from it, and what is refused.
use super::*;

use deterministic_gates::config::{Gate, Gates, read_gates};
use serde_json::{Value, json};

pub fn lint() -> Value {
    json!({ "name": "lint", "severity": "error", "files": "\\.ts$", "run": ["eslint"] })
}

pub fn file(gates: &[Value]) -> String {
    json!({ "gates": gates }).to_string()
}

/// The gates of the two files, refusing the first gate with a problem: read_gates, for the tests that expect the
/// gates or one refusal.
pub fn parse_gates(shared: Option<&str>, local: Option<&str>) -> Result<Vec<Gate>, String> {
    let Gates { gates, refused, .. } = read_gates(shared, local)?;
    match refused.first() {
        Some((name, why)) => Err(format!("Gate {name}: {why}.")),
        None => Ok(gates),
    }
}

/// assert.throws with no pattern.
pub fn throws<Read>(read: Result<Read, String>) {
    assert!(read.is_err(), "nothing was refused");
}

/// assert.throws with a pattern, which JavaScript matches on the error said as a text: "Error: " and its message.
pub fn throws_as<Read>(read: Result<Read, String>, pattern: &str) {
    match read {
        Ok(_) => panic!("nothing was refused, where /{pattern}/ was expected"),
        Err(why) => {
            let said = format!("Error: {why}");
            assert!(matches(&said, pattern, ""), "/{pattern}/ does not match: {said}");
        }
    }
}

pub fn number(value: f64) -> Value {
    if value.fract() == 0.0 { json!(value as i64) } else { json!(value) }
}

/// A gate as its file writes it, field for field, less its severity: the gate keeps none, since a gate that is read
/// is never off.
pub fn shape(gate: &Gate) -> Value {
    let mut made = json!({
        "name": gate.name,
        "files": gate.files,
        "run": gate.run,
        "timeoutSeconds": number(gate.timeout_seconds),
    });
    if gate.compared {
        made["compare"] = json!("turn-start");
    }
    if let Some(ignore_lines) = &gate.ignore_lines {
        made["ignoreLines"] = json!(ignore_lines);
    }
    if let Some(line_key) = &gate.line_key {
        made["lineKey"] = json!(line_key);
    }
    if let Some(max) = gate.max_report_chars {
        made["maxReportChars"] = number(max);
    }
    if let Some(omit_lines) = &gate.omit_lines {
        made["omitLines"] = json!(omit_lines);
    }
    if let Some(codes) = &gate.broken_exit_codes {
        made["brokenExitCodes"] = json!(codes);
    }
    if let Some(each) = &gate.each {
        made["each"] = json!(each);
    }
    if let Some(prompt) = &gate.prompt {
        made["prompt"] = json!({ "text": prompt.text, "replace": prompt.replace });
    }
    if let Some(watch) = &gate.watch {
        let mut kept = json!({
            "run": watch.run,
            "sync": watch.sync,
            "cycleStart": watch.cycle_start,
            "cycleEnd": watch.cycle_end,
        });
        if let Some(failed) = &watch.failed {
            kept["failed"] = json!(failed);
        }
        if let Some(frozen) = &watch.frozen {
            kept["frozen"] = json!(frozen);
        }
        made["watch"] = kept;
    }
    made
}

/// assert.deepEqual on gates: every field of each, the severity left out.
pub fn assert_gates(gates: &[Gate], expected: &[Value]) {
    let read: Vec<Value> = gates.iter().map(shape).collect();
    let expected: Vec<Value> = expected
        .iter()
        .map(|gate| {
            let mut gate = gate.clone();
            assert_eq!(gate["severity"], "error");
            gate.as_object_mut().expect("a gate").shift_remove("severity");
            gate
        })
        .collect();
    assert_eq!(read, expected);
}

pub fn names(gates: &[Gate]) -> Vec<String> {
    gates.iter().map(|gate| gate.name.clone()).collect()
}
