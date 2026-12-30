// The engine of deterministic-gates, as one program with no runtime under it.
use deterministic_gates::snapshot::Cli;
use deterministic_gates::{check, config, engine, helpers, hook, js, report, watch};

use std::io::Read;

fn read_stdin() -> String {
    let mut bytes = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

fn usage() -> String {
    format!(
        "Usage: deterministic-gates check [--since <rev>] [--format json], or deterministic-gates hook <{}>",
        hook::HOOK_EVENTS.join("|")
    )
}

/** What the words after `check` ask for, or nothing when one of them is not known, comes twice or lacks its value. */
fn check_options(words: &[String]) -> Option<(bool, Option<String>)> {
    let (mut json, mut since) = (false, None);
    for pair in words.chunks(2) {
        let value = pair.get(1);
        if pair[0] == "--format" && value.is_some_and(|value| value == "json") && !json {
            json = true;
        } else if pair[0] == "--since" && value.is_some() && since.is_none() {
            since = value.cloned();
        } else {
            return None;
        }
    }
    Some((json, since))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or_default();
    let words = args.get(1..).unwrap_or_default();
    let event = words.first().map(String::as_str).unwrap_or_default();
    // Started for an agent by a link another version of the plugin left: the plugin in use answers, not this one.
    if matches!(command, "hook" | "display")
        && let Some(launcher) = engine::launcher_of_another_plugin()
    {
        use std::os::unix::process::CommandExt;
        let _ = std::process::Command::new("sh").arg(launcher).args(&args).exec();
    }
    let code = if command == "supervise" {
        watch::supervise(words)
    } else if let Some(code) =
        (command == "helper").then(|| helpers::run(event, words.get(1..).unwrap_or_default())).flatten()
    {
        code
    } else if command == "display" {
        if let Some(output) = hook::display_of(&read_stdin()) {
            println!("{output}");
        }
        0
    } else if command == "hook" && hook::HOOK_EVENTS.contains(&event) {
        match hook::handle_hook(&Cli, event, &read_stdin()) {
            Ok(output) => {
                if let Some(output) = output {
                    println!("{output}");
                }
                0
            }
            Err(error) => {
                eprintln!("{error}");
                1
            }
        }
    } else if let Some((json, since)) = (command == "check").then(|| check_options(words)).flatten() {
        // JSON is for a tool, such as a CI or a script, where the text is for the one who reads the terminal.
        match config::configured_root(&Cli, &js::cwd()) {
            None => {
                eprintln!("Not in a git repository, or no .gates.json in it.");
                2
            }
            Some(root) => match check::check_all(&Cli, &root, since.as_deref()) {
                Ok(all) => {
                    if json {
                        println!("{}", serde_json::to_string_pretty(&report::results(&all)).unwrap_or_default());
                    } else {
                        let mut said = vec![report::summary(&all, "", &[])];
                        said.extend(report::reports(&all, &all.outcomes));
                        println!("{}", said.join("\n\n"));
                    }
                    // A gate out of time judged nothing: a CI never passes on it.
                    if all.outcomes.iter().all(|outcome| outcome.ok) { 0 } else { 1 }
                }
                Err(error) => {
                    eprintln!("Could not run: {error}");
                    2
                }
            },
        }
    } else {
        eprintln!("{}", usage());
        2
    };
    std::process::exit(code);
}
