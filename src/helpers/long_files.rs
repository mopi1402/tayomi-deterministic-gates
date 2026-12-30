// The length of the files of the turn, compared with the tree the turn started from. A long file is a sign, not a
// proof: it often holds several jobs, and nothing else here can tell. Only the turn is judged: a file it created too
// long, and one it made longer while too long. An old long file the turn edits without adding to it is left.

use super::told;
use crate::js::{Res, resolve};
use crate::snapshot::{Cli, Git, removed_since};

/** The limit without --max: the one ESLint users most often give max-lines. */
const DEFAULT_MAX: usize = 300;

/** A file the turn left: its lines now, and the ones it had as the turn started, if it was there. */
pub struct Length {
    pub file: String,
    pub was: Option<usize>,
    pub now: usize,
}

/** The lines of a text, empty ones and comments included: a count anyone can check with an editor. */
pub fn line_count(text: &str) -> usize {
    text.split_inclusive('\n').count()
}

/** The limit and the files, from the arguments after the turn: `--max <n>` stands anywhere among the files. */
pub fn options_of(args: &[String]) -> Res<(usize, Vec<String>)> {
    let Some(at) = args.iter().position(|word| word == "--max") else { return Ok((DEFAULT_MAX, args.to_vec())) };
    let max = args.get(at + 1).and_then(|word| word.parse::<usize>().ok()).filter(|max| *max > 0);
    let max = max.ok_or("--max takes a number of lines.")?;
    Ok((max, args.iter().take(at).chain(args.iter().skip(at + 2)).cloned().collect()))
}

/**
 * The files the turn left above the limit and longer than before, one per line. A file the turn created is compared
 * with the longest file it removed: a long file moved, or split into shorter ones, is no longer than the one it came
 * from.
 */
pub fn too_long(lengths: &[Length], longest_removed: usize, max: usize) -> Vec<String> {
    let told = |Length { file, was, now }: &Length| {
        let before = was.map(|was| format!("{was} before, ")).unwrap_or_default();
        format!("{file}: {now} lines, {before}{max} allowed")
    };
    lengths.iter().filter(|length| length.now > max.max(length.was.unwrap_or(longest_removed))).map(told).collect()
}

pub(super) fn long_files_in(root: &str, turn: &str, args: &[String]) -> Res<i32> {
    let (max, files) = options_of(args)?;
    let lengths_at = |names: &[String]| -> Res<Vec<Option<usize>>> {
        Ok(Cli.files_as(root, turn, names)?.iter().map(|text| text.as_deref().map(line_count)).collect())
    };
    let longest_removed = lengths_at(&removed_since(root, turn)?)?.into_iter().flatten().max().unwrap_or(0);
    let mut lengths = Vec::new();
    for (file, was) in files.iter().zip(lengths_at(&files)?) {
        // A file the turn removed is no longer one to judge.
        let Ok(bytes) = std::fs::read(resolve(&[root, file])) else { continue };
        lengths.push(Length { file: file.clone(), was, now: line_count(&String::from_utf8_lossy(&bytes)) });
    }
    let own = "Files the turn made too long: a long file holds several jobs, give each a file of its own.";
    Ok(told(own, &too_long(&lengths, longest_removed, max)))
}
