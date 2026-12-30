// The lines a turn added to the output of a compared gate.
use crate::config::Gate;
use crate::js::{regex, test, trim};

/**
 * The lines of output a turn added, less the ignored ones. With a key, a line is told by the part the key matches. A
 * line of a new key is still an old one, each line of the turn start whose key went standing for one line only: first
 * when it says the same as such a line, that problem reported elsewhere, unless the group of the key named file names
 * a file the turn changed, where the agent may have written it; then when the first group of the key, its place, is
 * the one of such a line, that problem changed where it is.
 */
pub fn new_lines(
    before: &str,
    after: &str,
    ignore: Option<&str>,
    key: Option<&str>,
    changed: &[String],
) -> Vec<String> {
    let ignored = ignore.and_then(|pattern| regex(pattern).ok());
    let keyed = key.and_then(|pattern| regex(pattern).ok());
    let lines = |text: &str| -> Vec<String> {
        text.split('\n').map(trim).filter(|line| !line.is_empty()).map(str::to_string).collect()
    };
    let found = |line: &str| keyed.as_ref().and_then(|keyed| keyed.find(line));
    let key_of =
        |line: &str| found(line).map(|found| line[found.range()].to_string()).unwrap_or_else(|| line.to_string());
    let place_of = |line: &str| found(line).and_then(|found| found.group(1)).map(|place| line[place].to_string());
    let written = |line: &str| {
        let file = found(line).and_then(|found| found.named_group("file")).map(|file| line[file].to_string());
        changed.contains(&file.unwrap_or_default())
    };
    let rest_of = |line: &str| trim(&line.replacen(&key_of(line), "", 1)).to_string();
    let old = lines(before);
    let now = lines(after);
    let old_keys: Vec<String> = old.iter().map(|line| key_of(line)).collect();
    let now_keys: Vec<String> = now.iter().map(|line| key_of(line)).collect();
    let mut gone: Vec<String> = old.into_iter().filter(|line| !now_keys.contains(&key_of(line))).collect();
    let mut still_old = |same: &dyn Fn(&str) -> bool| -> bool {
        match gone.iter().position(|was| same(was)) {
            Some(at) => {
                gone.remove(at);
                true
            }
            None => false,
        }
    };
    let fresh: Vec<String> = now
        .into_iter()
        .filter(|line| {
            !old_keys.contains(&key_of(line)) && !ignored.as_ref().is_some_and(|ignored| test(ignored, line))
        })
        .collect();
    let elsewhere: Vec<String> = fresh
        .into_iter()
        .filter(|line| {
            let rest = rest_of(line);
            rest.is_empty() || written(line) || !still_old(&|was| rest_of(was) == rest)
        })
        .collect();
    elsewhere
        .into_iter()
        .filter(|line| match place_of(line) {
            None => true,
            Some(place) => !still_old(&|was| place_of(was).as_deref() == Some(place.as_str())),
        })
        .collect()
}

/** The file a line of a compared gate names, by the group of its key named file. */
fn file_of(gate: &Gate, line: &str) -> Option<String> {
    let found = regex(gate.line_key.as_deref()?).ok()?.find(line)?;
    found.named_group("file").map(|file| line[file].to_string())
}

/** Whether the lines of a compared gate name their file, so that they can be told from the ones of other files. */
pub fn names_files(gate: &Gate) -> bool {
    gate.line_key.as_deref().unwrap_or_default().contains("(?<file>")
}

/**
 * Judges the output of a compared gate that ran clean: it fails on the lines the turn added to the report of the turn
 * start. Without that report, nothing counts but the exit code. With a report of code HEAD has left since, elsewhere,
 * only the lines that name a file the turn changed count: the others came with the code HEAD moved to.
 */
pub fn added_lines(
    gate: &Gate,
    output: &str,
    baseline: Option<&str>,
    changed: &[String],
    elsewhere: bool,
) -> (bool, String) {
    let Some(baseline) = baseline else { return (true, String::new()) };
    let added: Vec<String> =
        new_lines(baseline, output, gate.ignore_lines.as_deref(), gate.line_key.as_deref(), changed)
            .into_iter()
            .filter(|line| !elsewhere || changed.contains(&file_of(gate, line).unwrap_or_default()))
            .collect();
    (added.is_empty(), added.join("\n"))
}
