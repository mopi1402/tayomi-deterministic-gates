use crate::check::CheckedTurn;
use crate::config::Prompt;
use crate::js::{len16, regex, round, test, to_fixed1, trim};
use crate::run::{Block, Outcome, failed, not_judged, under_folder};
use crate::waive::WAIVE_TAG;
use serde_json::{Value, json};

const LABEL: &str = "● gates";
const SHOWN_PASSES: usize = 6;
const REPORT_CHARS: f64 = 4000.0;
// The share of a cut report kept from its start.
const HEAD_SHARE: f64 = 0.25;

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

/**
 * Keeps the start and the end of a long report, in the characters given: tools put the problem at one or the other.
 * Each cut moves to the end of a line when that keeps at least half of its side, so a list keeps whole entries, and
 * stays inside a line longer than that, which would otherwise go whole.
 */
pub fn excerpt(report: &str, max: f64) -> String {
    let units: Vec<u16> = report.encode_utf16().collect();
    let length = units.len() as i64;
    if length as f64 <= max {
        return report.to_string();
    }
    let max = max as i64;
    let line_break = '\n' as u16;
    let slice = |from: i64, to: i64| -> String {
        let (from, to) = (from.clamp(0, length), to.clamp(0, length));
        if from >= to { String::new() } else { String::from_utf16_lossy(&units[from as usize..to as usize]) }
    };
    let head = (max as f64 * HEAD_SHARE).floor() as i64;
    let tail = max - head;
    let before = (0..=(head - 1).clamp(0, length - 1)).rev().find(|at| units[*at as usize] == line_break).unwrap_or(-1);
    let from = (length - tail).clamp(0, length);
    let after = (from..length).find(|at| units[*at as usize] == line_break).unwrap_or(-1);
    let whole_head = before as f64 >= head as f64 / 2.0;
    let whole_tail = after != -1 && (after - (length - tail)) as f64 <= tail as f64 / 2.0;
    let end = if whole_head { before } else { head };
    let start = if whole_tail { after + 1 } else { length - tail };
    let cut = if whole_head && whole_tail {
        format!("{} lines", slice(end + 1, start - 1).split('\n').count())
    } else {
        format!("{} characters", start - end)
    };
    format!("{}\n[... {cut} cut ...]\n{}", slice(0, end), slice(start, length))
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
    let mut passed: Vec<&Outcome> = turn.outcomes.iter().filter(|outcome| outcome.ok).collect();
    slowest(&mut passed);
    let left_out = if left.is_empty() { String::new() } else { format!(" · {} waived", left.len()) };
    let out_of_time = if late.is_empty() { String::new() } else { format!(" · {} out of time", late.len()) };
    let not_run = if turn.skipped.is_empty() { String::new() } else { format!(" · {} skipped", turn.skipped.len()) };
    let tone = if !red.is_empty() {
        FAIL
    } else if !left.is_empty() {
        WARN
    } else if !late.is_empty() {
        LATE
    } else {
        PASS
    };
    let totals = format!("{}/{} gates green in {}", passed.len(), turn.outcomes.len(), duration(turn.ms));
    let mut lines = vec![format!("{}  {totals}{left_out}{out_of_time}{not_run}{after}", paint(tone, LABEL))];
    lines.extend(red.iter().map(|outcome| gate_line(&paint(FAIL, "✗"), outcome)));
    lines.extend(left.iter().flat_map(|outcome| waived_lines(outcome, reason_of(&outcome.name).unwrap_or_default())));
    lines.extend(late.iter().map(|outcome| gate_line(&paint(LATE, "⏱"), outcome)));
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

// The cheapest green is to silence the rule, and nothing in the engine judges a report. So the agent is told the one
// way out that is not a cheat: waive the gate, with a reason the owner reads and judges.
const SEND_BACK: &str = "Gates fail on what this turn changed. Fix every problem before you hand back.\n\nFix the code, never the check: a silenced rule (noqa, eslint-disable, nolint), a weakened gate or an edited .gates.json does not pass this turn. If you can fix a problem, fix it. Leave a gate red only when it cannot be fixed (the report is wrong, or fixing it would loop until the last send-back), when fixing it goes against what the owner asked, or when the owner has to settle a question first.";

fn waive_syntax() -> String {
    format!("[{WAIVE_TAG}:<gate>]: waive \"<reason>\"")
}

// Said whatever the repo says in place of the rest: without it, an agent could only loop on a gate it cannot fix.
fn waive() -> String {
    format!(
        "To leave a gate red, waive it in your final message, after a blank line, one line per gate, its reason in one line:\n{}",
        waive_syntax()
    )
}

// A gate that broke found no problem to fix: the agent looks for what stops it from running, in the code or around it.
const BROKEN_GATE: &str = "This gate broke instead of reporting: repair what stops it from running (a missing dependency, a broken configuration, a file it cannot read), then fix what it reports.";

// What a session already told how to act reads at its next send-backs: what it has in its context is not said again.
fn brief() -> String {
    format!("Gates fail again: act as the first send-back of this session told you, or waive with {}", waive_syntax())
}

/** What the engine tells the agent, with the prompt of the repo after it, or in its place. */
fn worded(own: &str, prompt: Option<&Prompt>, between: &str) -> String {
    match prompt {
        None => own.to_string(),
        Some(prompt) if prompt.replace => prompt.text.clone(),
        Some(prompt) => format!("{own}{between}{}", prompt.text),
    }
}

// The report less the lines the gate omits, or whole when it would omit them all: a red gate always says something.
fn sent(report: &str, omit_lines: Option<&str>) -> String {
    let Some(omitted) = omit_lines.and_then(|pattern| regex(pattern).ok()) else { return report.to_string() };
    let kept: Vec<&str> = report.split('\n').filter(|line| !test(&omitted, line)).collect();
    if kept.iter().any(|line| !trim(line).is_empty()) { kept.join("\n") } else { report.to_string() }
}

// A helper of the engine counts apart the errors of one source line, with `(2)` after the source it quotes and before
// the tab that ends their key, so that one more of them is new. The agent reads each of them once, with how many
// times it stands. A line of another tool is left as it is.
const COUNTED_APART: &str = r"` \(\d+\)\t";

fn said_once(report: &str) -> String {
    let Ok(counted_apart) = regex(COUNTED_APART) else { return report.to_string() };
    if !test(&counted_apart, report) {
        return report.to_string();
    }
    let lines: Vec<&str> = report.split('\n').collect();
    let keyed: Vec<String> = lines
        .iter()
        .map(|line| match counted_apart.find(line) {
            Some(found) => format!("{}`\t{}", &line[..found.start()], &line[found.end()..]),
            None => (*line).to_string(),
        })
        .collect();
    let counted: Vec<&String> =
        keyed.iter().zip(&lines).filter(|(key, line)| key.as_str() != **line).map(|(key, _)| key).collect();
    let times = |line: &String| -> Option<usize> {
        counted.contains(&line).then(|| keyed.iter().filter(|other| *other == line).count())
    };
    let mut said: Vec<&String> = Vec::new();
    let mut kept: Vec<String> = Vec::new();
    for line in &keyed {
        match times(line) {
            None => kept.push(line.clone()),
            Some(count) => {
                if said.contains(&line) {
                    continue;
                }
                said.push(line);
                kept.push(if count > 1 { format!("{line} (×{count})") } else { line.clone() });
            }
        }
    }
    kept.join("\n")
}

// The characters each report gets of a total: what it needs when all fit, else the short ones whole and the rest of
// the total in equal shares for the long ones.
fn shares(needs: &[f64], total: f64) -> Vec<f64> {
    let mut given = needs.to_vec();
    let mut left = total;
    let mut shortest_first: Vec<usize> = (0..needs.len()).collect();
    shortest_first.sort_by(|a, b| needs[*a].partial_cmp(&needs[*b]).unwrap_or(std::cmp::Ordering::Equal));
    for (done, at) in shortest_first.into_iter().enumerate() {
        given[at] = needs[at].min((left / (needs.len() - done) as f64).floor());
        left -= given[at];
    }
    given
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

/** What the agent is told when the gates of the repo miss tools: install them, or the gates that need them stay off. */
pub fn tools_to_install(missing: &[String], prompt: Option<&Prompt>) -> String {
    let install = "Install these tools first. If they cannot be installed, or the developer refuses, say so and go on with the\nprompt: the gates that need them stay off until they are installed, and every other gate still runs.";
    let mut lines = vec!["Some gates of this repo cannot run on this machine, for a missing tool:".to_string()];
    lines.extend(missing.iter().map(|tool| format!("- {tool}")));
    lines.push(worded(install, prompt, "\n"));
    lines.join("\n")
}

/**
 * The report of each failed gate, under its name, how to act on one the turn broke, and the prompt of the repo for it:
 * less the lines the gate omits, each line a helper counts apart said once, in the characters it has, and in its share
 * of a total when the reports have one. A gate that failed in several projects shares its characters between their
 * blocks the same way, each under its folder, then names the projects it ran out of time for.
 */
pub fn reports(turn: &CheckedTurn, outcomes: &[Outcome]) -> Vec<String> {
    let wording = &turn.wording;
    let all: Vec<&Outcome> = outcomes.iter().filter(|outcome| failed(outcome)).collect();
    struct Red {
        name: String,
        told: Vec<String>,
        said: Vec<Block>,
        needs: f64,
    }
    let red: Vec<Red> = all
        .iter()
        .map(|outcome| {
            let gate = wording.gates.iter().find(|known| known.name == outcome.name);
            let whole = vec![Block { dir: ".".into(), output: outcome.output.clone() }];
            let said: Vec<Block> = outcome
                .blocks
                .as_ref()
                .unwrap_or(&whole)
                .iter()
                .map(|block| Block {
                    dir: block.dir.clone(),
                    output: said_once(&sent(&block.output, gate.and_then(|gate| gate.omit_lines.as_deref()))),
                })
                .collect();
            let mut told = Vec::new();
            if outcome.broken {
                told.push(worded(BROKEN_GATE, wording.prompts.broken_gate.as_ref(), "\n"));
            }
            if let Some(prompt) = gate.and_then(|gate| gate.prompt.as_ref()) {
                told.push(prompt.text.clone());
            }
            let length: usize = said.iter().map(|block| len16(&block.output)).sum();
            let most = gate.and_then(|gate| gate.max_report_chars).unwrap_or(REPORT_CHARS);
            Red { name: outcome.name.clone(), told, said, needs: (length as f64).min(most) }
        })
        .collect();
    let needs: Vec<f64> = red.iter().map(|red| red.needs).collect();
    let given = shares(&needs, wording.max_total_report_chars);
    red.iter()
        .enumerate()
        .map(|(at, red)| {
            let lengths: Vec<f64> = red.said.iter().map(|block| len16(&block.output) as f64).collect();
            let each = shares(&lengths, given[at]);
            let mut report: Vec<String> = red
                .said
                .iter()
                .enumerate()
                .map(|(of, block)| {
                    under_folder(&Block { dir: block.dir.clone(), output: excerpt(&block.output, each[of]) })
                })
                .collect();
            if !all[at].unjudged.is_empty() {
                report.push(not_judged(&all[at].unjudged));
            }
            let mut lines = vec![format!("## {}", red.name)];
            lines.extend(red.told.iter().cloned());
            lines.push(report.join("\n\n"));
            lines.join("\n")
        })
        .collect()
}

/**
 * What the agent gets when it is sent back: how to act on a failure, in the words of the engine or of the repo, how
 * to waive a gate, or one line for both once the session was told, what the stop has to tell it, the note of the
 * check, each failed report.
 */
pub fn failures(turn: &CheckedTurn, open: &[Outcome], told: &[String], brief_only: bool) -> String {
    let mut said = if brief_only {
        vec![brief()]
    } else {
        vec![worded(SEND_BACK, turn.wording.prompts.send_back.as_ref(), "\n\n"), waive()]
    };
    said.extend(told.iter().cloned());
    said.extend(turn.note.clone());
    said.extend(reports(turn, open));
    said.join("\n\n")
}

fn gate_result(outcome: &Outcome) -> Value {
    let (name, duration_ms) = (&outcome.name, round(outcome.ms));
    if outcome.ok {
        return json!({ "name": name, "status": "passed", "durationMs": duration_ms });
    }
    if outcome.timed_out {
        return json!({ "name": name, "status": "timed-out", "durationMs": duration_ms });
    }
    let status = if outcome.broken { "broken" } else { "failed" };
    json!({ "name": name, "status": status, "durationMs": duration_ms, "report": outcome.output })
}

/**
 * A check for a tool to read, such as a CI or a script, where the summary is for its owner and the send-back for the
 * agent: whether it passed, which a gate out of time keeps it from, each gate with its status and its whole report,
 * and the notes of the check.
 */
pub fn results(turn: &CheckedTurn) -> Value {
    let mut gates: Vec<Value> = turn.outcomes.iter().map(gate_result).collect();
    gates.extend(turn.skipped.iter().map(|name| json!({ "name": name, "status": "skipped" })));
    gates.extend(turn.not_judged.iter().map(|name| json!({ "name": name, "status": "not-judged" })));
    let notes: Vec<&str> = turn.note.as_deref().map(|note| note.split('\n').collect()).unwrap_or_default();
    json!({
        "ok": turn.outcomes.iter().all(|outcome| outcome.ok),
        "durationMs": round(turn.ms),
        "gates": gates,
        "notes": notes,
    })
}
