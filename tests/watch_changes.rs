// A gate that keeps a watch: the changes a watch misses, and the files created or deleted since it started.
mod common;
use common::*;

use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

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
