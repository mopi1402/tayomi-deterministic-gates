// What the agent is told of the gates that failed.
mod common;
use common::report::*;
use common::*;

use deterministic_gates::check::{CheckedTurn, Wording};
use deterministic_gates::config::{Gate, Prompt, Prompts};
use deterministic_gates::js::len16;
use deterministic_gates::outcome::Outcome;
use deterministic_gates::report::{failures, tools_to_install};
use std::time::Instant;

// failures of report.ts reads the outcomes of the turn: the Rust one is given them apart.
fn failures_of(turn: &CheckedTurn, told: &[&str], brief: bool) -> String {
    failures(turn, &turn.outcomes, &strings(told), brief)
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
        // Each line is one a helper counts apart, the only ones that are counted.
        let output = (0..lines).map(|at| format!("a.ts:{at}: `x` (2)\tunused")).collect::<Vec<_>>().join("\n");
        let turn = ran(vec![Outcome { output, ..outcome("tests", false) }], &[], 20.0);
        let once = || {
            let started = Instant::now();
            failures_of(&turn, &[], false);
            started.elapsed().as_secs_f64() * 1000.0
        };
        (0..3).map(|_| once()).fold(f64::INFINITY, f64::min)
    };
    let (short, long) = (ms_for(10_000), ms_for(40_000));
    assert!(long < short * 10.0, "{short} ms for 10 000 lines, {long} ms for 40 000");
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
        &tools_to_install(&strings(&["lint: eslint is not installed"]), None),
        r"- lint: eslint is not installed\nInstall these",
        ""
    ));
    let added = tools_to_install(&strings(&["lint: x"]), Some(&prompt("Use pnpm.", false)));
    assert!(matches(&added, r"every other gate still runs\.\nUse pnpm\.$", ""), "{added}");
    assert_eq!(
        tools_to_install(&strings(&["lint: x"]), Some(&prompt("Tell the owner.", true))),
        "Some gates of this repo cannot run on this machine, for a missing tool:\n- lint: x\nTell the owner."
    );
}
