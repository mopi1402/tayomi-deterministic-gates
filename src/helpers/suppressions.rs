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
pub struct Held(HashMap<String, usize>);

// A suppression from where it starts to the end of its line, without the code before it: a change of that code does
// not make it new.
fn suppression_of(pattern: &regress::Regex, line: &str) -> Option<String> {
    pattern.find(line).map(|found| trim(&line[found.start()..]).to_string())
}

/** The suppressions of these texts, as the turn started. */
pub fn held_by(texts: &[&str]) -> Held {
    let mut held = HashMap::new();
    let Ok(pattern) = regex(SUPPRESSIONS) else { return Held(held) };
    for line in texts.iter().flat_map(|text| text.split('\n')) {
        if let Some(suppression) = suppression_of(&pattern, line) {
            *held.entry(suppression).or_default() += 1;
        }
    }
    Held(held)
}

/**
 * The suppressions the text holds past the ones held as the turn started. Each one held stands for one of now that
 * says the same, and is spent by it: a second one beside it is new, in this text or in the next one given.
 */
pub fn new_past(held: &mut Held, after: &str) -> Vec<Suppression> {
    let Ok(pattern) = regex(SUPPRESSIONS) else { return Vec::new() };
    let mut found = Vec::new();
    for (index, text) in after.split('\n').enumerate() {
        let Some(suppression) = suppression_of(&pattern, text) else { continue };
        match held.0.get_mut(&suppression) {
            Some(left) if *left > 0 => *left -= 1,
            _ => found.push(Suppression { line: index + 1, text: trim(text).to_string() }),
        }
    }
    found
}

/** The suppressions the file holds now and did not hold as the turn started. */
pub fn new_suppressions(before: Option<&str>, after: &str) -> Vec<Suppression> {
    new_past(&mut held_by(&[before.unwrap_or_default()]), after)
}

/**
 * A file the turn created is compared with the files it removed, all of them at once: a file moved, or split into
 * several, holds no more than the ones it came from did.
 */
pub(super) fn new_suppressions_in(root: &str, turn: &str, files: &[String]) -> Res<i32> {
    let before = Cli.files_as(root, turn, files)?;
    let removed = Cli.files_as(root, turn, &removed_since(root, turn)?)?;
    let mut held_by_removed = held_by(&removed.iter().flatten().map(String::as_str).collect::<Vec<_>>());
    let mut found = Vec::new();
    for (file, before) in files.iter().zip(before) {
        let bytes = std::fs::read(crate::js::resolve(&[root, file])).map_err(|error| format!("{file}: {error}"))?;
        let after = String::from_utf8_lossy(&bytes);
        let new = match before {
            Some(before) => new_suppressions(Some(&before), &after),
            None => new_past(&mut held_by_removed, &after),
        };
        for Suppression { line, text } in new {
            found.push(format!("{file}:{line}: {text}"));
        }
    }
    Ok(told("New rule suppressions: fix the code, never the check.", &found))
}
