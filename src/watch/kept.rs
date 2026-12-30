// The watch the engine keeps for a gate of a repo: a process of its own, a folder outside the repo, the real clock.
use super::cycles::LAST_LINES;
use super::delays::sleep;
use super::folder::{cycles_of, folder_of, owe, owed_files, process_of, read_text, remove, state_of, touch};
use super::settle::{Look, Watched};
use super::start::{restart_on_frozen_change, start_watch};
use crate::config::{Gate, Watch};
use crate::js::{Res, exists, join, now_ms, trim_end};
use crate::run::cleaned;
use crate::snapshot::Git;
use std::time::SystemTime;

pub(super) struct Kept<'a> {
    git: &'a dyn Git,
    session: &'a str,
    root: &'a str,
    gate: &'a Gate,
    watch: &'a Watch,
    folder: String,
}

impl<'a> Kept<'a> {
    pub(super) fn new(git: &'a dyn Git, session: &'a str, root: &'a str, gate: &'a Gate, watch: &'a Watch) -> Kept<'a> {
        Kept { git, session, root, gate, watch, folder: folder_of(root, gate) }
    }
}

impl Watched for Kept<'_> {
    fn now_ms(&self) -> f64 {
        now_ms() as f64
    }

    fn wait(&self, ms: u64) {
        sleep(ms);
    }

    fn has(&self, file: &str) -> bool {
        exists(&join(&[self.root, file]))
    }

    fn touch(&self, files: &[String]) {
        let now = SystemTime::now();
        let times = std::fs::FileTimes::new().set_accessed(now).set_modified(now);
        for file in files {
            let _ = std::fs::File::open(join(&[self.root, file])).and_then(|file| file.set_times(times));
        }
    }

    fn look(&self) -> Look {
        Look { state: state_of(&self.folder), process: process_of(&self.folder), cycles: cycles_of(&self.folder) }
    }

    fn start(&self) -> Res<()> {
        start_watch(self.git, self.session, self.root, self.gate, self.watch)
    }

    fn restart_on_frozen_change(&self) -> Res<()> {
        restart_on_frozen_change(self.git, self.session, self.root, self.watch, &self.folder)
    }

    fn keep(&self) -> Res<()> {
        touch(&self.folder)
    }

    fn cycle(&self) -> String {
        cleaned(self.root, &read_text(&join(&[&self.folder, "cycle"])), self.root)
    }

    // Read once the watch is known stopped, so its last lines are in: the ones its supervisor kept, or what the
    // supervisor itself printed when it broke.
    fn last_lines(&self) -> String {
        let kept = read_text(&join(&[&self.folder, "last"]));
        let printed = if kept.is_empty() { read_text(&join(&[&self.folder, "output.log"])) } else { kept };
        let lines: Vec<&str> = trim_end(&printed).split('\n').collect();
        cleaned(self.root, &lines[lines.len().saturating_sub(LAST_LINES)..].join("\n"), self.root)
    }

    fn owed(&self) -> (Vec<String>, Vec<String>) {
        owed_files(&self.folder)
    }

    fn owe(&self, files: &[String]) -> Res<()> {
        owe(&self.folder, files)
    }

    fn paid(&self, lists: &[String]) {
        for list in lists {
            remove(list);
        }
    }
}
