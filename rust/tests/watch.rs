// The port of src/hook/watch.test.ts: a gate that keeps a watch.
mod common;
use common::*;

use deterministic_gates::hook::handle_hook;
use deterministic_gates::js::strip_vt;
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// The field of an answer as it is, nothing when the hook said nothing or the field is not there: what the TypeScript
/// tests compare with undefined.
fn field(answer: &Answer, name: &str) -> Option<Value> {
    answer.as_ref().and_then(|value| value.get(name)).cloned()
}

/// What the hook shows the user, without the colours.
fn shown(answer: &Answer) -> String {
    strip_vt(&said(answer, "systemMessage"))
}

/// The date of a file in milliseconds, as statSync gives it.
fn mtime_ms(path: &str) -> u128 {
    let modified = std::fs::metadata(path).expect("the file").modified().expect("its date");
    modified.duration_since(SystemTime::UNIX_EPOCH).expect("after 1970").as_nanos()
}

/// A watch of another version, removed when the test ends, as the finally of the TypeScript test does.
struct Removed(OtherWatch);

impl Drop for Removed {
    fn drop(&mut self) {
        self.0.remove();
    }
}

// "sends the agent back with the failing lines of the last cycle of the watch the prompt started"
#[test]
fn sends_the_agent_back_with_the_failing_lines_of_the_last_cycle_of_the_watch_the_prompt_started() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "broken");
    let stopped = agent.stop(&repo);
    assert_sent_back_for(&stopped, "a.ts");
}

// "starts the watch at the stop when no hook started it, and judges the turn on it"
#[test]
fn starts_the_watch_at_the_stop_when_no_hook_started_it_and_judges_the_turn_on_it() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    write_file(&repo, "a.ts", "broken");
    let stopped = agent.stop(&repo);
    assert_sent_back_for(&stopped, "a.ts");
}

// "passes a turn that fixes the failure, judged on the last cycle alone"
#[test]
fn passes_a_turn_that_fixes_the_failure_judged_on_the_last_cycle_alone() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "broken");
    agent.stop(&repo);
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "fixed");
    let stopped = agent.stop(&repo);
    assert_eq!(field(&stopped, "decision"), None);
    assert!(matches(&shown(&stopped), r"1\/1 gates green", ""), "shown: {}", shown(&stopped));
}

// "sends the agent back with only the lines a compared watch added since the turn started"
#[test]
fn sends_the_agent_back_with_only_the_lines_a_compared_watch_added_since_the_turn_started() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, compared());
    write_file(&repo, "old.ts", "broken");
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "broken");
    let stopped = agent.stop(&repo);
    assert_sent_back_for(&stopped, "a.ts");
    assert!(!matches(&said(&stopped, "reason"), r"old\.ts", ""), "reason: {}", said(&stopped, "reason"));
}

// "passes a turn whose compared watch prints only the failures the turn started with"
#[test]
fn passes_a_turn_whose_compared_watch_prints_only_the_failures_the_turn_started_with() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, compared());
    write_file(&repo, "old.ts", "broken");
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "fine");
    let stopped = agent.stop(&repo);
    assert_eq!(field(&stopped, "decision"), None);
    let shown = shown(&stopped);
    assert!(matches(&shown, r"1\/1 gates green", ""), "shown: {shown}");
    assert!(!matches(&shown, r"not compared", ""), "shown: {shown}");
}

// "says a compared watch with no report from the turn start judged nothing"
#[test]
fn says_a_compared_watch_with_no_report_from_the_turn_start_judged_nothing() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, compared());
    write_file(&repo, "a.ts", "broken");
    let stopped = agent.stop(&repo);
    assert_eq!(field(&stopped, "decision"), None);
    assert!(
        matches(&shown(&stopped), r"tests not judged: no report from the turn start to compare its cycle with", ""),
        "shown: {}",
        shown(&stopped)
    );
}

// "sends the agent back with the lines a failed build prints after the line that ends its cycle"
#[test]
fn sends_the_agent_back_with_the_lines_a_failed_build_prints_after_the_line_that_ends_its_cycle() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "syntax");
    let stopped = agent.stop(&repo);
    assert_eq!(field(&stopped, "decision"), Some(json!("block")));
    assert!(
        matches(&said(&stopped, "reason"), r"^build failed\nerror: a\.ts$", "m"),
        "reason: {}",
        said(&stopped, "reason")
    );
}

// "skips the gate without waiting on the watch when the turn changes no file it looks at"
#[test]
fn skips_the_gate_without_waiting_on_the_watch_when_the_turn_changes_no_file_it_looks_at() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    agent.prompt(&repo);
    write_file(&repo, "notes.md", "words");
    let asked = mtime_ms(&join(&repo, "watch.sync"));
    let stopped = agent.stop(&repo);
    // The engine asks a watch for a cycle by touching its sync file: left as it was, the watch was not asked.
    assert_eq!(mtime_ms(&join(&repo, "watch.sync")), asked);
    assert!(matches(&shown(&stopped), r"no gate looks at the 1 changed file", ""), "shown: {}", shown(&stopped));
}

// "leaves out a gate whose watch is wrong, says why, and still runs the others"
#[test]
fn leaves_out_a_gate_whose_watch_is_wrong_says_why_and_still_runs_the_others() {
    let _serial = serial();
    let agent = session();
    let mut compared_with_failed = gate();
    compared_with_failed["compare"] = json!("turn-start");
    let cases: Vec<(Value, &str)> = vec![
        (gate_with(&["watch.mjs", "{files}"], json!({})), r"tests not run, its entry is wrong: a watch outlives the turn"),
        (
            gate_with(&["watch.mjs", "--since={turn}"], json!({})),
            r"tests not run, its entry is wrong: a watch outlives the turn",
        ),
        (
            gate_with(&["watch.mjs"], json!({ "failed": "(" })),
            r"tests not run, its entry is wrong: watch\.failed is a regular expression",
        ),
        (gate_with(&["watch.mjs"], json!({ "cycleEnd": null })), r"watch\.cycleEnd is a regular expression"),
        (gate_with(&["watch.mjs"], json!({ "debounce": 1 })), r"unknown field watch\.debounce"),
        (
            gate_with(&["watch.mjs"], json!({ "sync": null })),
            r"watch\.sync is a file of the repo the watch opens a cycle for",
        ),
        (gate_with(&["watch.mjs"], json!({ "sync": "../watch.sync" })), r"watch\.sync is a file of the repo"),
        (gate_with(&["watch.mjs"], json!({ "frozen": "(" })), r"watch\.frozen is a regular expression"),
        (compared_with_failed, r"a compared watch fails on the lines its cycle added: no watch\.failed"),
    ];
    for (entry, why) in cases {
        let gates = json!({
            "gates": [entry, { "name": "fail", "severity": "error", "files": "\\.ts$", "run": ["false"] }],
        });
        let repo = agent.repo_with(Some(&gates.to_string()));
        agent.prompt(&repo);
        write_file(&repo, "a.ts", "broken");
        let stopped = agent.stop(&repo);
        assert!(matches(&said(&stopped, "reason"), r"^## fail$", "m"), "{why}, reason: {}", said(&stopped, "reason"));
        assert!(matches(&shown(&stopped), why, ""), "{why}, shown: {}", shown(&stopped));
    }
}

// "judges a change made while the watch built for the first time, after it read the files, before it looked for changes"
#[test]
fn judges_a_change_made_while_the_watch_built_for_the_first_time_after_it_read_the_files_before_it_looked_for_changes()
{
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs", "events.log", "300", "1500"], json!({})));
    write_file(&repo, "a.ts", "fine");
    agent.prompt(&repo);
    events(&repo, 1);
    write_file(&repo, "a.ts", "broken");
    assert_sent_back_for(&agent.stop(&repo), "a.ts");
}

// "judges a change the watch missed, when a change of another file opens the cycle its own touch did not"
#[test]
fn judges_a_change_the_watch_missed_when_a_change_of_another_file_opens_the_cycle_its_own_touch_did_not() {
    let _serial = serial();
    let agent = session();
    // The watch says its first cycle has ended 600 ms before it looks for changes: a touch made in between is lost.
    let repo = watched_with(&agent, gate_with(&["watch.mjs", "events.log", "100", "1500", "", "600"], json!({})));
    write_file(&repo, "a.ts", "fine");
    write_file(&repo, "other.ts", "fine");
    agent.prompt(&repo);
    events(&repo, 1);
    write_file(&repo, "a.ts", "broken");
    // Another gate, or another session, keeps changing a file meanwhile: the watch opens a cycle for it, which is
    // no answer to a touch the watch did not see. Not faster than the supervisor of the watch records cycles on a slow
    // disk: a watch that cycles ten times a second gets ahead of the count the engine reads.
    let done = AtomicBool::new(false);
    let stopped = std::thread::scope(|scope| {
        scope.spawn(|| {
            let until = Instant::now() + Duration::from_millis(3000);
            while !done.load(Ordering::SeqCst) && Instant::now() < until {
                sleep(250);
                if let Ok(file) = std::fs::File::options().write(true).open(join(&repo, "other.ts")) {
                    let _ = file.set_modified(SystemTime::now());
                }
            }
        });
        let stopped = agent.stop(&repo);
        done.store(true, Ordering::SeqCst);
        stopped
    });
    assert_sent_back_for(&stopped, "a.ts");
}

// "starts the watch again for a file created since it started, when it lists such files only as it starts"
#[test]
fn starts_the_watch_again_for_a_file_created_since_it_started_when_it_lists_such_files_only_as_it_starts() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(
        &agent,
        gate_with(&["watch.mjs", "events.log", "300", "0", "known"], json!({ "frozen": "\\.ts$" })),
    );
    past_first_cycle(&agent, &repo);
    write_file(&repo, "b.ts", "broken");
    let stopped = agent.stop(&repo);
    assert_sent_back_for(&stopped, "b.ts");
    // Started once more, and once only, to read the file it did not know: the next stop finds a watch that knows it.
    assert_sent_back_for(&agent.stop(&repo), "b.ts");
    assert_eq!(events(&repo, 3), ["started", "stopped", "started"]);
}

// "starts the watch again for a file deleted since it started, when it lists such files only as it starts"
#[test]
fn starts_the_watch_again_for_a_file_deleted_since_it_started_when_it_lists_such_files_only_as_it_starts() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(
        &agent,
        gate_with(&["watch.mjs", "events.log", "300", "0", "known"], json!({ "frozen": "\\.ts$" })),
    );
    write_file(&repo, "b.ts", "fine");
    past_first_cycle(&agent, &repo);
    remove(&join(&repo, "b.ts"));
    let stopped = agent.stop(&repo);
    assert_eq!(field(&stopped, "decision"), None, "{}", said(&stopped, "reason"));
    assert_eq!(events(&repo, 3), ["started", "stopped", "started"]);
}

// "keeps the watch for a file created since it started, when it finds such files itself"
#[test]
fn keeps_the_watch_for_a_file_created_since_it_started_when_it_finds_such_files_itself() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs", "events.log"], json!({})));
    past_first_cycle(&agent, &repo);
    write_file(&repo, "b.ts", "broken");
    assert_sent_back_for(&agent.stop(&repo), "b.ts");
    assert_eq!(events(&repo, 1), ["started"]);
}

// "waits for a watch that is slow to see a change, and judges the turn on the cycle it asked for"
#[test]
fn waits_for_a_watch_that_is_slow_to_see_a_change_and_judges_the_turn_on_the_cycle_it_asked_for() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs", "", "1000"], json!({})));
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "broken");
    assert_sent_back_for(&agent.stop(&repo), "a.ts");
}

// "judges a change to a file the watch never reads on the cycle the watch answers with"
#[test]
fn judges_a_change_to_a_file_the_watch_never_reads_on_the_cycle_the_watch_answers_with() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    let stopped = stop_on_unread_file(&agent, &repo);
    // The watch answers the engine as for any other turn, so the gate is judged, not out of time.
    assert_eq!(field(&stopped, "decision"), None);
    assert!(matches(&shown(&stopped), r"1\/1 gates green", ""), "shown: {}", shown(&stopped));
}

// "shows out of time, never green, a watch that opens no cycle when asked, whatever its last cycle says"
#[test]
fn shows_out_of_time_never_green_a_watch_that_opens_no_cycle_when_asked_whatever_its_last_cycle_says() {
    let _serial = serial();
    let agent = session();
    // A sync file the watch does not look at: it never answers, so no cycle is known to hold the turn.
    let mut entry = gate_with(&["watch.mjs"], json!({ "sync": "other.sync" }));
    entry["timeoutSeconds"] = json!(3);
    let repo = watched_with(&agent, entry);
    write_file(&repo, "other.sync", "");
    let stopped = stop_on_unread_file(&agent, &repo);
    assert_eq!(field(&stopped, "decision"), None);
    assert!(
        matches(&shown(&stopped), r"0\/1 gates green in .* · 1 out of time", ""),
        "shown: {}",
        shown(&stopped)
    );
}

// "judges, at the next stop the watch answers, the files of a turn it was out of time for"
#[test]
fn judges_at_the_next_stop_the_watch_answers_the_files_of_a_turn_it_was_out_of_time_for() {
    let _serial = serial();
    let agent = session();
    // A first cycle much longer than the time of the gate: the stop of the first turn is out of time, even when a
    // busy machine makes the prompt before it slow.
    let mut entry = gate_with(&["watch.mjs", "", "300", "5500"], json!({}));
    entry["timeoutSeconds"] = json!(2);
    let repo = watched_with(&agent, entry);
    write_file(&repo, "a.ts", "fine");
    agent.prompt(&repo);
    // Broken once the watch has read it, and before it looks for changes: it never sees this change by itself.
    sleep(1000);
    write_file(&repo, "a.ts", "broken");
    let late = agent.stop(&repo);
    assert!(matches(&shown(&late), r"1 out of time", ""), "shown: {}", shown(&late));
    sleep(3000);
    // The next turn changes another file: the one the watch still owes a cycle for is asked for again with it.
    agent.prompt(&repo);
    write_file(&repo, "b.ts", "fine");
    assert_sent_back_for(&agent.stop(&repo), "a.ts");
}

// "fails a watch whose sync file does not exist, and says so"
#[test]
fn fails_a_watch_whose_sync_file_does_not_exist_and_says_so() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs"], json!({ "sync": "missing.sync" })));
    assert_fails_a_clean_turn(&agent, &repo, r"its watch\.sync, missing\.sync, does not exist");
}

// "judges each of two sessions that stop at the same instant on the watch they share"
#[test]
fn judges_each_of_two_sessions_that_stop_at_the_same_instant_on_the_watch_they_share() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    let other = session();
    agent.prompt(&repo);
    other.prompt(&repo);
    write_file(&repo, "a.ts", "broken");
    let stops = std::thread::scope(|scope| {
        let first = scope.spawn(|| agent.stop(&repo));
        let second = scope.spawn(|| other.stop(&repo));
        [first.join().expect("the first stop"), second.join().expect("the second stop")]
    });
    for stopped in &stops {
        assert_sent_back_for(stopped, "a.ts");
    }
}

// "sends the agent back with the last lines of a watch that exited, and starts it again at the next prompt"
#[test]
fn sends_the_agent_back_with_the_last_lines_of_a_watch_that_exited_and_starts_it_again_at_the_next_prompt() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "crash");
    let stopped = agent.stop(&repo);
    assert_eq!(field(&stopped, "decision"), Some(json!("block")));
    assert!(
        matches(
            &said(&stopped, "reason"),
            r"^## tests\nThis gate broke instead of reporting: .*\nThe watch stopped\. Its last lines:\n(.+\n)*crashing on a\.ts$",
            "m"
        ),
        "reason: {}",
        said(&stopped, "reason")
    );
    write_file(&repo, "a.ts", "fixed");
    agent.prompt(&repo);
    write_file(&repo, "b.ts", "broken");
    let again = agent.stop(&repo);
    assert!(matches(&said(&again, "reason"), r"^## tests\nFAIL b\.ts$", "m"), "reason: {}", said(&again, "reason"));
}

// "starts the watch as soon as the session starts"
#[test]
fn starts_the_watch_as_soon_as_the_session_starts() {
    let _serial = serial();
    let agent = session();
    let repo = watched_with(&agent, gate_with(&["watch.mjs", "events.log"], json!({})));
    assert_eq!(agent.start(&repo, "startup"), None);
    assert_eq!(events(&repo, 1), ["started"]);
}

// "stops the watch another version of the engine started for the gate, once its last session uses the one of this version"
#[test]
fn stops_the_watch_another_version_of_the_engine_started_for_the_gate_once_its_last_session_uses_the_one_of_this_version()
 {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    let mut older = Removed(watch_of_another_version(&repo, &[&agent.id]));
    agent.prompt(&repo);
    assert_eq!(older.0.stopped_within(3000), true);
}

// "keeps the watch of another version that another session still uses, and the one of another repo"
#[test]
fn keeps_the_watch_of_another_version_that_another_session_still_uses_and_the_one_of_another_repo() {
    let _serial = serial();
    let agent = session();
    let repo = watched(&agent);
    let mut shared = Removed(watch_of_another_version(&repo, &[&agent.id, "neighbour"]));
    let mut elsewhere = Removed(watch_of_another_version(&agent.repo(), &[&agent.id]));
    agent.prompt(&repo);
    assert_eq!(shared.0.stopped_within(1000), false);
    assert_eq!(elsewhere.0.stopped_within(0), false);
}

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
    assert_eq!(events(&repo, 2), ["started"]);
    other.end(&repo);
    assert_eq!(events(&repo, 2), ["started", "stopped"]);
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
    assert_eq!(field(&stopped, "decision"), None);
    assert!(
        matches(&shown(&stopped), r"tests not run: no-such-watcher is not installed", ""),
        "shown: {}",
        shown(&stopped)
    );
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
    let end = |id: &str| handle_hook("session-end", &json!({ "session_id": id, "cwd": repo }).to_string());
    // Both are started before either is waited for, as Promise.all does.
    let mut children: Vec<_> = sessions.iter().map(|id| hook(id)).collect();
    for child in &mut children {
        let _ = child.wait();
    }
    let lived = events(&repo, 2);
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
    assert_eq!(events(&repo, 3), ["started", "started"]);
    other.end(&repo);
    assert_eq!(events(&repo, 3), ["started", "started", "stopped"]);
}

// "shows out of time, without sending the agent back, a watch whose cycle is still open when time runs out"
#[test]
fn shows_out_of_time_without_sending_the_agent_back_a_watch_whose_cycle_is_still_open_when_time_runs_out() {
    let _serial = serial();
    let agent = session();
    let mut entry = gate_with(&["watch.mjs"], json!({ "cycleEnd": "^never$" }));
    entry["timeoutSeconds"] = json!(2);
    let repo = watched_with(&agent, entry);
    agent.prompt(&repo);
    write_file(&repo, "a.ts", "broken");
    let stopped = agent.stop(&repo);
    assert_eq!(field(&stopped, "decision"), None);
    assert!(
        matches(&shown(&stopped), r"0\/1 gates green in .* · 1 out of time", ""),
        "shown: {}",
        shown(&stopped)
    );
}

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
