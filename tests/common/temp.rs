// A temporary folder of its own for each test program, removed as the program ends. The engine keeps the state of a
// session, the reports of a repo and the folder of a watch in the temporary folder of the machine, and a test makes
// up a session and a repo of its own: without this, every run of the suite left hundreds of files there for good.

use super::{Agent, tmpdir};
use std::sync::OnceLock;

static OWN: OnceLock<String> = OnceLock::new();

/// Run before the tests start, while the program has one thread: the environment is not to be set once it has more.
extern "C" fn enter() {
    let system = deterministic_gates::js::tmpdir();
    let own = format!("{system}/gates-tests-{}", std::process::id());
    if std::fs::create_dir_all(&own).is_err() {
        return;
    }
    let _ = OWN.set(own.clone());
    unsafe {
        std::env::set_var("TMPDIR", &own);
        libc::atexit(leave);
    }
}

extern "C" fn leave() {
    if let Some(own) = OWN.get() {
        let _ = std::fs::remove_dir_all(own);
    }
}

// The list of functions the system runs before `main`, which Rust has no word for: named as each system names it.
#[used]
#[cfg_attr(target_os = "macos", unsafe(link_section = "__DATA,__mod_init_func"))]
#[cfg_attr(target_os = "linux", unsafe(link_section = ".init_array"))]
static ENTER: extern "C" fn() = enter;

/// What the temporary folder holds that is named after the session.
pub fn left_in_temp(agent: &Agent) -> Vec<String> {
    let word = agent.id.trim_start_matches("test-");
    let entries = std::fs::read_dir(tmpdir()).expect("the temporary folder").flatten();
    entries.map(|entry| entry.file_name().to_string_lossy().into_owned()).filter(|name| name.contains(word)).collect()
}
