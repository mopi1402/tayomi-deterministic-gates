// The gates files: what is read from them, and what is refused.
mod common;
use common::config::*;
use common::*;

use deterministic_gates::config::{configured_root, read_gates};
use deterministic_gates::snapshot::Cli;
use serde_json::{Value, json};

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
