use crate::js::{sha16, trim, unique};
use crate::outcome::{Outcome, failed};
use crate::turn_state::{SendBacks, Waiver};
use crate::waive::waive_lines;

/** A gate the agent's last message waives, with why. */
pub struct Said {
    pub gate: String,
    pub reason: String,
}

/** The gates the agent's last message waives, in order: a later line for the same gate wins. */
pub fn waives_of(message: &str) -> Vec<Said> {
    waive_lines()
        .find_iter(message)
        .map(|found| {
            let group = |at: usize| found.group(at).map(|range| &message[range]);
            let reason = (2..=4).find_map(group).unwrap_or_default();
            Said { gate: group(1).unwrap_or_default().to_string(), reason: trim(reason).to_string() }
        })
        .collect()
}

// Each run of digits said as one 0.
fn without_numbers(line: &str) -> String {
    let mut said = String::new();
    let mut in_number = false;
    for c in line.chars() {
        if c.is_ascii_digit() {
            if !in_number {
                said.push('0');
            }
            in_number = true;
        } else {
            said.push(c);
            in_number = false;
        }
    }
    said
}

/**
 * The fingerprint of a report, the same while the report says the same: numbers do not count, since an edit above a
 * problem moves its line, and a runner prints how long it took.
 */
pub fn fingerprint(report: &str) -> String {
    let said: Vec<String> =
        report.split('\n').map(|line| without_numbers(trim(line))).filter(|line| !line.is_empty()).collect();
    sha16(&said.join("\n"))
}

/** What a stop decides, and why, for the owner and the agent. */
pub struct Judged {
    pub send_back: bool,
    /** Send-backs of the turn, this one included. */
    pub count: f64,
    pub max: f64,
    /** The red gates not waived: the ones the agent is sent back for. */
    pub open: Vec<Outcome>,
    pub waived: Vec<(String, String)>,
    /** Gates waived before whose report changed since: the agent judges them again. */
    pub fallen: Vec<String>,
    /** Names a waive line gives that no gate of the turn has, and the names of the gates of the turn. */
    pub unknown: Vec<String>,
    pub gates: Vec<String>,
    pub state: SendBacks,
}

fn get<'a, Kept>(pairs: &'a [(String, Kept)], key: &str) -> Option<&'a Kept> {
    pairs.iter().find(|(known, _)| known == key).map(|(_, kept)| kept)
}

fn put<Kept>(pairs: &mut Vec<(String, Kept)>, key: &str, value: Kept) {
    match pairs.iter_mut().find(|(known, _)| known == key) {
        Some((_, kept)) => *kept = value,
        None => pairs.push((key.to_string(), value)),
    }
}

/**
 * Decides whether a stop sends the agent back: a red gate it did not waive does, until the turn reaches its cap. A
 * waiver binds to the report the agent saw, the one of the last check, or of this one when it waived before it was
 * sent back, and falls when the report changes. A waive line for a gate that is not red is let go.
 */
pub fn judge(outcomes: &[Outcome], said: &[Said], gates: Vec<String>, max: f64, before: Option<SendBacks>) -> Judged {
    let before = before.unwrap_or_default();
    let red: Vec<&Outcome> = outcomes.iter().filter(|outcome| failed(outcome)).collect();
    let mut reports: Vec<(String, String)> = Vec::new();
    for outcome in &red {
        put(&mut reports, &outcome.name, fingerprint(&outcome.output));
    }
    let mut declared = before.waivers.clone();
    for Said { gate, reason } in said {
        let report = get(&before.reports, gate).or_else(|| get(&reports, gate));
        if let (Some(report), Some(_)) = (report, get(&reports, gate)) {
            put(&mut declared, gate, Waiver { reason: reason.clone(), report: report.clone() });
        }
    }
    let waivers: Vec<(String, Waiver)> =
        declared.iter().filter(|(gate, waiver)| get(&reports, gate) == Some(&waiver.report)).cloned().collect();
    let open: Vec<Outcome> =
        red.iter().filter(|outcome| get(&waivers, &outcome.name).is_none()).map(|outcome| (*outcome).clone()).collect();
    let send_back = !open.is_empty() && before.count < max;
    let count = before.count + if send_back { 1.0 } else { 0.0 };
    Judged {
        send_back,
        count,
        max,
        open,
        waived: waivers.iter().map(|(name, waiver)| (name.clone(), waiver.reason.clone())).collect(),
        fallen: declared
            .iter()
            .map(|(gate, _)| gate.clone())
            .filter(|gate| get(&reports, gate).is_some() && get(&waivers, gate).is_none())
            .collect(),
        unknown: unique(said.iter().map(|said| said.gate.clone()).filter(|gate| !gates.contains(gate))),
        gates,
        state: SendBacks { count, waivers, reports },
    }
}
