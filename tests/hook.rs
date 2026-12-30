// The hooks: what each event of the agent is answered.
mod common;
use common::*;

use deterministic_gates::check::CheckedTurn;
use deterministic_gates::hook::{parse_hook_input, stop_output};
use deterministic_gates::js::strip_vt;
use deterministic_gates::outcome::Outcome;
use deterministic_gates::send_back::{Said, judge};
use serde_json::{Value, json};

// A check that runs these tests says there is no turn, through the environment they inherit: they start without it.
// The test holds serial().
fn without_no_turn() {
    unsafe { std::env::remove_var("GATES_NO_TURN") };
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| name.to_string()).collect()
}

/// A field of what a hook answered, or nothing when the hook said nothing or the field is not there.
fn field(answer: &Answer, name: &str) -> Option<Value> {
    answer.as_ref().and_then(|value| value.get(name)).cloned()
}

/// The owner's message of an answer, without its colours.
fn shown(answer: &Answer) -> String {
    strip_vt(&said(answer, "systemMessage"))
}

/// What a prompt hook adds to the context of the agent, empty when it adds nothing.
fn context(answer: &Answer) -> String {
    field(answer, "hookSpecificOutput")
        .and_then(|output| output.get("additionalContext").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_default()
}

/// A text field of the output of a stop, empty when it is not there.
fn text(output: &Value, name: &str) -> String {
    output.get(name).and_then(Value::as_str).unwrap_or_default().to_string()
}

macro_rules! assert_match {
    ($text:expr, $pattern:expr) => {
        assert_match!($text, $pattern, "")
    };
    ($text:expr, $pattern:expr, $flags:expr) => {{
        let text: String = $text;
        assert!(matches(&text, $pattern, $flags), "{:?} does not match /{}/{}", text, $pattern, $flags);
    }};
}

macro_rules! assert_no_match {
    ($text:expr, $pattern:expr) => {
        assert_no_match!($text, $pattern, "")
    };
    ($text:expr, $pattern:expr, $flags:expr) => {{
        let text: String = $text;
        assert!(!matches(&text, $pattern, $flags), "{:?} matches /{}/{}", text, $pattern, $flags);
    }};
}

// describe("parseHookInput")

// "keeps the fields it knows, with their types, and nothing from text it cannot read"
#[test]
fn keeps_the_fields_it_knows_with_their_types_and_nothing_from_text_it_cannot_read() {
    let _serial = serial();
    without_no_turn();
    let text = r#"{"session_id":"s","stop_hook_active":true,"cwd":"/r","last_assistant_message":"done","other":1}"#;
    let input = parse_hook_input(text);
    assert_eq!(input.session_id.as_deref(), Some("s"));
    assert_eq!(input.stop_hook_active, Some(true));
    assert_eq!(input.cwd.as_deref(), Some("/r"));
    assert_eq!(input.last_assistant_message.as_deref(), Some("done"));
    assert_eq!(input.source, None);
    for unread in [r#"{"session_id":3}"#, "not json"] {
        let input = parse_hook_input(unread);
        assert_eq!(input.session_id, None);
        assert_eq!(input.stop_hook_active, None);
        assert_eq!(input.cwd, None);
        assert_eq!(input.last_assistant_message, None);
        assert_eq!(input.source, None);
    }
}

// describe("stopOutput")

// A checked turn, with its default time and no skipped gate.
fn ran_these(outcomes: Vec<Outcome>) -> CheckedTurn {
    ran(outcomes, &[], 20.0)
}

// A first stop of a turn, with no waive line.
fn first_stop(turn: &CheckedTurn) -> Value {
    stop_output(turn, &judge(&turn.outcomes, &[], names(&["lint", "dead", "tests"]), 5.0, None), false)
}

// "only shows the summary when every gate passes"
#[test]
fn only_shows_the_summary_when_every_gate_passes() {
    let _serial = serial();
    without_no_turn();
    let output = first_stop(&ran_these(vec![outcome("lint", true)]));
    assert!(output.get("decision").is_none());
    assert!(!text(&output, "systemMessage").is_empty());
}

// "sends the agent back with the reports of the failed gates, and how to waive one"
#[test]
fn sends_the_agent_back_with_the_reports_of_the_failed_gates_and_how_to_waive_one() {
    let _serial = serial();
    without_no_turn();
    let output = first_stop(&ran_these(vec![outcome("lint", false), outcome("dead", true)]));
    assert_eq!(text(&output, "decision"), "block");
    assert_match!(text(&output, "reason"), r"## lint\nlint report");
    assert_match!(text(&output, "reason"), r#"^\[deterministic-gates:<gate>\]: waive "<reason>"$"#, "m");
    assert_match!(text(&output, "reason"), r"This is send-back 1 of 5\.");
    assert_match!(strip_vt(&text(&output, "systemMessage")), r"the agent is sent back to fix it \(1 of 5\)");
}

// "never sends the agent back for a gate out of time, and shows it apart from the green and the red"
#[test]
fn never_sends_the_agent_back_for_a_gate_out_of_time_and_shows_it_apart_from_the_green_and_the_red() {
    let _serial = serial();
    without_no_turn();
    let late = || Outcome { timed_out: true, ..outcome("tests", false) };
    let output = first_stop(&ran_these(vec![outcome("lint", true), late()]));
    assert!(output.get("decision").is_none());
    assert_match!(strip_vt(&text(&output, "systemMessage")), r"1\/2 gates green in .* · 1 out of time");
    assert_match!(strip_vt(&text(&output, "systemMessage")), r"⏱ tests");
    let both = first_stop(&ran_these(vec![outcome("lint", false), late()]));
    assert_eq!(text(&both, "decision"), "block");
    assert_no_match!(text(&both, "reason"), r"## tests");
}

// "shows a waived gate in its own colour with the reason under it, and hands back"
#[test]
fn shows_a_waived_gate_in_its_own_colour_with_the_reason_under_it_and_hands_back() {
    let _serial = serial();
    without_no_turn();
    let turn = ran_these(vec![outcome("lint", false), outcome("dead", true)]);
    let said = [Said { gate: "lint".into(), reason: "kept as asked".into() }];
    let output = stop_output(&turn, &judge(&turn.outcomes, &said, names(&["lint", "dead"]), 5.0, None), false);
    assert!(output.get("decision").is_none());
    let plain = strip_vt(&text(&output, "systemMessage"));
    let lines: Vec<&str> = plain.split('\n').collect();
    assert_match!(lines.first().copied().unwrap_or_default().to_string(), r"1\/2 gates green in .* · 1 waived$");
    assert_match!(lines.get(1).copied().unwrap_or_default().to_string(), r"^\u26A0\uFE0E lint ");
    assert_eq!(lines.get(2).copied(), Some("  * kept as asked"));
    assert_match!(text(&output, "systemMessage"), r"\x1b\[1;38;5;208m");
}

// describe("handleHook")

// "does nothing outside git, or in a repo with no gates file, at the prompt as at the stop"
#[test]
fn does_nothing_outside_git_or_in_a_repo_with_no_gates_file_at_the_prompt_as_at_the_stop() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let folder = agent.folder();
    assert_eq!(agent.prompt(&folder), None);
    assert_eq!(agent.stop(&folder), None);
    agent.init(&folder);
    assert_eq!(agent.prompt(&folder), None);
    assert_eq!(agent.stop(&folder), None);
    write_file(&folder, ".gates.json", &json!({ "gates": [] }).to_string());
    assert!(agent.stop(&folder).is_some());
}

/// What the agent is sent back with, in a repo of these gates, whose script said.mjs fails as given.
fn sent_back(agent: &Agent, gates: Value, script: &str) -> String {
    let repo = agent.repo_with(Some(&gates.to_string()));
    write_file(&repo, "said.mjs", script);
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "1");
    said(&agent.stop(&repo), "reason")
}

// "sends the agent back with the prompts of the repo, and tells a gate when its own is replaced"
#[test]
fn sends_the_agent_back_with_the_prompts_of_the_repo_and_tells_a_gate_when_its_own_is_replaced() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let script = r#"console.log(`own line: ${process.env.GATES_PROMPT_REPLACED ?? "kept"}`); process.exit(1);"#;
    let gates = json!([
        { "severity": "error", "files": "\\.ts$", "run": ["said.mjs"], "name": "added", "prompt": "Never edit src/generated." },
        {
            "severity": "error",
            "files": "\\.ts$",
            "run": ["said.mjs"],
            "name": "replaced",
            "prompt": { "replace": "Waive it, naming the file." },
        },
    ]);
    let reason =
        sent_back(&agent, json!({ "prompts": { "sendBack": "Ask before a refactor." }, "gates": gates }), script);
    assert_match!(reason.clone(), r"settle a question first\.\n\nAsk before a refactor\.");
    assert_match!(reason.clone(), r"## added\nNever edit src\/generated\.\nown line: kept");
    assert_match!(reason, r"## replaced\nWaive it, naming the file\.\nown line: 1");
}

// "never tells the command of a gate that there is no turn: the agent stops at the end of one"
#[test]
fn never_tells_the_command_of_a_gate_that_there_is_no_turn_the_agent_stops_at_the_end_of_one() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let script = r#"console.log(`no turn: ${process.env.GATES_NO_TURN ?? "unset"}`); process.exit(1);"#;
    let gates = json!([{ "name": "said", "severity": "error", "files": "\\.ts$", "run": ["said.mjs"] }]);
    assert_match!(sent_back(&agent, json!({ "gates": gates }), script), r"## said\nno turn: unset");
}

// "sends of the reports what the repo keeps: no omitted line, and no more characters than its total"
#[test]
fn sends_of_the_reports_what_the_repo_keeps_no_omitted_line_and_no_more_characters_than_its_total() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let script = r#"console.log(["noise", ...Array.from({ length: 300 }, (_, at) => `problem ${at}`)].join("\n")); process.exit(1);"#;
    let gate =
        json!({ "name": "list", "severity": "error", "files": "\\.ts$", "run": ["said.mjs"], "omitLines": "^noise$" });
    let reason = sent_back(&agent, json!({ "maxTotalReportChars": 500, "gates": [gate] }), script);
    // As slice(indexOf()) does: the whole text from the heading, or its last character when there is no heading.
    let report: String = match reason.find("## list") {
        Some(at) => reason[at..].to_string(),
        None => reason.chars().last().map(String::from).unwrap_or_default(),
    };
    assert!(report.starts_with("## list\nproblem 0\n"), "report: {report}");
    let length = report.encode_utf16().count();
    assert!(length < 560, "{length}");
}

// "sends the agent back for a gate that broke before its turn too, told to repair it"
#[test]
fn sends_the_agent_back_for_a_gate_that_broke_before_its_turn_too_told_to_repair_it() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let gate = json!({ "name": "types", "severity": "error", "files": "\\.ts$", "run": ["said.mjs"], "compare": "turn-start" });
    let reason =
        sent_back(&agent, json!({ "gates": [gate] }), r#"console.log("Cannot find module x"); process.exit(1);"#);
    assert_match!(reason, r"^## types\nThis gate broke instead of reporting: .*\nCannot find module x$", "m");
}

// "checks the repo the turn started in, whatever folder the agent stops in, its retry included"
#[test]
fn checks_the_repo_the_turn_started_in_whatever_folder_the_agent_stops_in_its_retry_included() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let started = agent.repo();
    let elsewhere = agent.repo();
    agent.prompt(&started);
    write_file(&started, "a.ts", "1");
    assert_eq!(said(&agent.stop(&elsewhere), "decision"), "block");
    assert_match!(said(&agent.stop_as(&elsewhere, true, ""), "systemMessage"), r"sent back to fix it \(2 of 5\)");
}

// "checks the folder the agent stops in, when no turn is in progress"
#[test]
fn checks_the_folder_the_agent_stops_in_when_no_turn_is_in_progress() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let started = agent.repo();
    let elsewhere = agent.repo();
    agent.prompt(&started);
    agent.stop(&started);
    assert_match!(said(&agent.stop(&elsewhere), "systemMessage"), r"no turn start recorded");
}

// "checks the repo the agent stops in, after a prompt from a folder with no gates"
#[test]
fn checks_the_repo_the_agent_stops_in_after_a_prompt_from_a_folder_with_no_gates() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let interrupted = agent.repo();
    let plain = agent.folder();
    let stopped = agent.repo();
    agent.prompt(&interrupted);
    agent.prompt(&plain);
    write_file(&stopped, "b.ts", "1");
    assert_eq!(said(&agent.stop(&stopped), "decision"), "block");
}

// A turn interrupted in one repo, a whole turn in another, then a prompt back in the first.
fn resumed_after_another_repo(agent: &Agent) -> String {
    let interrupted = agent.repo();
    let other = agent.repo();
    agent.prompt(&interrupted);
    write_file(&interrupted, "a.ts", "1");
    agent.prompt(&other);
    agent.stop(&other);
    agent.prompt(&interrupted);
    interrupted
}

// "checks an interrupted turn with the next turn of its repo, even after a turn in another repo"
#[test]
fn checks_an_interrupted_turn_with_the_next_turn_of_its_repo_even_after_a_turn_in_another_repo() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let interrupted = resumed_after_another_repo(&agent);
    assert_eq!(said(&agent.stop(&interrupted), "decision"), "block");
}

// "checks a resumed turn in its repo, whatever folder the agent stops in"
#[test]
fn checks_a_resumed_turn_in_its_repo_whatever_folder_the_agent_stops_in() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    resumed_after_another_repo(&agent);
    assert_eq!(said(&agent.stop(&agent.folder()), "decision"), "block");
}

// "never follows a checked turn into a retry of another one"
#[test]
fn never_follows_a_checked_turn_into_a_retry_of_another_one() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let checked = agent.repo();
    let plain = agent.folder();
    let stopped = agent.repo();
    agent.prompt(&checked);
    agent.stop(&checked);
    agent.prompt(&plain);
    write_file(&stopped, "b.ts", "1");
    // Another plugin's stop hook can block, so a retry may be the first stop the engine sees of a turn.
    assert_match!(shown(&agent.stop_as(&stopped, true, "")), r"✗ fail");
}

// "checks a turn with the gates it started with, even after the agent deleted the gates file"
#[test]
fn checks_a_turn_with_the_gates_it_started_with_even_after_the_agent_deleted_the_gates_file() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = agent.repo();
    agent.prompt(&repo);
    std::fs::remove_file(join(&repo, ".gates.json")).expect("the gates file goes");
    write_file(&repo, "a.ts", "1");
    assert_eq!(said(&agent.stop(&repo), "decision"), "block");
}

// "tells the owner at the stop too, when the gates of the repo the prompt came from cannot run"
#[test]
fn tells_the_owner_at_the_stop_too_when_the_gates_of_the_repo_the_prompt_came_from_cannot_run() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let interrupted = agent.repo();
    let unreadable = agent.repo_with(Some("{"));
    agent.prompt(&interrupted);
    agent.prompt(&unreadable);
    assert_match!(said(&agent.stop(&unreadable), "systemMessage"), r"could not run");
}

// "tells only the owner why the gates cannot run, instead of crashing"
#[test]
fn tells_only_the_owner_why_the_gates_cannot_run_instead_of_crashing() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let unreadable = agent.repo_with(Some("{"));
    for output in [agent.prompt(&unreadable), agent.stop(&unreadable)] {
        assert_eq!(field(&output, "decision"), None);
        assert_match!(said(&output, "systemMessage"), r"could not run: \.gates\.json is not valid JSON");
    }
}

// describe("a gate whose tool this machine does not have")

fn missing_tool_gates() -> Value {
    json!({
        "gates": [
            { "name": "lint", "severity": "error", "files": "\\.ts$", "run": ["no-such-tool", "{files}"] },
            { "name": "fail", "severity": "error", "files": "\\.ts$", "run": ["false"] },
        ],
    })
}

// "asks the agent once to install the tool, and tells the owner which gate is off"
#[test]
fn asks_the_agent_once_to_install_the_tool_and_tells_the_owner_which_gate_is_off() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = agent.repo_with(Some(&missing_tool_gates().to_string()));
    let asked = agent.prompt(&repo);
    assert_match!(context(&asked), r"- lint: no-such-tool is not installed");
    assert_match!(context(&asked), r"stay off until they are installed");
    assert_match!(shown(&asked), r"1 gate is off, a tool is missing");
    assert_eq!(agent.prompt(&repo), None);
}

// "asks in the words of the repo, when it has a prompt for the missing tools"
#[test]
fn asks_in_the_words_of_the_repo_when_it_has_a_prompt_for_the_missing_tools() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let mut gates = missing_tool_gates();
    gates["prompts"] = json!({ "missingTools": { "replace": "Run make tools." } });
    let repo = agent.repo_with(Some(&gates.to_string()));
    let asked = context(&agent.prompt(&repo));
    assert_match!(asked, r"- lint: no-such-tool is not installed.*\nRun make tools\.$");
}

// "asks again once the session starts again or resumes, never after a compaction"
#[test]
fn asks_again_once_the_session_starts_again_or_resumes_never_after_a_compaction() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = agent.repo_with(Some(&missing_tool_gates().to_string()));
    agent.prompt(&repo);
    agent.start(&repo, "compact");
    assert_eq!(agent.prompt(&repo), None);
    agent.start(&repo, "resume");
    assert!(field(&agent.prompt(&repo), "hookSpecificOutput").is_some_and(|output| !output.is_null()));
}

// "asks again when the list of missing tools changes"
#[test]
fn asks_again_when_the_list_of_missing_tools_changes() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = agent.repo_with(Some(&missing_tool_gates().to_string()));
    agent.prompt(&repo);
    let mut more = missing_tool_gates();
    more["gates"]
        .as_array_mut()
        .expect("the gates")
        .push(json!({ "name": "types", "severity": "error", "files": "\\.ts$", "run": ["no-other-tool"] }));
    write_file(&repo, ".gates.json", &more.to_string());
    assert_match!(context(&agent.prompt(&repo)), r"- types: no-other-tool");
}

// "sends the agent back for the gates that ran, never for the one that could not"
#[test]
fn sends_the_agent_back_for_the_gates_that_ran_never_for_the_one_that_could_not() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = agent.repo_with(Some(&missing_tool_gates().to_string()));
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "1");
    let stopped = agent.stop(&repo);
    assert_eq!(said(&stopped, "decision"), "block");
    assert_match!(said(&stopped, "reason"), r"^## fail$", "m");
    assert_no_match!(said(&stopped, "reason"), r"^## lint$", "m");
    assert_match!(shown(&stopped), r"lint not run: no-such-tool");
}

// describe("a turn that sends the agent back until each red gate is fixed or waived")

// Fails, saying what the file holds, while the file it is given exists.
const RED_IF: &str = r#"import { existsSync, readFileSync } from "node:fs";
const [, , file = ""] = process.argv;
if (existsSync(file)) {
  console.log(`problem in ${file}: ${readFileSync(file, 'utf8')}`);
  process.exit(1);
}"#;

// Gate a fails while a.bad exists, gate b while b.bad does.
fn turn_with(agent: &Agent, settings: Value) -> String {
    let gates: Vec<Value> = ["a", "b"]
        .iter()
        .map(|name| {
            json!({ "name": name, "severity": "error", "files": "\\.bad$", "run": ["red-if.mjs", format!("{name}.bad")] })
        })
        .collect();
    let mut file = json!({ "gates": gates });
    for (key, value) in settings.as_object().expect("settings") {
        file[key] = value.clone();
    }
    let repo = agent.repo_with(Some(&file.to_string()));
    write_file(&repo, "red-if.mjs", RED_IF);
    agent.prompt(&repo);
    repo
}

fn turn_of(agent: &Agent) -> String {
    turn_with(agent, json!({}))
}

fn waive(gate: &str, reason: &str) -> String {
    format!("I leave it.\n\n[deterministic-gates:{gate}]: waive \"{reason}\"")
}

// "tells the agent how to act once a session, and again once it starts again, a compaction included"
#[test]
fn tells_the_agent_how_to_act_once_a_session_and_again_once_it_starts_again_a_compaction_included() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let told = r"a silenced rule";
    let repo = turn_of(&agent);
    write_file(&repo, "a.bad", "x");
    assert_match!(said(&agent.stop(&repo), "reason"), told);
    let again = said(&agent.stop_as(&repo, true, ""), "reason");
    assert_no_match!(again.clone(), told);
    assert_match!(again, r#"\[deterministic-gates:<gate>\]: waive "<reason>""#);
    agent.prompt(&repo);
    write_file(&repo, "a.bad", "y");
    let next_turn = said(&agent.stop(&repo), "reason");
    assert_match!(next_turn.clone(), r"problem in a\.bad: y");
    assert_no_match!(next_turn, told);
    agent.start(&repo, "compact");
    agent.prompt(&repo);
    write_file(&repo, "a.bad", "z");
    assert_match!(said(&agent.stop(&repo), "reason"), told);
}

// "tells the agent how to act in each repo of a session, whose own words may differ"
#[test]
fn tells_the_agent_how_to_act_in_each_repo_of_a_session_whose_own_words_may_differ() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let first = turn_of(&agent);
    write_file(&first, "a.bad", "x");
    assert_match!(said(&agent.stop(&first), "reason"), r"a silenced rule");
    let second = turn_of(&agent);
    write_file(&second, "a.bad", "x");
    assert_match!(said(&agent.stop(&second), "reason"), r"a silenced rule");
}

// "sends the agent back again while a gate it did not waive stays red"
#[test]
fn sends_the_agent_back_again_while_a_gate_it_did_not_waive_stays_red() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = turn_of(&agent);
    write_file(&repo, "a.bad", "x");
    assert_eq!(said(&agent.stop(&repo), "decision"), "block");
    let again = agent.stop_as(&repo, true, "");
    assert_eq!(said(&again, "decision"), "block");
    assert_match!(said(&again, "reason"), r"This is send-back 2 of 5\.");
}

// "catches a fix that breaks another gate, still from the turn start"
#[test]
fn catches_a_fix_that_breaks_another_gate_still_from_the_turn_start() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = turn_of(&agent);
    write_file(&repo, "a.bad", "x");
    agent.stop(&repo);
    std::fs::remove_file(join(&repo, "a.bad")).expect("a.bad goes");
    write_file(&repo, "b.bad", "x");
    let again = agent.stop_as(&repo, true, "");
    assert_eq!(said(&again, "decision"), "block");
    assert_match!(said(&again, "reason"), r"^## b$", "m");
    assert_no_match!(said(&again, "reason"), r"^## a$", "m");
}

// "hands back once the agent waives the red gate, and shows the owner why"
#[test]
fn hands_back_once_the_agent_waives_the_red_gate_and_shows_the_owner_why() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = turn_of(&agent);
    write_file(&repo, "a.bad", "x");
    agent.stop(&repo);
    let handed = agent.stop_as(&repo, true, &waive("a", "kept as you asked"));
    assert_eq!(field(&handed, "decision"), None);
    assert_match!(shown(&handed), r"1 waived · after 1 send-back$", "m");
    assert_match!(shown(&handed), r"^\u26A0\uFE0E a .*\n {2}\* kept as you asked$", "m");
}

// "takes a waiver given before any send-back"
#[test]
fn takes_a_waiver_given_before_any_send_back() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = turn_of(&agent);
    write_file(&repo, "a.bad", "x");
    assert_eq!(field(&agent.stop_as(&repo, false, &waive("a", "kept as you asked")), "decision"), None);
}

// "sends the agent back for another red gate, reminding it of its waiver, which holds while unchanged"
#[test]
fn sends_the_agent_back_for_another_red_gate_reminding_it_of_its_waiver_which_holds_while_unchanged() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = turn_of(&agent);
    write_file(&repo, "a.bad", "x");
    write_file(&repo, "b.bad", "x");
    agent.stop(&repo);
    let again = agent.stop_as(&repo, true, &waive("a", "kept as you asked"));
    assert_eq!(said(&again, "decision"), "block");
    assert_match!(said(&again, "reason"), r"Waived this turn, not to fix: a\.");
    assert_match!(said(&again, "reason"), r"^## b$", "m");
    assert_no_match!(said(&again, "reason"), r"^## a$", "m");
    std::fs::remove_file(join(&repo, "b.bad")).expect("b.bad goes");
    let handed = agent.stop_as(&repo, true, "");
    assert_eq!(field(&handed, "decision"), None);
    assert_match!(shown(&handed), r"\* kept as you asked");
}

// "lets a waiver fall when the report of its gate changes, so the agent judges it again"
#[test]
fn lets_a_waiver_fall_when_the_report_of_its_gate_changes_so_the_agent_judges_it_again() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = turn_of(&agent);
    write_file(&repo, "a.bad", "one");
    agent.stop(&repo);
    write_file(&repo, "a.bad", "two");
    let again = agent.stop_as(&repo, true, &waive("a", "kept as you asked"));
    assert_eq!(said(&again, "decision"), "block");
    assert_match!(said(&again, "reason"), r"Your waiver of a no longer holds: its report changed\.");
}

// "tells the agent when a waive line names no gate of the turn"
#[test]
fn tells_the_agent_when_a_waive_line_names_no_gate_of_the_turn() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = turn_of(&agent);
    write_file(&repo, "a.bad", "x");
    agent.stop(&repo);
    let again = agent.stop_as(&repo, true, &waive("aa", "typo"));
    assert_eq!(said(&again, "decision"), "block");
    assert_match!(said(&again, "reason"), r"No gate is named aa\. The gates of this turn: a, b\.");
}

// "stops sending the agent back at the cap of the repo, and says so"
#[test]
fn stops_sending_the_agent_back_at_the_cap_of_the_repo_and_says_so() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = turn_with(&agent, json!({ "maxSendBacks": 2 }));
    write_file(&repo, "a.bad", "x");
    assert_eq!(said(&agent.stop(&repo), "decision"), "block");
    assert_eq!(said(&agent.stop_as(&repo, true, ""), "decision"), "block");
    let capped = agent.stop_as(&repo, true, "");
    assert_eq!(field(&capped, "decision"), None);
    assert_match!(shown(&capped), r"stopped after 2 send-backs$", "m");
}

// "never sends the agent back when the repo turns send-backs off"
#[test]
fn never_sends_the_agent_back_when_the_repo_turns_send_backs_off() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = turn_with(&agent, json!({ "maxSendBacks": 0 }));
    write_file(&repo, "a.bad", "x");
    let stopped = agent.stop(&repo);
    assert_eq!(field(&stopped, "decision"), None);
    assert_match!(shown(&stopped), r"send-backs are off$", "m");
}

// "counts the send-backs of each turn from zero"
#[test]
fn counts_the_send_backs_of_each_turn_from_zero() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let repo = turn_with(&agent, json!({ "maxSendBacks": 1 }));
    write_file(&repo, "a.bad", "x");
    assert_eq!(said(&agent.stop(&repo), "decision"), "block");
    agent.prompt(&repo);
    write_file(&repo, "b.bad", "x");
    assert_eq!(said(&agent.stop(&repo), "decision"), "block");
}

// "tells the owner at the prompt that resumes an interrupted turn, when its gates cannot run any more"
#[test]
fn tells_the_owner_at_the_prompt_that_resumes_an_interrupted_turn_when_its_gates_cannot_run_any_more() {
    let _serial = serial();
    without_no_turn();
    let agent = session_in_memory();
    let interrupted = agent.repo();
    agent.prompt(&interrupted);
    write_file(&interrupted, ".gates.json", "{");
    assert_match!(said(&agent.prompt(&interrupted), "systemMessage"), r"could not run");
}

#[test]
fn says_the_version_of_the_plugin_could_not_be_read_and_blocks_nothing_in_a_plugin_whose_manifest_gives_none() {
    let _serial = serial();
    let _plugin = plugin_at(None);
    let agent = session_in_memory();
    let repo = agent.repo();
    let unread = r"could not run: the version of the plugin could not be read in its package\.json\.$";
    assert_match!(said(&agent.start(&repo, "startup"), "systemMessage"), unread);
    assert_match!(said(&agent.prompt(&repo), "systemMessage"), unread);
    write_file(&repo, "a.ts", "changed");
    let stopped = agent.stop(&repo);
    assert_match!(said(&stopped, "systemMessage"), unread);
    assert_eq!(said(&stopped, "decision"), "");
    assert_eq!(agent.end(&repo), None);
}
