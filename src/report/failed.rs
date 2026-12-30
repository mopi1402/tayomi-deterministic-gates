// The report of each failed gate, cut to the characters the agent may be sent.
use super::agent::{BROKEN_GATE, worded};
use crate::check::CheckedTurn;
use crate::js::{len16, regex, test, trim};
use crate::outcome::{Block, Outcome, failed, not_judged, under_folder};
use std::collections::HashMap;

const REPORT_CHARS: f64 = 4000.0;
// The share of a cut report kept from its start.
const HEAD_SHARE: f64 = 0.25;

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
    // How many times each counted line stands, and whether it was said: asked by its text, since a report of
    // thousands of lines read again for each of them holds the hook.
    let mut counted: HashMap<&str, (usize, bool)> = HashMap::new();
    for (key, _) in keyed.iter().zip(&lines).filter(|(key, line)| key.as_str() != **line) {
        counted.entry(key).or_default();
    }
    for line in &keyed {
        if let Some((times, _)) = counted.get_mut(line.as_str()) {
            *times += 1;
        }
    }
    let mut kept: Vec<String> = Vec::new();
    for line in &keyed {
        match counted.get_mut(line.as_str()) {
            None => kept.push(line.clone()),
            Some((_, true)) => {}
            Some((times, said)) => {
                *said = true;
                kept.push(if *times > 1 { format!("{line} (×{times})") } else { line.clone() });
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
