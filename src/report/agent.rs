// What the agent is told when it is sent back, in the words of the engine or of the repo.
use super::failed::reports;
use crate::check::CheckedTurn;
use crate::config::Prompt;
use crate::outcome::Outcome;
use crate::waive::WAIVE_TAG;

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
pub(super) const BROKEN_GATE: &str = "This gate broke instead of reporting: repair what stops it from running (a missing dependency, a broken configuration, a file it cannot read), then fix what it reports.";

// What a session already told how to act reads at its next send-backs: what it has in its context is not said again.
fn brief() -> String {
    format!("Gates fail again: act as the first send-back of this session told you, or waive with {}", waive_syntax())
}

/** What the engine tells the agent, with the prompt of the repo after it, or in its place. */
pub(super) fn worded(own: &str, prompt: Option<&Prompt>, between: &str) -> String {
    match prompt {
        None => own.to_string(),
        Some(prompt) if prompt.replace => prompt.text.clone(),
        Some(prompt) => format!("{own}{between}{}", prompt.text),
    }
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
