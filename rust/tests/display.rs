// The port of src/hook/display.test.ts, one test for one.
mod common;
use common::*;

use deterministic_gates::hook::display_of;
use deterministic_gates::waive::hide_waives;
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

const WAIVE: &str = r#"[deterministic-gates:lint]: waive "the rule contradicts the task""#;

fn shown(output: Option<&str>) -> Option<Value> {
    let parsed: Value = serde_json::from_str(output?).expect("the hook prints JSON");
    Some(parsed["hookSpecificOutput"].clone())
}

// "takes out every waive line with its line ending, and leaves the rest as it is"
#[test]
fn takes_out_every_waive_line_with_its_line_ending_and_leaves_the_rest_as_it_is() {
    let _serial = serial();
    let text = ["I leave a gate red.", "", WAIVE, "[deterministic-gates:tests]: waive (a question first)", "End."];
    assert_eq!(hide_waives(&text.join("\n")), "I leave a gate red.\n\nEnd.");
}

// "leaves another tag, prose quoting the syntax, and a line with no reason"
#[test]
fn leaves_another_tag_prose_quoting_the_syntax_and_a_line_with_no_reason() {
    let _serial = serial();
    let text = [
        r#"[view:lint]: waive "not ours""#.to_string(),
        format!("Write {WAIVE} to waive it."),
        "[deterministic-gates:lint]: waive".to_string(),
    ]
    .join("\n");
    assert_eq!(hide_waives(&text), text);
}

// "shows a batch without its waive lines"
#[test]
fn shows_a_batch_without_its_waive_lines() {
    let _serial = serial();
    let input = json!({ "delta": format!("Done.\n\n{WAIVE}\n") }).to_string();
    assert_eq!(
        shown(display_of(&input).as_deref()),
        Some(json!({ "hookEventName": "MessageDisplay", "displayContent": "Done.\n\n" }))
    );
}

// "shows nothing for a batch that is only a waive line, the last one ending mid-line"
#[test]
fn shows_nothing_for_a_batch_that_is_only_a_waive_line_the_last_one_ending_mid_line() {
    let _serial = serial();
    let input = json!({ "delta": WAIVE, "final": true }).to_string();
    assert_eq!(
        shown(display_of(&input).as_deref()),
        Some(json!({ "hookEventName": "MessageDisplay", "displayContent": "" }))
    );
}

// "answers nothing for a batch with no waive line, or a payload it cannot read"
#[test]
fn answers_nothing_for_a_batch_with_no_waive_line_or_a_payload_it_cannot_read() {
    let _serial = serial();
    assert_eq!(display_of(&json!({ "delta": "Done.\n" }).to_string()), None);
    assert_eq!(display_of("not json"), None);
    assert_eq!(display_of(&json!({ "delta": 3 }).to_string()), None);
}

// "runs as the command the hooks name"
#[test]
fn runs_as_the_command_the_hooks_name() {
    let _serial = serial();
    let input = json!({ "hook_event_name": "MessageDisplay", "delta": format!("{WAIVE}\n") }).to_string();
    // The hooks name the display command of the program, where the TypeScript engine runs display.ts on Node.
    let mut ran = Command::new(env!("CARGO_BIN_EXE_deterministic-gates"))
        .arg("display")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program runs");
    ran.stdin.take().expect("an input").write_all(input.as_bytes()).expect("the input is written");
    let done = ran.wait_with_output().expect("the program ends");
    let stdout = String::from_utf8_lossy(&done.stdout).into_owned();
    assert_eq!(done.status.code(), Some(0));
    assert_eq!(shown(Some(&stdout)), Some(json!({ "hookEventName": "MessageDisplay", "displayContent": "" })));
}
