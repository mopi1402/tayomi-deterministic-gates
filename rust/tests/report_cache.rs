// The port of src/core/report-cache.test.ts, test for test.
mod common;
use common::*;

use deterministic_gates::config::Gate;
use deterministic_gates::report_cache::{cache_reports, cached_reports};

fn knip() -> Gate {
    Gate {
        name: "dead".into(),
        files: "\\.ts$".into(),
        run: vec!["knip".into(), "--reporter".into(), "compact".into()],
        compared: true,
        ignore_lines: None,
        line_key: None,
        timeout_seconds: 30.0,
        watch: None,
        max_report_chars: None,
        omit_lines: None,
        prompt: None,
        broken_exit_codes: None,
        each: None,
    }
}

fn repo() -> String {
    format!("/repo-{}", uuid())
}

// describe("the report cache")

// "gives back the report kept for the same tree"
#[test]
fn gives_back_the_report_kept_for_the_same_tree() {
    let _serial = serial();
    let root = repo();
    cache_reports(&root, "tree-a", &[(&knip(), "a.ts: unused".to_string())]);
    assert_eq!(cached_reports(&root, "tree-a")(&knip()), Some("a.ts: unused".to_string()));
}

// "gives nothing for another tree, another repo, or a new command"
#[test]
fn gives_nothing_for_another_tree_another_repo_or_a_new_command() {
    let _serial = serial();
    let root = repo();
    cache_reports(&root, "tree-a", &[(&knip(), "a.ts: unused".to_string())]);
    assert_eq!(cached_reports(&root, "tree-b")(&knip()), None);
    assert_eq!(cached_reports(&repo(), "tree-a")(&knip()), None);
    assert_eq!(cached_reports(&root, "tree-a")(&Gate { run: vec!["knip".into()], ..knip() }), None);
}

// "keeps only the latest tree"
#[test]
fn keeps_only_the_latest_tree() {
    let _serial = serial();
    let root = repo();
    cache_reports(&root, "tree-a", &[(&knip(), "a".to_string())]);
    cache_reports(&root, "tree-b", &[(&knip(), "b".to_string())]);
    assert_eq!(cached_reports(&root, "tree-a")(&knip()), None);
    assert_eq!(cached_reports(&root, "tree-b")(&knip()), Some("b".to_string()));
}

#[test]
fn gives_nothing_once_the_plugin_is_another_version() {
    let _serial = serial();
    let plugin = plugin_at(Some("1.0.0"));
    let root = repo();
    cache_reports(&root, "tree-a", &[(&knip(), "a.ts: unused".to_string())]);
    assert_eq!(cached_reports(&root, "tree-a")(&knip()), Some("a.ts: unused".to_string()));
    plugin.version(Some("1.0.1"));
    assert_eq!(cached_reports(&root, "tree-a")(&knip()), None);
}
