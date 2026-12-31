// Where this engine is: its folder, its version, its scripts, and the program to start again.
use crate::js::{Res, join, read_json_file, resolve};

/**
 * The version of the plugin this engine is in, read in its `package.json` when asked: what the helpers print, so what
 * a report holds, may change from one version to the next. Nothing when that file gives none. The engine holds no
 * version of its own, so a release that changes no Rust code changes no build.
 */
pub fn engine_version() -> Option<String> {
    let manifest = read_json_file(&join(&[&engine_dir(), "package.json"]))?;
    manifest.get("version")?.as_str().filter(|version| !version.is_empty()).map(str::to_string)
}

/** The folder this program is in, with the helpers of the engine and the manifest that says its version. */
fn own_folder(program: &std::path::Path) -> Option<&std::path::Path> {
    program.ancestors().skip(1).find(|dir| dir.join("helpers").is_dir() && dir.join("package.json").is_file())
}

/** The folder of the engine, which holds its helpers: said by the environment, or found above this program. */
fn engine_dir() -> String {
    if let Ok(dir) = std::env::var("GATES_ENGINE_DIR")
        && !dir.is_empty()
    {
        return dir;
    }
    let program = std::env::current_exe().and_then(|program| program.canonicalize()).unwrap_or_default();
    own_folder(&program)
        .or(program.parent())
        .map(|dir| dir.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".into())
}

/**
 * The launcher of the plugin the agent names, when this program is not in that plugin. The link a hook starts the
 * engine by is kept in a folder every version of the plugin shares, so after an update it still names the build of
 * the version before: that build hands over to the launcher of the plugin in use, which leaves the link anew.
 */
pub fn launcher_of_another_plugin() -> Option<String> {
    let named = std::env::var("GATES_PLUGIN_ROOT").ok().filter(|dir| !dir.is_empty())?;
    let named = std::path::Path::new(&named).canonicalize().ok()?;
    let program = std::env::current_exe().and_then(|program| program.canonicalize()).ok()?;
    let own = own_folder(&program)?;
    let launcher = named.join("hooks").join("launcher.sh");
    (own != named && launcher.is_file()).then(|| launcher.to_string_lossy().into_owned())
}

/**
 * A script of this engine, by its path in the folder of the engine. An engine installed as a package holds its scripts
 * stripped of their types, as JavaScript, since Node strips none under node_modules: the script named is then that one.
 */
pub(crate) fn engine_script(name: &str) -> String {
    let script = resolve(&[&engine_dir(), name]);
    let stripped = std::path::Path::new(&script).with_extension("js");
    if !std::path::Path::new(&script).is_file() && stripped.is_file() {
        return stripped.to_string_lossy().into_owned();
    }
    script
}

/** This program, to run again as a watch supervisor or as a helper: a test names the built one, being another. */
pub fn program() -> Res<String> {
    match SUPERVISOR.get() {
        Some(program) => Ok(program.to_string_lossy().into_owned()),
        None => {
            std::env::current_exe().map(|path| path.to_string_lossy().into_owned()).map_err(|error| error.to_string())
        }
    }
}

/** The program run as the supervisor of a watch, when it is not the running one: a test runs as its own program. */
pub static SUPERVISOR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
