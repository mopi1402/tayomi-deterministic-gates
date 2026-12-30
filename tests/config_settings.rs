// The gates files: the settings of the whole check, and the ones a gate has of its own.
mod common;
use common::config::*;
use common::*;

use deterministic_gates::config::{Gate, read_gates};
use serde_json::{Value, json};

// "gives a gate the time of the check, 45 seconds unless the repo says otherwise, and never more"
#[test]
fn gives_a_gate_the_time_of_the_check_45_seconds_unless_the_repo_says_otherwise_and_never_more() {
    let _serial = serial();
    let timeout = |gates: Vec<Gate>| gates.first().map(|gate| gate.timeout_seconds);
    assert_eq!(
        timeout(parse_gates(Some(&file(&[with(&lint(), json!({ "timeoutSeconds": 60 }))])), None).expect("gates")),
        Some(45.0)
    );
    let slower =
        json!({ "gates": [with(&lint(), json!({ "timeoutSeconds": 45 }))], "maxTimeoutSeconds": 60 }).to_string();
    assert_eq!(timeout(parse_gates(Some(&slower), None).expect("gates")), Some(45.0));
}

// "takes the time of the check from the local file over the shared one"
#[test]
fn takes_the_time_of_the_check_from_the_local_file_over_the_shared_one() {
    let _serial = serial();
    let shared = json!({ "gates": [lint()], "maxTimeoutSeconds": 60 }).to_string();
    let read = parse_gates(Some(&shared), Some(&json!({ "maxTimeoutSeconds": 10 }).to_string())).expect("gates");
    assert_eq!(read.first().map(|gate| gate.timeout_seconds), Some(10.0));
    throws_as(
        parse_gates(Some(&file(&[lint()])), Some(&json!({ "maxTimeoutSeconds": "30" }).to_string())),
        r"positive number",
    );
}

// "names every pass only when asked, with the local file over the shared one"
#[test]
fn names_every_pass_only_when_asked_with_the_local_file_over_the_shared_one() {
    let _serial = serial();
    assert!(!read_gates(Some(&file(&[lint()])), None).expect("gates").show_all_passes);
    let shared = json!({ "gates": [lint()], "showAllPasses": true }).to_string();
    assert!(read_gates(Some(&shared), None).expect("gates").show_all_passes);
    assert!(
        !read_gates(Some(&shared), Some(&json!({ "showAllPasses": false }).to_string()))
            .expect("gates")
            .show_all_passes
    );
    throws_as(
        read_gates(Some(&file(&[lint()])), Some(&json!({ "showAllPasses": "yes" }).to_string())),
        r"true or false",
    );
}

// "sends the agent back 5 times a turn unless told otherwise, with the local file over the shared one"
#[test]
fn sends_the_agent_back_5_times_a_turn_unless_told_otherwise_with_the_local_file_over_the_shared_one() {
    let _serial = serial();
    assert_eq!(read_gates(Some(&file(&[lint()])), None).expect("gates").max_send_backs, 5.0);
    let shared = json!({ "gates": [lint()], "maxSendBacks": 2 }).to_string();
    assert_eq!(read_gates(Some(&shared), None).expect("gates").max_send_backs, 2.0);
    assert_eq!(
        read_gates(Some(&shared), Some(&json!({ "maxSendBacks": 0 }).to_string())).expect("gates").max_send_backs,
        0.0
    );
    for wrong in [json!(-1), json!(1.5), json!("3")] {
        throws_as(
            read_gates(Some(&file(&[lint()])), Some(&json!({ "maxSendBacks": wrong }).to_string())),
            r"whole number, 0 or more",
        );
    }
}

// "keeps 4000 characters of a report unless the repo or the gate says otherwise, the gate first"
#[test]
fn keeps_4000_characters_of_a_report_unless_the_repo_or_the_gate_says_otherwise_the_gate_first() {
    let _serial = serial();
    let first = |gates: Vec<Gate>| gates.first().and_then(|gate| gate.max_report_chars);
    assert_eq!(first(parse_gates(Some(&file(&[lint()])), None).expect("gates")), None);
    let shared = json!({
        "gates": [lint(), with(&lint(), json!({ "name": "clones", "maxReportChars": 800 }))],
        "maxReportChars": 2000,
    })
    .to_string();
    assert_eq!(
        parse_gates(Some(&shared), None).expect("gates").iter().map(|gate| gate.max_report_chars).collect::<Vec<_>>(),
        [Some(2000.0), Some(800.0)]
    );
    assert_eq!(
        first(parse_gates(Some(&shared), Some(&json!({ "maxReportChars": 500 }).to_string())).expect("gates")),
        Some(500.0)
    );
    for wrong in [json!(0), json!(1.5), json!("300")] {
        throws_as(
            parse_gates(Some(&json!({ "gates": [lint()], "maxReportChars": wrong }).to_string()), None),
            r"maxReportChars is a whole number",
        );
        throws_as(
            parse_gates(Some(&file(&[with(&lint(), json!({ "maxReportChars": wrong }))])), None),
            r"maxReportChars is a whole number",
        );
    }
}

// "reads the exit codes that mean a gate broke"
#[test]
fn reads_the_exit_codes_that_mean_a_gate_broke() {
    let _serial = serial();
    let read = parse_gates(Some(&file(&[with(&lint(), json!({ "brokenExitCodes": [2] }))])), None).expect("gates");
    assert_eq!(read.first().and_then(|gate| gate.broken_exit_codes.clone()), Some(vec![2]));
    for wrong in [json!(2), json!(["2"]), json!([1.5]), json!([0])] {
        throws_as(
            parse_gates(Some(&file(&[with(&lint(), json!({ "brokenExitCodes": wrong }))])), None),
            r"brokenExitCodes is a list of exit codes",
        );
    }
}

// "reads the lines of its report a gate never sends the agent"
#[test]
fn reads_the_lines_of_its_report_a_gate_never_sends_the_agent() {
    let _serial = serial();
    let read = parse_gates(Some(&file(&[with(&lint(), json!({ "omitLines": "^\\s+at " }))])), None).expect("gates");
    assert_eq!(read.first().and_then(|gate| gate.omit_lines.clone()), Some("^\\s+at ".to_string()));
    throws_as(
        parse_gates(Some(&file(&[with(&lint(), json!({ "omitLines": "(" }))])), None),
        r"omitLines is a regular expression",
    );
}

// "sends 4000 characters of reports at most unless told otherwise, with the local file over the shared one"
#[test]
fn sends_4000_characters_of_reports_at_most_unless_told_otherwise_with_the_local_file_over_the_shared_one() {
    let _serial = serial();
    assert_eq!(read_gates(Some(&file(&[lint()])), None).expect("gates").max_total_report_chars, 4000.0);
    let shared = json!({ "gates": [lint()], "maxTotalReportChars": 6000 }).to_string();
    assert_eq!(read_gates(Some(&shared), None).expect("gates").max_total_report_chars, 6000.0);
    assert_eq!(
        read_gates(Some(&shared), Some(&json!({ "maxTotalReportChars": 900 }).to_string()))
            .expect("gates")
            .max_total_report_chars,
        900.0
    );
    for wrong in [json!(0), json!(1.5), json!("300")] {
        throws_as(
            read_gates(Some(&json!({ "maxTotalReportChars": wrong }).to_string()), None),
            r"maxTotalReportChars is a whole number",
        );
    }
}

// "reads the prompt of a gate: a text to add to what the agent is told, or one to replace it"
#[test]
fn reads_the_prompt_of_a_gate_a_text_to_add_to_what_the_agent_is_told_or_one_to_replace_it() {
    let _serial = serial();
    let prompt_of = |prompt: Value| {
        let read = parse_gates(Some(&file(&[with(&lint(), json!({ "prompt": prompt }))])), None).expect("gates");
        read.first().and_then(|gate| gate.prompt.clone()).map(|prompt| (prompt.text, prompt.replace))
    };
    assert_eq!(prompt_of(json!("Never edit src/generated.")), Some(("Never edit src/generated.".to_string(), false)));
    assert_eq!(prompt_of(json!({ "replace": "Waive it." })), Some(("Waive it.".to_string(), true)));
    for wrong in [json!(1), json!(""), json!({ "replace": 1 }), json!({ "replace": "x", "add": "y" })] {
        throws_as(
            parse_gates(Some(&file(&[with(&lint(), json!({ "prompt": wrong }))])), None),
            r"prompt is a text to add",
        );
    }
}

// "reads the prompts of the whole check, each key of the local file over the shared one"
#[test]
fn reads_the_prompts_of_the_whole_check_each_key_of_the_local_file_over_the_shared_one() {
    let _serial = serial();
    let none = read_gates(Some(&file(&[lint()])), None).expect("gates").prompts;
    assert!(none.send_back.is_none() && none.missing_tools.is_none() && none.broken_gate.is_none());
    let shared =
        json!({ "gates": [lint()], "prompts": { "sendBack": "Ask first.", "missingTools": "Use pnpm." } }).to_string();
    let local = json!({ "prompts": { "sendBack": { "replace": "Stop." } } }).to_string();
    let prompts = read_gates(Some(&shared), Some(&local)).expect("gates").prompts;
    assert_eq!(prompts.send_back.map(|prompt| (prompt.text, prompt.replace)), Some(("Stop.".to_string(), true)));
    assert_eq!(
        prompts.missing_tools.map(|prompt| (prompt.text, prompt.replace)),
        Some(("Use pnpm.".to_string(), false))
    );
    assert!(prompts.broken_gate.is_none());
    throws_as(
        read_gates(Some(&json!({ "prompts": { "conduct": "x" } }).to_string()), None),
        r#"prompts holds "sendBack""#,
    );
    throws_as(
        read_gates(Some(&json!({ "prompts": { "sendBack": 1 } }).to_string()), None),
        r"prompts.sendBack is a text to add",
    );
}
