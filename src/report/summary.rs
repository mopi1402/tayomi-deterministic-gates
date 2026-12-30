// What the owner sees after a check: one line of totals, then each gate by how it ended.
use crate::check::CheckedTurn;
use crate::js::{round, to_fixed1};
use crate::outcome::{Outcome, failed};

const LABEL: &str = "● gates";
const SHOWN_PASSES: usize = 6;

const PASS: &str = "1;32";
const FAIL: &str = "1;31";
const LATE: &str = "1;33";
const WARN: &str = "1;38;5;208";
const DIM: &str = "2";
// The warning sign as text, never as the emoji some terminals draw without the variation selector.
const WARNING: &str = "\u{26A0}\u{FE0E}";

fn paint(tone: &str, text: &str) -> String {
    format!("\x1b[{tone}m{text}\x1b[0m")
}

pub fn duration(ms: f64) -> String {
    if ms < 1000.0 { format!("{} ms", round(ms)) } else { format!("{} s", to_fixed1(ms / 1000.0)) }
}

// The gate, with the projects it concerns when it runs in each: one line whatever their number.
fn named(outcome: &Outcome) -> String {
    if outcome.projects.is_empty() {
        outcome.name.clone()
    } else {
        format!("{} [{}]", outcome.name, outcome.projects.join(", "))
    }
}

fn gate_line(mark: &str, outcome: &Outcome) -> String {
    format!("{mark} {} {}", named(outcome), paint(DIM, &duration(outcome.ms)))
}

fn skipped_line(skipped: &[String]) -> String {
    let names: Vec<String> = skipped.iter().map(|name| format!("- {name}")).collect();
    paint(DIM, &format!("{}  · no matching file changed", names.join("  ")))
}

fn nothing_checked(turn: &CheckedTurn, after: &str) -> Vec<String> {
    if turn.changed.is_empty() {
        return vec![format!("{}{after}", paint(PASS, LABEL)), format!("{} no file changed", paint(PASS, "✓"))];
    }
    let files = if turn.changed.len() == 1 {
        "1 changed file".to_string()
    } else {
        format!("{} changed files", turn.changed.len())
    };
    let mut lines = vec![format!("{}  no gate looks at the {files}{after}", paint(PASS, LABEL))];
    if !turn.skipped.is_empty() {
        lines.push(skipped_line(&turn.skipped));
    }
    lines
}

// The gate in orange, then the reason the agent gave, under a star.
fn waived_lines(outcome: &Outcome, reason: &str) -> Vec<String> {
    vec![
        format!("{} {}", paint(WARN, &format!("{WARNING} {}", named(outcome))), paint(DIM, &duration(outcome.ms))),
        format!("  {} {reason}", paint(WARN, "*")),
    ]
}

// Every pass, as many to a line as the summary shows by default; or the slowest of them, with a count of the rest.
fn pass_lines(passed: &[&Outcome], show_all: bool) -> Vec<String> {
    let marked: Vec<String> = passed.iter().map(|outcome| gate_line(&paint(PASS, "✓"), outcome)).collect();
    if show_all {
        return marked.chunks(SHOWN_PASSES).map(|line| line.join("  ")).collect();
    }
    if marked.is_empty() {
        return Vec::new();
    }
    let mut shown: Vec<String> = marked.iter().take(SHOWN_PASSES).cloned().collect();
    if marked.len() > SHOWN_PASSES {
        shown.push(paint(DIM, &format!("... +{}", marked.len() - SHOWN_PASSES)));
    }
    vec![shown.join("  ")]
}

// A count of the totals, said only when there is something to count.
fn counted(count: usize, what: &str) -> String {
    if count == 0 { String::new() } else { format!(" · {count} {what}") }
}

fn result_lines(turn: &CheckedTurn, after: &str, waived: &[(String, String)]) -> Vec<String> {
    let slowest =
        |list: &mut Vec<&Outcome>| list.sort_by(|a, b| b.ms.partial_cmp(&a.ms).unwrap_or(std::cmp::Ordering::Equal));
    let reason_of =
        |name: &str| waived.iter().rev().find(|(known, _)| known == name).map(|(_, reason)| reason.as_str());
    let mut failing: Vec<&Outcome> = turn.outcomes.iter().filter(|outcome| failed(outcome)).collect();
    slowest(&mut failing);
    let red: Vec<&Outcome> = failing.iter().filter(|outcome| reason_of(&outcome.name).is_none()).copied().collect();
    let left: Vec<&Outcome> = failing.iter().filter(|outcome| reason_of(&outcome.name).is_some()).copied().collect();
    let mut late: Vec<&Outcome> = turn.outcomes.iter().filter(|outcome| outcome.timed_out).collect();
    slowest(&mut late);
    let mut passed: Vec<&Outcome> =
        turn.outcomes.iter().filter(|outcome| outcome.ok && !outcome.not_compared).collect();
    slowest(&mut passed);
    // A compared gate with nothing to compare with ran, and nothing judged it: neither green nor red.
    let apart: Vec<&Outcome> = turn.outcomes.iter().filter(|outcome| outcome.not_compared).collect();
    let counts = [
        counted(left.len(), "waived"),
        counted(late.len(), "out of time"),
        counted(apart.len(), "not compared"),
        counted(turn.skipped.len(), "skipped"),
    ]
    .concat();
    let tone = if !red.is_empty() {
        FAIL
    } else if !left.is_empty() {
        WARN
    } else if !late.is_empty() || !apart.is_empty() {
        LATE
    } else {
        PASS
    };
    let totals = format!("{}/{} gates green in {}", passed.len(), turn.outcomes.len(), duration(turn.ms));
    let mut lines = vec![format!("{}  {totals}{counts}{after}", paint(tone, LABEL))];
    lines.extend(red.iter().map(|outcome| gate_line(&paint(FAIL, "✗"), outcome)));
    lines.extend(left.iter().flat_map(|outcome| waived_lines(outcome, reason_of(&outcome.name).unwrap_or_default())));
    lines.extend(late.iter().map(|outcome| gate_line(&paint(LATE, "⏱"), outcome)));
    lines.extend(apart.iter().map(|outcome| gate_line(&paint(LATE, "○"), outcome)));
    lines.extend(pass_lines(&passed, turn.show_all_passes));
    if !turn.skipped.is_empty() {
        lines.push(skipped_line(&turn.skipped));
    }
    lines
}

/**
 * What the owner sees after every check, even when no gate ran, so a silent check never looks dead: one line of
 * totals, with how the stop ends, each failure, each gate the agent waived with its reason, the passes slowest
 * first, then the gates the turn did not concern.
 */
pub fn summary(turn: &CheckedTurn, ending: &str, waived: &[(String, String)]) -> String {
    let after = if ending.is_empty() { String::new() } else { format!(" · {ending}") };
    let mut lines =
        if turn.outcomes.is_empty() { nothing_checked(turn, &after) } else { result_lines(turn, &after, waived) };
    if let Some(note) = &turn.note {
        lines.push(paint(DIM, note));
    }
    lines.join("\n")
}

/** What the owner sees when the gates cannot run at all, such as with a gates file that does not parse. */
pub fn broken(reason: &str) -> String {
    format!("{}  could not run: {reason}", paint(FAIL, LABEL))
}

/** What the owner sees when the gates of the repo miss tools on this machine, as the agent is asked to install them. */
pub fn tools_missing(missing: &[String]) -> String {
    let gates =
        if missing.len() == 1 { "1 gate is off".to_string() } else { format!("{} gates are off", missing.len()) };
    let mut lines =
        vec![format!("{}  {gates}, a tool is missing: the agent is asked to install it", paint(FAIL, LABEL))];
    lines.extend(missing.iter().map(|tool| paint(DIM, &format!("- {tool}"))));
    lines.join("\n")
}
