// The cheapest green is to silence the rule. This prints the rule suppressions the turn added to the changed files,
// one per line, compared with the file as the turn started: the ones already there are the owner's business.

use super::told;
use crate::js::{Res, regex, trim};
use crate::snapshot::{Cli, Git};
use std::collections::HashMap;

/** The ways to silence a rule in the languages of the catalog: linters, type checkers, formatters, scanners. */
const SUPPRESSIONS: &str = r"eslint-disable|stylelint-disable|@ts-(ignore|expect-error|nocheck)|prettier-ignore|biome-ignore|\bnoqa\b|type:\s*ignore|pylint:\s*disable|fmt:\s*(off|skip)|\bnosec\b|\bnolint\b|go:nolint|coverage:\s*ignore|pragma:\s*no cover|#!?\[[^\]]*\b(allow|expect)\s*\(|rustfmt::skip";

#[derive(Debug, PartialEq)]
pub struct Suppression {
    pub line: usize,
    pub text: String,
}

/**
 * The suppressions the file holds now and did not hold as the turn started. Each one of the turn start stands for one
 * of now that says the same, so a second one beside it is new.
 */
pub fn new_suppressions(before: Option<&str>, after: &str) -> Vec<Suppression> {
    let Ok(pattern) = regex(SUPPRESSIONS) else { return Vec::new() };
    // A suppression from where it starts to the end of its line, without the code before it: a change of that code
    // does not make it new.
    let suppression_of = |line: &str| pattern.find(line).map(|found| trim(&line[found.start()..]).to_string());
    let mut held: HashMap<String, usize> = HashMap::new();
    for line in before.unwrap_or_default().split('\n') {
        if let Some(suppression) = suppression_of(line) {
            *held.entry(suppression).or_default() += 1;
        }
    }
    let mut found = Vec::new();
    for (index, text) in after.split('\n').enumerate() {
        let Some(suppression) = suppression_of(text) else { continue };
        match held.get_mut(&suppression) {
            Some(left) if *left > 0 => *left -= 1,
            _ => found.push(Suppression { line: index + 1, text: trim(text).to_string() }),
        }
    }
    found
}

pub(super) fn new_suppressions_in(root: &str, turn: &str, files: &[String]) -> Res<i32> {
    let before = Cli.files_as(root, turn, files)?;
    let mut found = Vec::new();
    for (file, before) in files.iter().zip(before) {
        let bytes = std::fs::read(crate::js::resolve(&[root, file])).map_err(|error| format!("{file}: {error}"))?;
        for Suppression { line, text } in new_suppressions(before.as_deref(), &String::from_utf8_lossy(&bytes)) {
            found.push(format!("{file}:{line}: {text}"));
        }
    }
    Ok(told("New rule suppressions: fix the code, never the check.", &found))
}
