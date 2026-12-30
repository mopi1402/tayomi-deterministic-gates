// The simulated watch as the engine waits on it, and as a test drives it.
use super::world::{Due, Habits, World};
use deterministic_gates::config::Gate;
use deterministic_gates::js::Res;
use deterministic_gates::watch::{Cycles, Look, State, Watched};
use std::cell::RefCell;
use std::collections::BTreeMap;

pub struct Sim {
    world: RefCell<World>,
}

impl Sim {
    /// The watch of the gate, not started yet, in a repo that holds watch.sync alone.
    pub fn of(gate: &Gate, habits: Habits) -> Sim {
        let watch = gate.watch.as_ref().expect("a gate that keeps a watch");
        let sim = Sim {
            world: RefCell::new(World {
                habits,
                patterns: (watch.cycle_start.clone(), watch.cycle_end.clone()),
                now: 1_000_000.0,
                stamp: 0,
                files: BTreeMap::new(),
                process: None,
                started: 0,
                due: Vec::new(),
                owed: Vec::new(),
            }),
        };
        sim.write("watch.sync", "");
        sim
    }

    pub fn write(&self, file: &str, text: &str) {
        let mut world = self.world.borrow_mut();
        world.stamp += 1;
        let stamp = world.stamp;
        world.files.insert(file.to_string(), (text.to_string(), stamp));
    }

    /// Lets that much time pass, with nobody waiting on the watch.
    pub fn pass(&self, ms: u64) {
        self.world.borrow_mut().pass(ms as f64);
    }

    /// Someone else gives the file its date again, that often, for that long from now.
    pub fn keeps_touching(&self, file: &str, every_ms: f64, for_ms: f64) {
        let mut world = self.world.borrow_mut();
        let (first, until) = (world.now + every_ms, world.now + for_ms);
        world.due.push((first, Due::Touch(file.to_string(), every_ms, until)));
    }

    /// The watch as the hook of a prompt starts it.
    pub fn prompt(&self) {
        self.start().expect("the watch starts");
    }

    /// The files the watch owes a cycle for.
    pub fn owes(&self) -> Vec<String> {
        self.owed().1
    }

    /// How many times the watch was started.
    pub fn started(&self) -> u32 {
        self.world.borrow().started
    }
}

impl Watched for Sim {
    fn now_ms(&self) -> f64 {
        self.world.borrow().now
    }

    fn wait(&self, ms: u64) {
        self.pass(ms);
    }

    fn has(&self, file: &str) -> bool {
        self.world.borrow().files.contains_key(file)
    }

    fn touch(&self, files: &[String]) {
        let mut world = self.world.borrow_mut();
        for file in files {
            world.touch(file);
        }
    }

    fn look(&self) -> Look {
        let world = self.world.borrow();
        let Some(process) = &world.process else {
            return Look { state: State::Absent, process: None, cycles: Cycles { opened: 0.0, open: true } };
        };
        Look {
            state: if process.alive { State::Running } else { State::Stopped },
            process: Some(process.id.to_string()),
            cycles: Cycles { opened: process.counted.opened as f64, open: process.counted.open },
        }
    }

    fn start(&self) -> Res<()> {
        let mut world = self.world.borrow_mut();
        if !world.process.as_ref().is_some_and(|process| process.alive) {
            world.launch();
        }
        Ok(())
    }

    fn restart_on_frozen_change(&self) -> Res<()> {
        Ok(())
    }

    fn keep(&self) -> Res<()> {
        Ok(())
    }

    fn cycle(&self) -> String {
        self.world.borrow().process.as_ref().map(|process| process.cycle.clone()).unwrap_or_default()
    }

    fn last_lines(&self) -> String {
        self.world.borrow().process.as_ref().map(|process| process.counted.last.join("\n")).unwrap_or_default()
    }

    fn owed(&self) -> (Vec<String>, Vec<String>) {
        let world = self.world.borrow();
        let lists = world.owed.iter().map(|(list, _)| list.clone()).collect();
        (lists, world.owed.iter().flat_map(|(_, files)| files.clone()).collect())
    }

    fn owe(&self, files: &[String]) -> Res<()> {
        let mut world = self.world.borrow_mut();
        let list = format!("list-{}", world.owed.len() + world.started as usize + world.stamp as usize);
        world.owed.push((list, files.to_vec()));
        Ok(())
    }

    fn paid(&self, lists: &[String]) {
        self.world.borrow_mut().owed.retain(|(list, _)| !lists.contains(list));
    }
}
