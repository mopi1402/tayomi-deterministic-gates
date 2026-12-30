// The hooks: a turn that sends the agent back until each red gate is fixed or waived.
mod common;
use common::hook::*;
use common::*;

use serde_json::{Value, json};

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
