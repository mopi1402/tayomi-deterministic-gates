// The helpers of the engine a repo with no Node needs: the gates of the catalog name them as scripts under {engine}/,
// and the engine runs them itself, as this program.
mod long_files;
mod suppressions;

pub use long_files::{Length, line_count, options_of, too_long};
pub use suppressions::{Held, Suppression, held_by, new_past, new_suppressions};

use crate::js::Res;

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

// Prints what a helper found under its own line, and gives its exit code: nothing found prints nothing and passes.
fn told(own: &str, found: &[String]) -> i32 {
    if found.is_empty() {
        return 0;
    }
    let lines: Vec<&str> = found.iter().map(String::as_str).collect();
    println!("{}", headed(own, &lines, prompt_replaced()));
    1
}

/**
 * The scripts of the catalog that this program runs itself, by the path the gates name under the engine, with the name
 * each runs as. No file is at these paths: they are the names the gates files already hold.
 */
pub const BUILT_IN: [(&str, &str); 2] =
    [("helpers/new-suppressions.ts", "new-suppressions"), ("helpers/long-files.ts", "long-files")];

/** Runs a helper by its name, in the folder the gate runs in, and gives its exit code: nothing for a name not known. */
pub fn run(name: &str, words: &[String]) -> Option<i32> {
    let helper: fn(&str, &str, &[String]) -> Res<i32> = match name {
        "new-suppressions" => suppressions::new_suppressions_in,
        "long-files" => long_files::long_files_in,
        _ => return None,
    };
    let turn = words.first().map(String::as_str).unwrap_or("HEAD");
    Some(helper(&crate::js::cwd(), turn, words.get(1..).unwrap_or_default()).unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }))
}
