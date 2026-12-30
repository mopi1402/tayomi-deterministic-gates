use crate::config::Gate;
use crate::engine::engine_version;
use crate::js::{is_string_record, join, read_json_file, sha16, tmpdir};
use serde_json::{Map, Value, json};

// A turn almost always starts from the tree the previous turn ended on, so it reuses the reports of that tree
// instead of running the compared gates again while the prompt waits. A report is the output of one command on one
// tree, so the reports of a tree are kept by command, whatever the gate is called. The reports of another version of
// the engine are not reused.

struct Cache {
    tree: String,
    reports: Map<String, Value>,
}

fn cache_file(root: &str) -> String {
    join(&[&tmpdir(), &format!("gates-reports-{}.json", sha16(root))])
}

fn command_of(gate: &Gate) -> String {
    serde_json::to_string(&gate.run).unwrap_or_default()
}

fn read_cache(root: &str) -> Option<Cache> {
    let cache = read_json_file(&cache_file(root))?;
    let record = cache.as_object()?;
    let reports = record.get("reports").filter(|reports| is_string_record(reports))?.as_object()?.clone();
    let tree = record.get("tree")?.as_str()?.to_string();
    (record.get("engine")?.as_str()? == engine_version()?).then_some(Cache { tree, reports })
}

/** The reports kept for a tree, by gate. */
pub fn cached_reports(root: &str, tree: &str) -> impl Fn(&Gate) -> Option<String> + use<> {
    let reports = read_cache(root).filter(|cache| cache.tree == tree).map(|cache| cache.reports);
    move |gate| reports.as_ref()?.get(&command_of(gate))?.as_str().map(str::to_string)
}

/** Keeps reports for a tree, with the ones already kept for that tree, and in place of the ones of another tree. */
pub fn cache_reports(root: &str, tree: &str, reports: &[(&Gate, String)]) {
    // With no version to keep them under, the reports of one version would pass for the ones of the next.
    let Some(version) = engine_version() else { return };
    let mut kept = read_cache(root).filter(|cache| cache.tree == tree).map(|cache| cache.reports).unwrap_or_default();
    for (gate, report) in reports {
        kept.insert(command_of(gate), Value::String(report.clone()));
    }
    let cache = json!({ "engine": version, "tree": tree, "reports": kept });
    let _ = std::fs::write(cache_file(root), cache.to_string());
}
