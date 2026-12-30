// The watch a gate keeps between turns, as its entry of the gates file gives it.
use super::gate::{DIRS, FILES, TURN};
use super::values::is_pattern;
use crate::js::{Res, string_array};
use serde_json::Value;

/**
 * A long-running command a gate keeps between turns, such as a test watch, with the patterns of its output that open
 * a cycle, close one, and mark a failure.
 */
#[derive(Clone, Debug)]
pub struct Watch {
    pub run: Vec<String>,
    pub cycle_start: String,
    pub cycle_end: String,
    /** Absent on a compared gate, which fails on the lines the last cycle added to the one the turn started on. */
    pub failed: Option<String>,
    /** A file of the repo the watch opens a cycle for each time its date changes, such as the tsconfig it reads. */
    pub sync: String,
    /** The files the watch lists once as it starts, and never again, such as the specs of ng test. */
    pub frozen: Option<String>,
}

const WATCH_FIELDS: [&str; 6] = ["run", "cycleStart", "cycleEnd", "failed", "sync", "frozen"];

fn is_absolute(path: &str) -> bool {
    path.starts_with('/')
}

pub(super) fn to_watch(watch: &Value, compared: bool) -> Res<Watch> {
    let Some(watch) = watch.as_object() else {
        return Err("watch holds run, cycleStart, cycleEnd, failed and sync".into());
    };
    if let Some(unknown) = watch.keys().find(|key| !WATCH_FIELDS.contains(&key.as_str())) {
        return Err(format!("unknown field watch.{unknown}"));
    }
    let run = watch.get("run").and_then(string_array).filter(|run| !run.is_empty());
    let Some(run) = run else { return Err("watch.run is a non-empty list of strings".into()) };
    if run.iter().any(|argument| [FILES, DIRS, TURN].iter().any(|token| argument.contains(token))) {
        return Err(format!("a watch outlives the turn: its run takes none of {FILES}, {DIRS} and {TURN}"));
    }
    let pattern = |field: &str| -> Res<String> {
        let value = watch.get(field);
        if is_pattern(value) {
            Ok(value.and_then(Value::as_str).unwrap_or_default().to_string())
        } else {
            Err(format!("watch.{field} is a regular expression on a line of its output"))
        }
    };
    let failed = watch.get("failed");
    if compared && failed.is_some() {
        return Err("a compared watch fails on the lines its cycle added: no watch.failed".into());
    }
    let sync = watch.get("sync").and_then(Value::as_str).unwrap_or_default();
    if sync.is_empty() || is_absolute(sync) || sync.split(['\\', '/']).any(|part| part == "..") {
        return Err(
            "watch.sync is a file of the repo the watch opens a cycle for when its date changes, such as its tsconfig"
                .into(),
        );
    }
    let frozen = watch.get("frozen");
    if frozen.is_some() && !is_pattern(frozen) {
        return Err("watch.frozen is a regular expression on the files the watch lists only as it starts".into());
    }
    let cycle_start = pattern("cycleStart")?;
    let cycle_end = pattern("cycleEnd")?;
    Ok(Watch {
        run,
        sync: sync.to_string(),
        frozen: frozen.and_then(Value::as_str).map(str::to_string),
        cycle_start,
        cycle_end,
        failed: if compared { None } else { Some(pattern("failed")?) },
    })
}
