// The gates files: what is read from them, and what is refused.
mod common;
use common::*;

use deterministic_gates::config::{Gate, Gates, configured_root, read_gates};
use deterministic_gates::snapshot::Cli;
use serde_json::{Value, json};

fn lint() -> Value {
    json!({ "name": "lint", "severity": "error", "files": "\\.ts$", "run": ["eslint"] })
}

/// The gate with these fields over its own, as `{ ...gate, field }` gives in the TypeScript tests.
fn with(gate: &Value, fields: Value) -> Value {
    let mut made = gate.clone();
    for (key, value) in fields.as_object().expect("fields") {
        made[key] = value.clone();
    }
    made
}

fn file(gates: &[Value]) -> String {
    json!({ "gates": gates }).to_string()
}

/// The gates of the two files, refusing the first gate with a problem: read_gates, for the tests that expect the
/// gates or one refusal.
fn parse_gates(shared: Option<&str>, local: Option<&str>) -> Result<Vec<Gate>, String> {
    let Gates { gates, refused, .. } = read_gates(shared, local)?;
    match refused.first() {
        Some((name, why)) => Err(format!("Gate {name}: {why}.")),
        None => Ok(gates),
    }
}

/// assert.throws with no pattern.
fn throws<Read>(read: Result<Read, String>) {
    assert!(read.is_err(), "nothing was refused");
}

/// assert.throws with a pattern, which JavaScript matches on the error said as a text: "Error: " and its message.
fn throws_as<Read>(read: Result<Read, String>, pattern: &str) {
    match read {
        Ok(_) => panic!("nothing was refused, where /{pattern}/ was expected"),
        Err(why) => {
            let said = format!("Error: {why}");
            assert!(matches(&said, pattern, ""), "/{pattern}/ does not match: {said}");
        }
    }
}

fn number(value: f64) -> Value {
    if value.fract() == 0.0 { json!(value as i64) } else { json!(value) }
}

/// A gate as its file writes it, field for field, less its severity: the gate keeps none, since a gate that is read
/// is never off.
fn shape(gate: &Gate) -> Value {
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
fn assert_gates(gates: &[Gate], expected: &[Value]) {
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

fn names(gates: &[Gate]) -> Vec<String> {
    gates.iter().map(|gate| gate.name.clone()).collect()
}

// describe("parseGates")

// "leaves out the gates turned off, and gives each a timeout"
#[test]
fn leaves_out_the_gates_turned_off_and_gives_each_a_timeout() {
    let _serial = serial();
    let text = file(&[lint(), json!({ "name": "dead", "severity": "off", "files": "\\.ts$", "run": ["knip"] })]);
    assert_gates(&parse_gates(Some(&text), None).expect("gates"), &[with(&lint(), json!({ "timeoutSeconds": 45 }))]);
}

// "keeps the optional fields it is given"
#[test]
fn keeps_the_optional_fields_it_is_given() {
    let _serial = serial();
    let dead = with(
        &lint(),
        json!({ "name": "dead", "compare": "turn-start", "ignoreLines": "\\(\\d+\\)$", "timeoutSeconds": 10 }),
    );
    assert_gates(&parse_gates(Some(&file(std::slice::from_ref(&dead))), None).expect("gates"), &[dead]);
}

// "refuses an unknown severity or field, and a file with another shape"
#[test]
fn refuses_an_unknown_severity_or_field_and_a_file_with_another_shape() {
    let _serial = serial();
    throws(parse_gates(Some(&file(&[with(&lint(), json!({ "severity": "fatal" }))])), None));
    throws_as(parse_gates(Some(&file(&[with(&lint(), json!({ "extra": 1 }))])), None), r"unknown field extra");
    throws_as(
        parse_gates(Some(&json!({ "invariants": [lint()] }).to_string()), None),
        r#"holds "gates", a list of gates"#,
    );
    throws_as(parse_gates(Some("[]"), None), r#"holds "gates", a list of gates"#);
}

// "leaves out a gate with a problem of its own and keeps the others, as a check reads them"
#[test]
fn leaves_out_a_gate_with_a_problem_of_its_own_and_keeps_the_others_as_a_check_reads_them() {
    let _serial = serial();
    let read = read_gates(
        Some(&file(&[
            with(&lint(), json!({ "name": "broken", "extra": 1 })),
            lint(),
            with(&lint(), json!({ "name": "off", "severity": "off", "x": 1 })),
        ])),
        None,
    )
    .expect("gates");
    assert_eq!(names(&read.gates), ["lint"]);
    assert_eq!(read.refused, [("broken".to_string(), "unknown field extra".to_string())]);
}

// "names the file it cannot read as JSON"
#[test]
fn names_the_file_it_cannot_read_as_json() {
    let _serial = serial();
    throws_as(parse_gates(Some("{"), None), r"^Error: \.gates\.json is not valid JSON");
    throws_as(parse_gates(Some(&file(&[lint()])), Some("{")), r"^Error: \.gates\.local\.json is not valid JSON");
}

// "keeps the file that marks a project, for a gate that runs in each"
#[test]
fn keeps_the_file_that_marks_a_project_for_a_gate_that_runs_in_each() {
    let _serial = serial();
    let vet = with(&lint(), json!({ "name": "vet", "each": "go.mod" }));
    assert_gates(
        &parse_gates(Some(&file(std::slice::from_ref(&vet))), None).expect("gates"),
        &[with(&vet, json!({ "timeoutSeconds": 45 }))],
    );
}

// "refuses a marker that is not the name of a file"
#[test]
fn refuses_a_marker_that_is_not_the_name_of_a_file() {
    let _serial = serial();
    for wrong in
        [json!(""), json!("api/go.mod"), json!("api\\go.mod"), json!("."), json!(".."), json!(1), json!(["go.mod"])]
    {
        throws_as(
            parse_gates(Some(&file(&[with(&lint(), json!({ "each": wrong }))])), None),
            r"each is the name of the file that marks a project, such as go\.mod: a name, not a path",
        );
    }
}

// "refuses a gate that runs in each project and compares, keeps a watch or runs a script of the engine"
#[test]
fn refuses_a_gate_that_runs_in_each_project_and_compares_keeps_a_watch_or_runs_a_script_of_the_engine() {
    let _serial = serial();
    let each = with(&lint(), json!({ "each": "go.mod" }));
    let watch = json!({
        "run": ["eslint", "--watch"],
        "cycleStart": "^start",
        "cycleEnd": "^end",
        "failed": "^FAIL",
        "sync": "a.ts",
    });
    throws_as(
        parse_gates(Some(&file(&[with(&each, json!({ "compare": "turn-start" }))])), None),
        r"a compared gate reports on the whole repo as the turn starts, before its projects are known: it takes no each",
    );
    throws_as(
        parse_gates(Some(&file(&[with(&each, json!({ "watch": watch }))])), None),
        r"a watch is kept for the whole repo, not for each project: it takes no each",
    );
    throws_as(
        parse_gates(
            Some(&file(&[with(
                &each,
                json!({ "run": ["{engine}/helpers/new-suppressions.ts", "{turn}", "{files}"] }),
            )])),
            None,
        ),
        r"a script of the engine reads the repo from its root: it takes no each",
    );
}

// "refuses a compared gate, and a watch, given the folders of the turn"
#[test]
fn refuses_a_compared_gate_and_a_watch_given_the_folders_of_the_turn() {
    let _serial = serial();
    let watch = json!({
        "run": ["eslint", "{dirs}"],
        "cycleStart": "^start",
        "cycleEnd": "^end",
        "failed": "^FAIL",
        "sync": "a.ts",
    });
    throws_as(
        parse_gates(Some(&file(&[with(&lint(), json!({ "run": ["knip", "{dirs}"], "compare": "turn-start" }))])), None),
        r"a compared gate reads the whole project: it takes no \{dirs\}",
    );
    throws_as(
        parse_gates(Some(&file(&[with(&lint(), json!({ "watch": watch }))])), None),
        r"a watch outlives the turn: its run takes none of \{files\}, \{dirs\} and \{turn\}",
    );
}

// What is said of a wrong gate read next to a right one, which must still be read.
fn refused_next_to_lint(gate: Value) -> Option<(String, String)> {
    let read = read_gates(Some(&file(&[gate, lint()])), None).expect("gates");
    assert_eq!(names(&read.gates), ["lint"]);
    read.refused.first().cloned()
}

// "names a gate it refuses for its marker, and still reads the others"
#[test]
fn names_a_gate_it_refuses_for_its_marker_and_still_reads_the_others() {
    let _serial = serial();
    let refused =
        refused_next_to_lint(with(&lint(), json!({ "name": "vet", "each": "go.mod", "compare": "turn-start" })));
    let why = refused.as_ref().map(|(_, why)| why.as_str()).unwrap_or("");
    assert!(matches(why, r"it takes no each$", ""), "why: {why}");
    assert_eq!(refused.as_ref().map(|(name, _)| name.as_str()), Some("vet"));
}

// "names a gate it refuses for the folders it asks for, and still reads the others"
#[test]
fn names_a_gate_it_refuses_for_the_folders_it_asks_for_and_still_reads_the_others() {
    let _serial = serial();
    let refused = refused_next_to_lint(with(
        &lint(),
        json!({ "name": "dead", "run": ["knip", "{dirs}"], "compare": "turn-start" }),
    ));
    let why = refused.as_ref().map(|(_, why)| why.as_str()).unwrap_or("");
    assert!(matches(why, r"it takes no \{dirs\}$", ""), "why: {why}");
    assert_eq!(refused.as_ref().map(|(name, _)| name.as_str()), Some("dead"));
}

// "refuses a warning, which sends nobody back to fix it"
#[test]
fn refuses_a_warning_which_sends_nobody_back_to_fix_it() {
    let _serial = serial();
    throws_as(
        parse_gates(Some(&file(&[with(&lint(), json!({ "severity": "warn" }))])), None),
        r"a warning sends nobody back",
    );
}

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

// "refuses a compared gate given the files, since it reads the whole project"
#[test]
fn refuses_a_compared_gate_given_the_files_since_it_reads_the_whole_project() {
    let _serial = serial();
    let dead = with(&lint(), json!({ "run": ["knip", "{files}"], "compare": "turn-start" }));
    throws_as(parse_gates(Some(&file(&[dead])), None), r"takes no \{files\}");
}

// "refuses a files, ignoreLines or lineKey pattern that is not a regular expression, and a lineKey with no compare"
#[test]
fn refuses_a_files_ignore_lines_or_line_key_pattern_that_is_not_a_regular_expression_and_a_line_key_with_no_compare() {
    let _serial = serial();
    throws_as(
        parse_gates(Some(&file(&[with(&lint(), json!({ "files": "(" }))])), None),
        r"files is a regular expression",
    );
    throws_as(
        parse_gates(Some(&file(&[with(&lint(), json!({ "ignoreLines": "(" }))])), None),
        r"ignoreLines is a regular expression",
    );
    let compared = with(&lint(), json!({ "run": ["knip"], "compare": "turn-start" }));
    throws_as(
        parse_gates(Some(&file(&[with(&compared, json!({ "lineKey": "(" }))])), None),
        r"lineKey is a regular expression",
    );
    throws_as(
        parse_gates(Some(&file(&[with(&lint(), json!({ "lineKey": "^[^\\t]*" }))])), None),
        r"lineKey tells apart the lines of a compared gate",
    );
}

// "changes only the fields a local entry gives to the shared gate of its name"
#[test]
fn changes_only_the_fields_a_local_entry_gives_to_the_shared_gate_of_its_name() {
    let _serial = serial();
    assert_gates(
        &parse_gates(Some(&file(&[lint()])), Some(&file(&[json!({ "name": "lint", "timeoutSeconds": 10 })])))
            .expect("gates"),
        &[with(&lint(), json!({ "timeoutSeconds": 10 }))],
    );
}

// "turns a shared gate off from the local file"
#[test]
fn turns_a_shared_gate_off_from_the_local_file() {
    let _serial = serial();
    assert_gates(
        &parse_gates(Some(&file(&[lint()])), Some(&file(&[json!({ "name": "lint", "severity": "off" })])))
            .expect("gates"),
        &[],
    );
}

// "adds a local gate after the shared ones"
#[test]
fn adds_a_local_gate_after_the_shared_ones() {
    let _serial = serial();
    let own = json!({ "name": "own", "severity": "error", "files": "\\.md$", "run": ["markdownlint"] });
    assert_eq!(names(&parse_gates(Some(&file(&[lint()])), Some(&file(&[own]))).expect("gates")), ["lint", "own"]);
}

// "refuses a new local gate with a missing field"
#[test]
fn refuses_a_new_local_gate_with_a_missing_field() {
    let _serial = serial();
    throws(parse_gates(Some(&file(&[lint()])), Some(&file(&[json!({ "name": "own", "severity": "error" })]))));
}

// "runs from the local file alone, or from nothing"
#[test]
fn runs_from_the_local_file_alone_or_from_nothing() {
    let _serial = serial();
    assert_eq!(names(&parse_gates(None, Some(&file(&[lint()]))).expect("gates")), ["lint"]);
    assert_gates(&parse_gates(None, None).expect("gates"), &[]);
}

// describe("configuredRoot")

// "finds the repo from a folder inside it, only once it has a gates file"
#[test]
fn finds_the_repo_from_a_folder_inside_it_only_once_it_has_a_gates_file() {
    let _serial = serial();
    let repo = std::fs::canonicalize(temp_repo()).expect("the repo").to_string_lossy().into_owned();
    let found = std::panic::catch_unwind(|| {
        assert_eq!(configured_root(&Cli, &repo), None);
        write_file(&repo, ".gates.local.json", &file(&[lint()]));
        assert_eq!(configured_root(&Cli, &repo), Some(repo.clone()));
    });
    remove(&repo);
    if let Err(failure) = found {
        std::panic::resume_unwind(failure);
    }
}

// "gives nothing outside git"
#[test]
fn gives_nothing_outside_git() {
    let _serial = serial();
    let folder = temp_dir("gates-no-git-");
    let found = std::panic::catch_unwind(|| assert_eq!(configured_root(&Cli, &folder), None));
    remove(&folder);
    if let Err(failure) = found {
        std::panic::resume_unwind(failure);
    }
}
