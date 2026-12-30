// Counts the cycles of a watch in the lines it prints, and keeps the lines of each.
use crate::js::{regex, test};

// What a watch that stopped leaves the agent: enough to see the error, not the whole history of the session.
pub(super) const LAST_LINES: usize = 20;

/** The cycles counted in the lines of a watch read so far. */
pub struct Counted {
    opens: regress::Regex,
    closes: regress::Regex,
    /** How many cycles the watch opened, the one its start opens left out. */
    pub opened: u64,
    /** Whether the last cycle is still open. */
    pub open: bool,
    /** The lines of the cycle in progress, less the ones that say it opened, which tell the agent nothing. */
    lines: Vec<String>,
    /** What a watch that stopped leaves the agent. */
    pub last: Vec<String>,
}

/** What a line changed of the cycles: nothing, the cycle it closed, or the one it opened, with the lines of the one before. */
pub enum Turned {
    Nothing,
    Closed,
    Opened(String),
}

impl Counted {
    /** With the patterns of the lines that open and close a cycle: one that is no pattern matches no line. */
    pub fn new(opens: &str, closes: &str) -> Counted {
        let pattern = |text: &str| regex(text).unwrap_or_else(|_| regex("(?!)").expect("a pattern"));
        Counted {
            opens: pattern(opens),
            closes: pattern(closes),
            opened: 0,
            open: true,
            lines: Vec::new(),
            last: Vec::new(),
        }
    }

    // The start of the watch opens the first cycle, and lines after the one that closes a cycle still belong to it. A
    // line that opens a cycle while one is open belongs to that one: Angular says it rebuilds as it starts to, and
    // again once it has, and counting both would end a cycle before its first line.
    pub fn read(&mut self, line: String) -> Turned {
        self.last.push(line.clone());
        if self.last.len() > LAST_LINES {
            self.last.remove(0);
        }
        let opens = test(&self.opens, &line);
        let mut turned = Turned::Nothing;
        if test(&self.closes, &line) {
            if self.open {
                self.open = false;
                turned = Turned::Closed;
            }
        } else if !self.open && opens {
            // Nothing is printed in a cycle any more once the next one has opened: its lines are whole.
            turned = Turned::Opened(self.lines.join("\n"));
            self.lines.clear();
            self.opened += 1;
            self.open = true;
        }
        if !opens {
            self.lines.push(line);
        }
        turned
    }
}
