// What a gate said of a turn, and how it reads under the folder of a project.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub name: String,
    pub ok: bool,
    pub ms: f64,
    pub output: String,
    pub report: Option<String>,
    /** Stopped for lack of time: neither green nor red, since nobody knows what it would have said. */
    pub timed_out: bool,
    /**
     * The gate did not report: its command is missing or broke, its watch stopped. It still fails the turn, but the
     * agent is told to repair it.
     */
    pub broken: bool,
    /** For a gate that runs in each project: the folders of the ones it failed in, the root of the repo left out. */
    pub projects: Vec<String>,
    /** For a gate that runs in each project: what each of the ones it failed in said, which its output holds too. */
    pub blocks: Option<Vec<Block>>,
    /** For such a gate that failed: the folders of the projects it ran out of time for, so did not judge. */
    pub unjudged: Vec<String>,
    /** A compared gate that ran with no report from the turn start to compare with: nothing judged what it said. */
    pub not_compared: bool,
}

/** What a gate said in one project, by the folder of the project: a dot for the root of the repo. */
#[derive(Clone, Debug)]
pub struct Block {
    pub dir: String,
    pub output: String,
}

/** A gate that judged the turn and found a problem, or that broke: the only kinds that send the agent back. */
pub fn failed(outcome: &Outcome) -> bool {
    !outcome.ok && !outcome.timed_out
}

pub(crate) const ROOT: &str = ".";

/** What a project said, under its folder: a tool prints its paths from where it runs. The root needs no telling. */
pub fn under_folder(block: &Block) -> String {
    if block.dir == ROOT {
        block.output.clone()
    } else {
        format!("in {}, paths relative to it:\n{}", block.dir, block.output)
    }
}

/** What a failed gate says last of the projects it ran out of time for. */
pub fn not_judged(dirs: &[String]) -> String {
    format!("out of time, so not judged: {}", dirs.join(", "))
}
