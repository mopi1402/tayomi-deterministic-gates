// A gate that keeps a watch: the sessions that share a watch, and when it stops.
mod common;
use common::temp::left_in_temp;
use common::watch::*;
use common::*;

use deterministic_gates::hook::handle_hook;
use deterministic_gates::snapshot::Cli;
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

// "shares one watch between two sessions of the same repo"
#[test]
fn shares_one_watch_between_two_sessions_of_the_same_repo() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs", "events.log"], json!({})));
    let other = session();
    agent.start(&repo, "startup");
    agent.prompt(&repo);
    other.start(&repo, "startup");
    other.prompt(&repo);
    assert_eq!(events(&repo, 1), ["started"]);
}

// "stops the watch when the last session of its repo ends, and keeps it while another one uses it"
#[test]
fn stops_the_watch_when_the_last_session_of_its_repo_ends_and_keeps_it_while_another_one_uses_it() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs", "events.log"], json!({})));
    let other = session();
    agent.start(&repo, "startup");
    other.prompt(&repo);
    assert_eq!(agent.end(&repo), None);
    // A watch that is stopped says so at once: the lines it has are read a while after the hook is over.
    assert_eq!(events(&repo, 1), ["started"]);
    other.end(&repo);
    assert_eq!(events(&repo, 2), ["started", "stopped"]);
}

// A session that ends leaves nothing behind: the system empties its temporary folder late, or never.
#[test]
fn leaves_nothing_in_the_temporary_folder_once_the_last_session_of_a_watch_ends() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs", "events.log"], json!({})));
    agent.start(&repo, "startup");
    agent.prompt(&repo);
    let version = deterministic_gates::engine::engine_version().expect("a version");
    let folder = watch_folder(&repo, &version);
    assert!(exists(&folder), "the watch keeps a folder while it runs");
    assert_ne!(left_in_temp(&agent), [] as [String; 0], "the session keeps its state while it lasts");
    // A watch stopped before its program has started says nothing of its life.
    assert_eq!(events(&repo, 1), ["started"]);
    agent.end(&repo);
    assert_eq!(events(&repo, 2), ["started", "stopped"]);
    assert!(!exists(&folder), "the folder of the watch is still there");
    assert_eq!(left_in_temp(&agent), [] as [String; 0]);
}

// "asks to install a watch program this machine does not have, and leaves the gate off"
#[test]
fn asks_to_install_a_watch_program_this_machine_does_not_have_and_leaves_the_gate_off() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["no-such-watcher"], json!({})));
    let asked = agent.prompt(&repo);
    let context = asked
        .as_ref()
        .and_then(|value| value.get("hookSpecificOutput"))
        .and_then(|output| output.get("additionalContext"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(matches(&context, r"- tests: no-such-watcher is not installed", ""), "context: {context}");
    write_file(&repo, "a.ts", "broken");
    let stopped = agent.stop(&repo);
    let_go_showing(&stopped, r"tests not run: no-such-watcher is not installed");
}

// "starts one watch when two sessions start at the same instant, each in its own process"
#[test]
fn starts_one_watch_when_two_sessions_start_at_the_same_instant_each_in_its_own_process() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs", "events.log"], json!({})));
    let sessions = [format!("test-{}", uuid()), format!("test-{}", uuid())];
    let hook = |id: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_deterministic-gates"))
            .args(["hook", "session-start"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the program runs");
        let event = json!({ "session_id": id, "cwd": repo, "hook_event_name": "SessionStart", "source": "startup" });
        child.stdin.take().expect("its input").write_all(event.to_string().as_bytes()).expect("the event written");
        child
    };
    let end = |id: &str| handle_hook(&Cli, "session-end", &json!({ "session_id": id, "cwd": repo }).to_string());
    // Both are started before either is waited for, as Promise.all does.
    let mut children: Vec<_> = sessions.iter().map(|id| hook(id)).collect();
    for child in &mut children {
        let _ = child.wait();
    }
    let lived = events(&repo, 1);
    for id in &sessions {
        let _ = end(id);
    }
    assert_eq!(lived, ["started"]);
    // The watch stops with the last session, writing in the repo: it is removed only once the watch is done.
    assert_eq!(events(&repo, 2), ["started", "stopped"]);
}

// "keeps every session of a watch that starts again, and stops it only when the last of them ends"
#[test]
fn keeps_every_session_of_a_watch_that_starts_again_and_stops_it_only_when_the_last_of_them_ends() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs", "events.log"], json!({})));
    let other = session();
    agent.prompt(&repo);
    other.prompt(&repo);
    write_file(&repo, "a.ts", "crash");
    agent.stop(&repo);
    write_file(&repo, "a.ts", "fixed");
    agent.prompt(&repo);
    assert_eq!(events(&repo, 2), ["started", "started"]);
    agent.end(&repo);
    assert_eq!(events(&repo, 2), ["started", "started"]);
    other.end(&repo);
    assert_eq!(events(&repo, 3), ["started", "started", "stopped"]);
}

// "shows out of time, without sending the agent back, a watch whose cycle is still open when time runs out"
#[test]
fn starts_a_watch_of_its_own_once_the_plugin_is_another_version_and_stops_the_one_of_the_version_before() {
    let _serial = serial();
    let plugin = plugin_at(Some("1.0.0"));
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs", "events.log"], json!({})));
    agent.start(&repo, "startup");
    assert_eq!(events(&repo, 1), ["started"]);
    plugin.version(Some("1.0.1"));
    agent.prompt(&repo);
    let mut life = events(&repo, 3);
    life.sort();
    assert_eq!(life, ["started", "started", "stopped"]);
    agent.end(&repo);
}
