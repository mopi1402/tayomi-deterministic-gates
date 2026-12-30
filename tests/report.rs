// What the owner and the agent are told of a check.
mod common;
use common::*;

use deterministic_gates::check::{CheckedTurn, Wording};
use deterministic_gates::config::{Gate, Prompt, Prompts};
use deterministic_gates::js::{len16, strip_vt};
use deterministic_gates::outcome::{Block, Outcome};
use deterministic_gates::report::{duration, excerpt, failures, reports, results, summary, tools_to_install};
use serde_json::json;
use std::time::Instant;

// The characters a report keeps when the test gives none, as the default of excerpt in report.ts.
const REPORT_CHARS: f64 = 4000.0;

fn shown(text: &str) -> Vec<String> {
    strip_vt(text).split('\n').map(str::to_string).collect()
}

fn texts(list: &[&str]) -> Vec<String> {
    list.iter().map(|text| text.to_string()).collect()
}

// What the repo says of a gate, where the TypeScript tests give an object with its name and the fields they set.
fn worded(name: &str) -> Gate {
    Gate {
        name: name.into(),
        files: String::new(),
        run: Vec::new(),
        compared: false,
        ignore_lines: None,
        line_key: None,
        timeout_seconds: 0.0,
        watch: None,
        max_report_chars: None,
        omit_lines: None,
        prompt: None,
        broken_exit_codes: None,
        each: None,
    }
}

fn wording_of(gates: Vec<Gate>) -> Wording {
    Wording { gates, ..Default::default() }
}

fn prompt(text: &str, replace: bool) -> Prompt {
    Prompt { text: text.into(), replace }
}

// failures of report.ts reads the outcomes of the turn: the Rust one is given them apart.
fn failures_of(turn: &CheckedTurn, told: &[&str], brief: bool) -> String {
    failures(turn, &turn.outcomes, &texts(told), brief)
}

fn reports_of(turn: &CheckedTurn) -> Vec<String> {
    reports(turn, &turn.outcomes)
}

/// A turn that changed these files, where the one gate, lint, looked at none of them.
fn no_gate_ran(changed: &[&str]) -> CheckedTurn {
    CheckedTurn {
        changed: texts(changed),
        outcomes: Vec::new(),
        skipped: texts(&["lint"]),
        ms: 5.0,
        ..Default::default()
    }
}

fn no_waiver() -> Vec<(String, String)> {
    Vec::new()
}

// "reads in milliseconds under a second, in seconds above"
#[test]
fn reads_in_milliseconds_under_a_second_in_seconds_above() {
    let _serial = serial();
    assert_eq!(duration(404.4), "404 ms");
    assert_eq!(duration(5012.0), "5.0 s");
}

// "keeps a short report whole"
#[test]
fn keeps_a_short_report_whole() {
    let _serial = serial();
    assert_eq!(excerpt("lint report", REPORT_CHARS), "lint report");
}

// "keeps the start and the end of a long report, where tools put the problem"
#[test]
fn keeps_the_start_and_the_end_of_a_long_report_where_tools_put_the_problem() {
    let _serial = serial();
    let kept = excerpt(&format!("first line{}last line", "x".repeat(10_000)), REPORT_CHARS);
    assert!(kept.starts_with("first line"));
    assert!(kept.ends_with("last line"));
    assert!(matches(&kept, "characters cut", ""));
    assert!(len16(&kept) < 4100);
}

// "cuts a long list between two lines, and counts the lines cut"
#[test]
fn cuts_a_long_list_between_two_lines_and_counts_the_lines_cut() {
    let _serial = serial();
    let lines: Vec<String> = (0..200).map(|at| format!("src/file-{at}.ts:1-9 ~ src/other-{at}.ts:20-28")).collect();
    let excerpted = excerpt(&lines.join("\n"), REPORT_CHARS);
    let kept: Vec<String> = excerpted.split('\n').map(str::to_string).collect();
    let cut = kept.iter().position(|line| line.starts_with("[...")).expect("a line that says the cut");
    assert_eq!(kept[cut], format!("[... {} lines cut ...]", 200 - (kept.len() - 1)));
    assert_eq!(kept[..cut], lines[..cut]);
    assert_eq!(kept[cut + 1..], lines[lines.len() - (kept.len() - cut - 1)..]);
    assert!(len16(&kept.join("\n")) < 4100);
}

// "cuts inside a line too long to keep whole, where dropping it would leave almost nothing"
#[test]
fn cuts_inside_a_line_too_long_to_keep_whole_where_dropping_it_would_leave_almost_nothing() {
    let _serial = serial();
    let kept = excerpt(&format!("FAIL test a\nAssertionError: {}\n1 failed", "x".repeat(10_000)), REPORT_CHARS);
    assert!(kept.starts_with("FAIL test a\nAssertionError: xxx"));
    assert!(kept.ends_with("xxx\n1 failed"));
    assert!(matches(&kept, "characters cut", ""));
    assert!(len16(&kept) > 3900 && len16(&kept) < 4100, "{}", len16(&kept));
}

// "keeps as many characters as it is given"
#[test]
fn keeps_as_many_characters_as_it_is_given() {
    let _serial = serial();
    let lines: Vec<String> = (0..200).map(|at| format!("clone {at}")).collect();
    assert!(len16(&excerpt(&lines.join("\n"), 300.0)) < 340);
    assert_eq!(excerpt(&lines.join("\n"), 100_000.0), lines.join("\n"));
}

// "names, after a red gate that runs in each project, the projects it failed in"
#[test]
fn names_after_a_red_gate_that_runs_in_each_project_the_projects_it_failed_in() {
    let _serial = serial();
    let outcomes =
        vec![Outcome { projects: texts(&["api", "jobs"]), ..outcome_in("vet", false, 1200.0) }, outcome("lint", true)];
    assert_eq!(
        shown(&summary(&ran(outcomes, &[], 1300.0), "", &no_waiver())),
        ["● gates  1/2 gates green in 1.3 s", "✗ vet [api, jobs] 1.2 s", "✓ lint 10 ms"]
    );
}

// "names, after a gate out of time, the projects it did not judge"
#[test]
fn names_after_a_gate_out_of_time_the_projects_it_did_not_judge() {
    let _serial = serial();
    let outcomes = vec![Outcome { timed_out: true, projects: texts(&["jobs"]), ..outcome_in("vet", false, 45_000.0) }];
    assert_eq!(shown(&summary(&ran(outcomes, &[], 45_000.0), "", &no_waiver()))[1], "⏱ vet [jobs] 45.0 s");
}

// "names the projects of a gate the agent waived too"
#[test]
fn names_the_projects_of_a_gate_the_agent_waived_too() {
    let _serial = serial();
    let outcomes = vec![Outcome { projects: texts(&["jobs"]), ..outcome_in("vet", false, 1200.0) }];
    let waived = vec![("vet".to_string(), "the report is wrong".to_string())];
    assert_eq!(shown(&summary(&ran(outcomes, &[], 1300.0), "", &waived))[1], "⚠︎ vet [jobs] 1.2 s");
}

// "totals, then each failure, then the passes on one line, slowest first"
#[test]
fn totals_then_each_failure_then_the_passes_on_one_line_slowest_first() {
    let _serial = serial();
    let outcomes =
        vec![outcome_in("lint", true, 300.0), outcome_in("tests", false, 5000.0), outcome_in("clones", true, 900.0)];
    assert_eq!(
        shown(&summary(&ran(outcomes, &[], 5100.0), "the agent is sent back to fix it", &no_waiver())),
        [
            "● gates  2/3 gates green in 5.1 s · the agent is sent back to fix it",
            "✗ tests 5.0 s",
            "✓ clones 900 ms  ✓ lint 300 ms",
        ]
    );
}

// "names six passes, then counts the rest"
#[test]
fn names_six_passes_then_counts_the_rest() {
    let _serial = serial();
    let outcomes: Vec<Outcome> =
        (0..8).map(|index| outcome_in(&format!("i{index}"), true, 100.0 - f64::from(index))).collect();
    let lines = shown(&summary(&ran(outcomes, &[], 200.0), "", &no_waiver()));
    let last = lines.last().cloned().unwrap_or_default();
    assert!(matches(&last, r"✓ i5 95 ms {2}\.\.\. \+2$", ""), "{last}");
}

// "names every pass, six to a line, when the repo asks for all of them"
#[test]
fn names_every_pass_six_to_a_line_when_the_repo_asks_for_all_of_them() {
    let _serial = serial();
    let outcomes: Vec<Outcome> =
        (0..8).map(|index| outcome_in(&format!("i{index}"), true, 100.0 - f64::from(index))).collect();
    let turn = CheckedTurn { show_all_passes: true, ..ran(outcomes, &[], 200.0) };
    assert_eq!(
        shown(&summary(&turn, "", &no_waiver()))[1..],
        ["✓ i0 100 ms  ✓ i1 99 ms  ✓ i2 98 ms  ✓ i3 97 ms  ✓ i4 96 ms  ✓ i5 95 ms", "✓ i6 94 ms  ✓ i7 93 ms"]
    );
}

// "names the gates the turn did not concern, after the passes"
#[test]
fn names_the_gates_the_turn_did_not_concern_after_the_passes() {
    let _serial = serial();
    let turn = ran(vec![outcome_in("lint", true, 2000.0)], &["tests", "clones"], 2100.0);
    let lines = shown(&summary(&turn, "", &no_waiver()));
    assert_eq!(lines[0], "● gates  1/1 gates green in 2.1 s · 2 skipped");
    assert_eq!(lines.last().map(String::as_str), Some("- tests  - clones  · no matching file changed"));
}

// "says how the stop ends, even when every gate passes"
#[test]
fn says_how_the_stop_ends_even_when_every_gate_passes() {
    let _serial = serial();
    let first = |text: String| shown(&text).first().cloned().unwrap_or_default();
    let stopped =
        summary(&ran(vec![outcome_in("lint", false, 10.0)], &[], 20.0), "stopped after 5 send-backs", &no_waiver());
    assert!(matches(&first(stopped), "5 send-backs$", ""));
    let after = summary(&ran(vec![outcome_in("lint", true, 10.0)], &[], 20.0), "after 1 send-back", &no_waiver());
    assert!(matches(&first(after), "· after 1 send-back$", ""));
}

// "says when the turn changed no file"
#[test]
fn says_when_the_turn_changed_no_file() {
    let _serial = serial();
    let turn = no_gate_ran(&[]);
    assert_eq!(shown(&summary(&turn, "", &no_waiver())), ["● gates", "✓ no file changed"]);
    assert_eq!(shown(&summary(&turn, "after 1 send-back", &no_waiver()))[0], "● gates · after 1 send-back");
}

// "says when the turn changed files no gate looks at, and names the skipped ones"
#[test]
fn says_when_the_turn_changed_files_no_gate_looks_at_and_names_the_skipped_ones() {
    let _serial = serial();
    let turn = no_gate_ran(&["a.swift", "b.md"]);
    assert_eq!(
        shown(&summary(&turn, "", &no_waiver())),
        ["● gates  no gate looks at the 2 changed files", "- lint  · no matching file changed"]
    );
}

// "ends with the note of the check"
#[test]
fn ends_with_the_note_of_the_check() {
    let _serial = serial();
    let turn = CheckedTurn {
        note: Some("no turn start recorded".into()),
        ..ran(vec![outcome_in("lint", true, 10.0)], &[], 20.0)
    };
    assert_eq!(shown(&summary(&turn, "", &no_waiver())).last().map(String::as_str), Some("no turn start recorded"));
}

fn listed(count: usize, line: &str) -> String {
    (0..count).map(|at| format!("{line} {at}")).collect::<Vec<_>>().join("\n")
}

// "gives the report of each failed gate only"
#[test]
fn gives_the_report_of_each_failed_gate_only() {
    let _serial = serial();
    let text =
        failures_of(&ran(vec![outcome_in("lint", false, 10.0), outcome_in("dead", true, 10.0)], &[], 20.0), &[], false);
    assert!(matches(&text, r"## lint\nlint report", ""), "{text}");
    assert!(!matches(&text, "dead report", ""), "{text}");
}

// "tells the agent to fix the code, never the check, and when and how to waive a gate instead"
#[test]
fn tells_the_agent_to_fix_the_code_never_the_check_and_when_and_how_to_waive_a_gate_instead() {
    let _serial = serial();
    let text =
        failures_of(&ran(vec![outcome_in("lint", false, 10.0)], &[], 20.0), &["This is send-back 1 of 5."], false);
    assert!(matches(&text, r"Fix the code, never the check: a silenced rule \(noqa, eslint-disable, nolint\)", ""));
    assert!(matches(&text, "Leave a gate red only when it cannot be fixed", ""));
    assert!(matches(&text, "goes against what the owner asked", ""));
    assert!(matches(&text, r#"^\[deterministic-gates:<gate>\]: waive "<reason>"$"#, "m"));
    assert!(matches(&text, r"This is send-back 1 of 5\.\n\n## lint", ""));
}

// "passes the note of the check on, so the agent learns its gates edit did not count"
#[test]
fn passes_the_note_of_the_check_on_so_the_agent_learns_its_gates_edit_did_not_count() {
    let _serial = serial();
    let note = "the turn changed .gates.json: checked with the gates as the turn started";
    let turn = CheckedTurn { note: Some(note.into()), ..ran(vec![outcome_in("lint", false, 10.0)], &[], 20.0) };
    let text = failures_of(&turn, &[], false);
    assert!(text.contains(&format!("\n\n{note}\n\n## lint")), "{text}");
}

// "adds the prompt of the repo to what it tells the agent, or says it instead, and always how to waive"
#[test]
fn adds_the_prompt_of_the_repo_to_what_it_tells_the_agent_or_says_it_instead_and_always_how_to_waive() {
    let _serial = serial();
    let turn = |send_back: Prompt| CheckedTurn {
        wording: Wording {
            prompts: Prompts { send_back: Some(send_back), ..Default::default() },
            ..Default::default()
        },
        ..ran(vec![outcome_in("lint", false, 10.0)], &[], 20.0)
    };
    let added = failures_of(&turn(prompt("Ask before a refactor.", false)), &[], false);
    assert!(
        matches(&added, r"settle a question first\.\n\nAsk before a refactor\.\n\nTo leave a gate red, waive it", ""),
        "{added}"
    );
    let replaced = failures_of(&turn(prompt("Ask the owner.", true)), &[], false);
    assert!(replaced.starts_with("Ask the owner.\n\nTo leave a gate red, waive it"), "{replaced}");
    assert!(!matches(&replaced, "Fix the code, never the check", ""));
    assert!(matches(&replaced, r#"^\[deterministic-gates:<gate>\]: waive "<reason>"$"#, "m"));
}

// "gives the prompt of a gate under its name, before its report"
#[test]
fn gives_the_prompt_of_a_gate_under_its_name_before_its_report() {
    let _serial = serial();
    let gates = vec![Gate { prompt: Some(prompt("Never edit src/generated.", false)), ..worded("lint") }];
    let turn = CheckedTurn {
        wording: wording_of(gates),
        ..ran(vec![outcome_in("lint", false, 10.0), outcome_in("tests", false, 10.0)], &[], 20.0)
    };
    let text = failures_of(&turn, &[], false);
    assert!(matches(&text, r"## lint\nNever edit src\/generated\.\nlint report", ""), "{text}");
    assert!(matches(&text, r"## tests\ntests report", ""), "{text}");
}

// "keeps of the report of a gate the characters the repo gives it"
#[test]
fn keeps_of_the_report_of_a_gate_the_characters_the_repo_gives_it() {
    let _serial = serial();
    let long = Outcome { output: listed(200, "clone"), ..outcome("clones", false) };
    let turn = CheckedTurn {
        wording: wording_of(vec![Gate { max_report_chars: Some(300.0), ..worded("clones") }]),
        ..ran(vec![long], &[], 20.0)
    };
    let text = failures_of(&turn, &[], false);
    assert!(matches(&text, r"## clones\nclone 0\n", ""), "{text}");
    assert!(matches(&text, "lines cut", ""), "{text}");
    let from = text.find("## clones").expect("the report of the gate");
    assert!(len16(&text[from..]) < 360, "{}", len16(&text[from..]));
}

// "says once the lines a helper counts apart, with how many times, and leaves the other lines as they are"
#[test]
fn says_once_the_lines_a_helper_counts_apart_with_how_many_times_and_leaves_the_other_lines_as_they_are() {
    let _serial = serial();
    let at = "gate-probe.ts: error TS2339 at `left = this.min ? this.min : this.max;`";
    let strict = Outcome {
        output: [
            String::new(),
            String::new(),
            format!("{at}\tProperty 'min' does not exist."),
            format!("{at} (2)\tProperty 'min' does not exist."),
            format!("{at} (3)\tProperty 'max' does not exist."),
            format!("{at} (4)\tProperty 'max' does not exist."),
            "other.ts: error TS1 at `x` (2)\tAlone.".to_string(),
        ]
        .join("\n"),
        ..outcome("strict", false)
    };
    let sent = failures_of(&ran(vec![strict], &[], 20.0), &[], false);
    assert!(
        sent.ends_with(
            &[
                "## strict".to_string(),
                String::new(),
                String::new(),
                format!("{at}\tProperty 'min' does not exist. (×2)"),
                format!("{at}\tProperty 'max' does not exist. (×2)"),
                "other.ts: error TS1 at `x`\tAlone.".to_string(),
            ]
            .join("\n")
        ),
        "{sent}"
    );
}

// "leaves the lines of any other tool as they are, however alike, and their tabs"
#[test]
fn leaves_the_lines_of_any_other_tool_as_they_are_however_alike_and_their_tabs() {
    let _serial = serial();
    let frame = "\tat org.junit.Runner.run(Runner.java:9)";
    let output = ["First", frame, "\t}", "Second", frame, "\t}", "\ta_test.go:10: got 1 (2)\twant 3"].join("\n");
    let turn = ran(vec![Outcome { output: output.clone(), ..outcome("tests", false) }], &[], 20.0);
    assert!(failures_of(&turn, &[], false).ends_with(&format!("## tests\n{output}")));
}

// "omits lines by what the gate printed, before it says once the ones a helper counts apart"
#[test]
fn omits_lines_by_what_the_gate_printed_before_it_says_once_the_ones_a_helper_counts_apart() {
    let _serial = serial();
    let at = "a.ts: error TS1 at `x`";
    let strict =
        Outcome { output: format!("{at}\tKept.\n{at} (2)\tKept.\n{at} (3)\tGone."), ..outcome("strict", false) };
    let turn = CheckedTurn {
        wording: wording_of(vec![Gate { omit_lines: Some("Gone\\.$".into()), ..worded("strict") }]),
        ..ran(vec![strict], &[], 20.0)
    };
    let sent = failures_of(&turn, &[], false);
    assert!(sent.ends_with(&format!("## strict\n{at}\tKept. (×2)")), "{sent}");
}

// "says a long report once in a time that grows with it, not with its square"
#[test]
fn says_a_long_report_once_in_a_time_that_grows_with_it_not_with_its_square() {
    let _serial = serial();
    // The time of a report against the time of one four times as long: 4 times as much when it grows with the report,
    // 16 times when it grows with its square. Each is the best of three, since a busy machine only ever adds time.
    let ms_for = |lines: usize| {
        let output = (0..lines).map(|at| format!("\tline {at}")).collect::<Vec<_>>().join("\n");
        let turn = ran(vec![Outcome { output, ..outcome("tests", false) }], &[], 20.0);
        let once = || {
            let started = Instant::now();
            failures_of(&turn, &[], false);
            started.elapsed().as_secs_f64() * 1000.0
        };
        (0..3).map(|_| once()).fold(f64::INFINITY, f64::min)
    };
    let (short, long) = (ms_for(50_000), ms_for(200_000));
    assert!(long < short * 10.0, "{short} ms for 50 000 lines, {long} ms for 200 000");
}

// "leaves out of a report the lines the gate omits, unless none would be left"
#[test]
fn leaves_out_of_a_report_the_lines_the_gate_omits_unless_none_would_be_left() {
    let _serial = serial();
    let output = "TypeError: x is not a function\n    at f (a.ts:1)\n    at g (b.ts:2)";
    let omitting = |omit_lines: &str| {
        let stack = Outcome { output: output.into(), ..outcome("lint", false) };
        let turn = CheckedTurn {
            wording: wording_of(vec![Gate { omit_lines: Some(omit_lines.into()), ..worded("lint") }]),
            ..ran(vec![stack], &[], 20.0)
        };
        failures_of(&turn, &[], false)
    };
    assert!(omitting("^\\s+at ").ends_with("## lint\nTypeError: x is not a function"));
    assert!(omitting(".").ends_with(&format!("## lint\n{output}")));
}

// "shares the characters of a send-back between its reports, a short one whole and the long ones cut alike"
#[test]
fn shares_the_characters_of_a_send_back_between_its_reports_a_short_one_whole_and_the_long_ones_cut_alike() {
    let _serial = serial();
    let long = |name: &str| Outcome { output: listed(300, &format!("{name} problem")), ..outcome(name, false) };
    let turn = CheckedTurn {
        wording: Wording { max_total_report_chars: 1000.0, ..Default::default() },
        ..ran(vec![long("lint"), outcome("dead", false), long("tests")], &[], 20.0)
    };
    let text = failures_of(&turn, &[], false);
    let parts: Vec<&str> = text.split("## ").collect();
    let part = |at: usize| parts.get(at).copied().unwrap_or_default();
    let (lint, dead, tests) = (part(1), part(2), part(3));
    assert_eq!(deterministic_gates::js::trim(dead), "dead\ndead report");
    for report in [lint, tests] {
        assert!(len16(report) > 400 && len16(report) < 560, "{}", len16(report));
    }
    assert!(matches(lint, "lines cut", ""));
}

// "says it in one line once the session was told how to act, and still how to waive"
#[test]
fn says_it_in_one_line_once_the_session_was_told_how_to_act_and_still_how_to_waive() {
    let _serial = serial();
    let text =
        failures_of(&ran(vec![outcome_in("lint", false, 10.0)], &[], 20.0), &["This is send-back 2 of 5."], true);
    let parts: Vec<&str> = text.split("\n\n").collect();
    let head = parts.first().copied().unwrap_or_default();
    let rest = &parts[1.min(parts.len())..];
    assert!(len16(head) < 200, "{}", len16(head));
    assert!(matches(head, r#"\[deterministic-gates:<gate>\]: waive "<reason>""#, ""));
    assert!(!matches(&text, "a silenced rule", ""));
    assert_eq!(rest, ["This is send-back 2 of 5.", "## lint\nlint report"]);
}

// "tells the agent to repair a gate that broke, in the words of the engine or of the repo"
#[test]
fn tells_the_agent_to_repair_a_gate_that_broke_in_the_words_of_the_engine_or_of_the_repo() {
    let _serial = serial();
    let turn = |wording: Wording| CheckedTurn {
        wording,
        ..ran(vec![Outcome { broken: true, ..outcome("types", false) }, outcome("lint", false)], &[], 20.0)
    };
    let text = failures_of(&turn(Wording::default()), &[], false);
    assert!(
        matches(
            &text,
            r"## types\nThis gate broke instead of reporting: repair what stops it from running.*\ntypes report",
            ""
        ),
        "{text}"
    );
    assert!(matches(&text, r"## lint\nlint report", ""), "{text}");
    let replaced = failures_of(
        &turn(Wording {
            prompts: Prompts { broken_gate: Some(prompt("Run pnpm install.", true)), ..Default::default() },
            ..Default::default()
        }),
        &[],
        false,
    );
    assert!(matches(&replaced, r"## types\nRun pnpm install\.\ntypes report", ""), "{replaced}");
}

// "names the missing tools, then asks to install them unless the repo says otherwise"
#[test]
fn names_the_missing_tools_then_asks_to_install_them_unless_the_repo_says_otherwise() {
    let _serial = serial();
    assert!(matches(
        &tools_to_install(&texts(&["lint: eslint is not installed"]), None),
        r"- lint: eslint is not installed\nInstall these",
        ""
    ));
    let added = tools_to_install(&texts(&["lint: x"]), Some(&prompt("Use pnpm.", false)));
    assert!(matches(&added, r"every other gate still runs\.\nUse pnpm\.$", ""), "{added}");
    assert_eq!(
        tools_to_install(&texts(&["lint: x"]), Some(&prompt("Tell the owner.", true))),
        "Some gates of this repo cannot run on this machine, for a missing tool:\n- lint: x\nTell the owner."
    );
}

// "give each gate of a check a status, with its report when it failed or broke, for a tool to read"
#[test]
fn give_each_gate_of_a_check_a_status_with_its_report_when_it_failed_or_broke_for_a_tool_to_read() {
    let _serial = serial();
    let turn = CheckedTurn {
        note: Some("dead not run, its entry is wrong: run is missing\nthe turn changed .gates.json".into()),
        ..ran(
            vec![
                outcome_in("lint", false, 900.0),
                outcome_in("typecheck", true, 1100.0),
                Outcome { output: "Cannot find module".into(), broken: true, ..outcome_in("tests", false, 40.0) },
                Outcome { timed_out: true, ..outcome_in("clones", false, 5000.0) },
            ],
            &["format"],
            7040.0,
        )
    };
    assert_eq!(
        results(&turn),
        json!({
            "ok": false,
            "durationMs": 7040,
            "gates": [
                { "name": "lint", "status": "failed", "durationMs": 900, "report": "lint report" },
                { "name": "typecheck", "status": "passed", "durationMs": 1100 },
                { "name": "tests", "status": "broken", "durationMs": 40, "report": "Cannot find module" },
                { "name": "clones", "status": "timed-out", "durationMs": 5000 },
                { "name": "format", "status": "skipped" },
            ],
            "notes": ["dead not run, its entry is wrong: run is missing", "the turn changed .gates.json"],
        })
    );
}

// "are not ok with a gate out of time: nothing judged it"
#[test]
fn are_not_ok_with_a_gate_out_of_time_nothing_judged_it() {
    let _serial = serial();
    let turn = ran(
        vec![outcome_in("lint", true, 10.0), Outcome { timed_out: true, ..outcome_in("clones", false, 5000.0) }],
        &[],
        20.0,
    );
    assert_eq!(
        results(&turn),
        json!({
            "ok": false,
            "durationMs": 20,
            "gates": [
                { "name": "lint", "status": "passed", "durationMs": 10 },
                { "name": "clones", "status": "timed-out", "durationMs": 5000 },
            ],
            "notes": [],
        })
    );
}

fn long() -> String {
    (0..200).map(|at| format!("main.go:{at}: a problem")).collect::<Vec<_>>().join("\n")
}

fn block(dir: &str, output: &str) -> Block {
    Block { dir: dir.into(), output: output.into() }
}

fn vet(blocks: Vec<Block>) -> Outcome {
    Outcome { output: "unused".into(), blocks: Some(blocks), ..outcome("vet", false) }
}

// reports of report.ts is given the outcomes and the wording alone.
fn turn_of(outcomes: Vec<Outcome>, wording: Wording) -> CheckedTurn {
    CheckedTurn { outcomes, wording, ..Default::default() }
}

// "holds a block per project, under its folder, and none for the root of the repo"
#[test]
fn holds_a_block_per_project_under_its_folder_and_none_for_the_root_of_the_repo() {
    let _serial = serial();
    let outcomes = vec![vet(vec![block(".", "root.go:1: a problem"), block("jobs", "main.go:2: another")])];
    assert_eq!(
        reports_of(&turn_of(outcomes, Wording::default())),
        ["## vet\nroot.go:1: a problem\n\nin jobs, paths relative to it:\nmain.go:2: another"]
    );
}

// "shares the characters of the gate between its blocks: a short one whole, and no heading cut"
#[test]
fn shares_the_characters_of_the_gate_between_its_blocks_a_short_one_whole_and_no_heading_cut() {
    let _serial = serial();
    let outcomes = vec![vet(vec![block("api", &long()), block("jobs", "main.go:2: another")])];
    let wording = wording_of(vec![Gate { max_report_chars: Some(600.0), ..worded("vet") }]);
    let report = reports_of(&turn_of(outcomes, wording)).first().cloned().unwrap_or_default();
    assert!(matches(&report, r"^## vet\nin api, paths relative to it:\nmain\.go:0: a problem\n", ""), "{report}");
    assert!(matches(&report, "lines cut", ""), "{report}");
    assert!(
        report.ends_with("main.go:199: a problem\n\nin jobs, paths relative to it:\nmain.go:2: another"),
        "{report}"
    );
    assert!(len16(&report) < 800, "{}", len16(&report));
}

// "ends with the projects the gate ran out of time for"
#[test]
fn ends_with_the_projects_the_gate_ran_out_of_time_for() {
    let _serial = serial();
    let outcomes = vec![Outcome { unjudged: texts(&["jobs", "web"]), ..vet(vec![block("api", "a problem")]) }];
    assert_eq!(
        reports_of(&turn_of(outcomes, Wording::default())),
        ["## vet\nin api, paths relative to it:\na problem\n\nout of time, so not judged: jobs, web"]
    );
}

// "omits the lines the gate omits in each block"
#[test]
fn omits_the_lines_the_gate_omits_in_each_block() {
    let _serial = serial();
    let outcomes = vec![vet(vec![block("api", "a problem\n  at frame"), block("jobs", "  at frame\nb")])];
    let wording = wording_of(vec![Gate { omit_lines: Some("^\\s+at ".into()), ..worded("vet") }]);
    assert_eq!(
        reports_of(&turn_of(outcomes, wording)),
        ["## vet\nin api, paths relative to it:\na problem\n\nin jobs, paths relative to it:\nb"]
    );
}
