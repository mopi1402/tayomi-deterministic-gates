// A watch for the tests that takes no process, no folder and no time: the engine waits on it through the interface it
// waits on a kept watch through, and its clock moves only when the engine waits or the test says so.
//
// It follows the .ts files of the root of its repo, and watch.sync: each change opens a cycle, saying so twice as
// Angular does, that prints a FAIL line per file holding "broken", and a build failure with its errors after it for a
// file holding "syntax". It exits on a file holding "crash". A cycle reads again only the files whose date changed
// since it last read them, as a watch that builds incrementally does.
use deterministic_gates::watch::{Counted, Turned};
use std::collections::BTreeMap;

/// How the watch behaves, in milliseconds of its own clock.
#[derive(Clone)]
pub struct Habits {
    /// It looks for changes that seldom, as a watch slowed by a busy machine.
    pub poll_ms: f64,
    /// Its first cycle reads the files, then takes that long to end, and it looks for changes only once it has ended.
    pub first_ms: f64,
    /// It looks for changes only that long after its first cycle has ended.
    pub follow_ms: f64,
}

impl Default for Habits {
    fn default() -> Self {
        Habits { poll_ms: 300.0, first_ms: 0.0, follow_ms: 0.0 }
    }
}

type Texts = Vec<(String, String)>;

pub(super) enum Due {
    /// The end of the first cycle, on the files as the watch read them when it started.
    First(Texts),
    Follow,
    Poll,
    Report,
    /// Someone else gives a file its date again, that often and until then.
    Touch(String, f64, f64),
}

pub(super) struct Process {
    pub(super) id: u32,
    pub(super) counted: Counted,
    pub(super) cycle: String,
    seen: String,
    dates: BTreeMap<String, u64>,
    texts: BTreeMap<String, String>,
    pub(super) alive: bool,
}

pub(super) struct World {
    pub(super) habits: Habits,
    pub(super) patterns: (String, String),
    pub(super) now: f64,
    pub(super) stamp: u64,
    /// The files of the repo, each with its text and its date.
    pub(super) files: BTreeMap<String, (String, u64)>,
    pub(super) process: Option<Process>,
    pub(super) started: u32,
    pub(super) due: Vec<(f64, Due)>,
    pub(super) owed: Vec<(String, Vec<String>)>,
}

impl World {
    fn date_of(&self, file: &str) -> u64 {
        self.files.get(file).map_or(0, |(_, date)| *date)
    }

    fn sources(&self) -> Vec<String> {
        self.files.keys().filter(|file| file.ends_with(".ts") && !file.contains('/')).cloned().collect()
    }

    fn state(&self) -> String {
        let followed = self.sources().into_iter().chain(["watch.sync".to_string()]);
        followed.map(|file| format!("{file}:{}", self.date_of(&file))).collect::<Vec<_>>().join("|")
    }

    fn running(&mut self) -> &mut Process {
        self.process.as_mut().expect("a watch that was started")
    }

    fn read(&mut self) -> Texts {
        let sources = self.sources();
        let mut read = Vec::new();
        for file in sources {
            let date = self.date_of(&file);
            let text = self.files.get(&file).map_or("syntax".to_string(), |(text, _)| text.clone());
            let process = self.running();
            if process.dates.get(&file) != Some(&date) {
                process.dates.insert(file.clone(), date);
                process.texts.insert(file.clone(), text);
            }
            read.push((file.clone(), process.texts[&file].clone()));
        }
        read
    }

    fn print(&mut self, line: &str) {
        let process = self.running();
        if let Turned::Opened(cycle) = process.counted.read(line.to_string()) {
            process.cycle = cycle;
        }
    }

    fn report(&mut self, texts: Texts) {
        let holding = |word: &str| -> Vec<String> {
            texts.iter().filter(|(_, text)| text.contains(word)).map(|(file, _)| file.clone()).collect()
        };
        let syntax = holding("syntax");
        if !syntax.is_empty() {
            self.print("build failed");
            for file in syntax {
                self.print(&format!("error: {file}"));
            }
            return;
        }
        if let Some(file) = holding("crash").first() {
            self.print(&format!("crashing on {file}"));
            self.running().alive = false;
            self.due.retain(|(_, due)| matches!(due, Due::Touch(..)));
            return;
        }
        for file in holding("broken") {
            self.print(&format!("FAIL {file}"));
        }
        self.print("done");
    }

    pub(super) fn launch(&mut self) {
        self.started += 1;
        self.due.retain(|(_, due)| matches!(due, Due::Touch(..)));
        self.process = Some(Process {
            id: self.started,
            counted: Counted::new(&self.patterns.0, &self.patterns.1),
            cycle: String::new(),
            seen: self.state(),
            dates: BTreeMap::new(),
            texts: BTreeMap::new(),
            alive: true,
        });
        let first = self.read();
        self.due.push((self.now + self.habits.first_ms, Due::First(first)));
    }

    pub(super) fn touch(&mut self, file: &str) {
        self.stamp += 1;
        let stamp = self.stamp;
        if let Some((_, date)) = self.files.get_mut(file) {
            *date = stamp;
        }
    }

    fn run(&mut self, due: Due) {
        match due {
            Due::First(texts) => {
                self.report(texts);
                if self.running().alive {
                    self.due.push((self.now + self.habits.follow_ms, Due::Follow));
                }
            }
            Due::Follow => {
                let read: Vec<String> = self.running().dates.keys().cloned().collect();
                let dates: Vec<(String, u64)> =
                    read.into_iter().map(|file| (self.date_of(&file), file)).map(|(date, file)| (file, date)).collect();
                let seen = self.state();
                let process = self.running();
                process.dates.extend(dates);
                process.seen = seen;
                self.due.push((self.now + self.habits.poll_ms, Due::Poll));
            }
            Due::Poll => {
                let now = self.state();
                if now != self.running().seen {
                    self.running().seen = now;
                    self.print("rebuilding");
                    self.print("rebuilding");
                    self.due.push((self.now + 100.0, Due::Report));
                }
                self.due.push((self.now + self.habits.poll_ms, Due::Poll));
            }
            Due::Report => {
                let texts = self.read();
                self.report(texts);
            }
            Due::Touch(file, every, until) => {
                self.touch(&file);
                if self.now + every <= until {
                    self.due.push((self.now + every, Due::Touch(file, every, until)));
                }
            }
        }
    }

    pub(super) fn pass(&mut self, ms: f64) {
        let until = self.now + ms;
        loop {
            let soonest = self
                .due
                .iter()
                .enumerate()
                .filter(|(_, (at, _))| *at <= until)
                .min_by(|one, other| one.1.0.total_cmp(&other.1.0))
                .map(|(place, _)| place);
            let Some(place) = soonest else { break };
            let (at, due) = self.due.remove(place);
            self.now = at;
            self.run(due);
        }
        self.now = until;
    }
}
