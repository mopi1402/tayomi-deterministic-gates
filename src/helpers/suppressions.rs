// The cheapest green is to silence the rule. This prints the rule suppressions the turn added to the changed files,
// one per line, compared with the file as the turn started: the ones already there are the owner's business.

use super::told;
use crate::js::{Res, regex, trim};
use crate::snapshot::{Cli, Git, removed_since};
use std::collections::HashMap;

/** The ways to silence a rule in the languages of the catalog: linters, type checkers, formatters, scanners. */
const SUPPRESSIONS: &str = r"eslint-disable|stylelint-disable|@ts-(ignore|expect-error|nocheck)|prettier-ignore|biome-ignore|\bnoqa\b|type:\s*ignore|pylint:\s*disable|fmt:\s*(off|skip)|\bnosec\b|\bnolint\b|go:nolint|coverage:\s*ignore|pragma:\s*no cover|#!?\[[^\]]*\b(allow|expect)\s*\(|rustfmt::skip";

#[derive(Debug, PartialEq)]
pub struct Suppression {
    pub line: usize,
    pub text: String,
}

/** The suppressions some texts held, each with the times it was there: what a turn may hold again without adding one. */
struct Held(HashMap<String, usize>);

impl Held {
    /** Whether one of them stands for this suppression, which spends it. */
    fn spend(&mut self, suppression: &str) -> bool {
        self.0.get_mut(suppression).filter(|left| **left > 0).map(|left| *left -= 1).is_some()
    }

    fn add(&mut self, other: Held) {
        for (suppression, times) in other.0 {
            *self.0.entry(suppression).or_default() += times;
        }
    }
}

// A suppression from where it starts to the end of its line, without the code before it: a change of that code does
// not make it new.
fn suppression_of(pattern: &regress::Regex, line: &str) -> Option<String> {
    pattern.find(line).map(|found| trim(&line[found.start()..]).to_string())
}

fn held_by(texts: &[&str]) -> Held {
    let mut held = HashMap::new();
    let Ok(pattern) = regex(SUPPRESSIONS) else { return Held(held) };
    for line in texts.iter().flat_map(|text| text.split('\n')) {
        if let Some(suppression) = suppression_of(&pattern, line) {
            *held.entry(suppression).or_default() += 1;
        }
    }
    Held(held)
}

// The suppressions the text holds past the ones held. Each one held stands for one of now that says the same, and is
// spent by it: a second one beside it is new.
fn new_past(held: &mut Held, after: &str) -> Vec<Suppression> {
    let Ok(pattern) = regex(SUPPRESSIONS) else { return Vec::new() };
    let mut found = Vec::new();
    for (index, text) in after.split('\n').enumerate() {
        if suppression_of(&pattern, text).is_some_and(|suppression| !held.spend(&suppression)) {
            found.push(Suppression { line: index + 1, text: trim(text).to_string() });
        }
    }
    found
}

/** The suppressions the file holds now and did not hold as the turn started. */
pub fn new_suppressions(before: Option<&str>, after: &str) -> Vec<Suppression> {
    new_past(&mut held_by(&[before.unwrap_or_default()]), after)
}

/**
 * The suppressions the turn added to these files, each given as its text when the turn started and now, with the
 * place of its file in the list. What a file lost, and what a removed file held, stands once for a suppression that
 * says the same in another file: a file moved, or split into several, holds no more than the ones it came from did.
 */
pub fn new_among(files: &[(Option<&str>, &str)], removed: &[&str]) -> Vec<(usize, Suppression)> {
    let mut moved = held_by(removed);
    let mut found = Vec::new();
    for (at, (before, after)) in files.iter().enumerate() {
        let mut own = held_by(&[before.unwrap_or_default()]);
        found.extend(new_past(&mut own, after).into_iter().map(|new| (at, new)));
        moved.add(own);
    }
    let Ok(pattern) = regex(SUPPRESSIONS) else { return found };
    found.retain(|(_, new)| !suppression_of(&pattern, &new.text).is_some_and(|suppression| moved.spend(&suppression)));
    found
}

pub(super) fn new_suppressions_in(root: &str, turn: &str, files: &[String]) -> Res<i32> {
    let before = Cli.files_as(root, turn, files)?;
    let removed = Cli.files_as(root, turn, &removed_since(root, turn)?)?;
    let mut after = Vec::new();
    for file in files {
        let bytes = std::fs::read(crate::js::resolve(&[root, file])).map_err(|error| format!("{file}: {error}"))?;
        after.push(String::from_utf8_lossy(&bytes).into_owned());
    }
    let texts: Vec<_> = before.iter().zip(&after).map(|(before, after)| (before.as_deref(), after.as_str())).collect();
    let new = new_among(&texts, &removed.iter().flatten().map(String::as_str).collect::<Vec<_>>());
    let found: Vec<_> = new.iter().map(|(at, new)| format!("{}:{}: {}", files[*at], new.line, new.text)).collect();
    Ok(told("New rule suppressions: fix the code, never the check.", &found))
}
