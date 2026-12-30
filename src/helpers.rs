// The helpers of the engine a repo with no Node needs: the gates of the catalog name them as scripts under {engine}/,
// and the engine runs them itself, as this program.
use crate::js::{Res, regex, trim};
use crate::snapshot::{Cli, Git};
use std::collections::HashMap;

/** Set for a gate whose prompt the repo replaces: its command leaves out the line it would tell the agent itself. */
pub(crate) const PROMPT_REPLACED: &str = "GATES_PROMPT_REPLACED";

/** The report of an engine helper: its own line for the agent, unless the repo says another instead, then its list. */
pub fn headed(own: &str, lines: &[&str], replaced: bool) -> String {
    let own = if replaced { None } else { Some(own) };
    own.into_iter().chain(lines.iter().copied()).collect::<Vec<_>>().join("\n")
}

/** Whether the repo replaces the prompt of the gate that runs, as the environment of its command says. */
pub fn prompt_replaced() -> bool {
    std::env::var(PROMPT_REPLACED).is_ok_and(|said| !said.is_empty())
}

/**
 * The script of the catalog that this program runs itself, by the path the gates name under the engine, with the name
 * it runs as. No file is at that path: it is the name the gates files already hold.
 */
pub const BUILT_IN: [(&str, &str); 1] = [("helpers/new-suppressions.ts", "new-suppressions")];

// The cheapest green is to silence the rule. This prints the rule suppressions the turn added to the changed files,
// one per line, compared with the file as the turn started: the ones already there are the owner's business.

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

fn new_suppressions_in(root: &str, turn: &str, files: &[String]) -> Res<i32> {
    let before = Cli.files_as(root, turn, files)?;
    let mut found = Vec::new();
    for (file, before) in files.iter().zip(before) {
        let bytes = std::fs::read(crate::js::resolve(&[root, file])).map_err(|error| format!("{file}: {error}"))?;
        for Suppression { line, text } in new_suppressions(before.as_deref(), &String::from_utf8_lossy(&bytes)) {
            found.push(format!("{file}:{line}: {text}"));
        }
    }
    if found.is_empty() {
        return Ok(0);
    }
    let lines: Vec<&str> = found.iter().map(String::as_str).collect();
    println!("{}", headed("New rule suppressions: fix the code, never the check.", &lines, prompt_replaced()));
    Ok(1)
}

/** Runs a helper by its name, in the folder the gate runs in, and gives its exit code: nothing for a name not known. */
pub fn run(name: &str, words: &[String]) -> Option<i32> {
    if name != "new-suppressions" {
        return None;
    }
    let turn = words.first().map(String::as_str).unwrap_or("HEAD");
    Some(new_suppressions_in(&crate::js::cwd(), turn, words.get(1..).unwrap_or_default()).unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }))
}
