// Where the engine is: the version it reads in the manifest of the plugin it is in, and the launcher it hands over to.
mod common;
use common::*;

use deterministic_gates::engine::{engine_version, launcher_of_another_plugin};

#[test]
fn reads_the_version_of_the_plugin_it_is_in_each_time_it_is_asked() {
    let _serial = serial();
    let plugin = plugin_at(Some("1.0.0"));
    assert_eq!(engine_version().as_deref(), Some("1.0.0"));
    plugin.version(Some("1.0.1"));
    assert_eq!(engine_version().as_deref(), Some("1.0.1"));
}

#[test]
fn has_no_version_in_a_plugin_whose_manifest_gives_none_or_an_empty_one() {
    let _serial = serial();
    let plugin = plugin_at(None);
    assert_eq!(engine_version(), None);
    plugin.version(Some(""));
    assert_eq!(engine_version(), None);
}

// The launcher the engine hands over to when the agent names the plugin of that folder. These tests run in this repo,
// which is the plugin their program is in.
fn launcher_of(plugin: &str) -> Option<String> {
    unsafe { std::env::set_var("GATES_PLUGIN_ROOT", plugin) };
    let launcher = launcher_of_another_plugin();
    unsafe { std::env::remove_var("GATES_PLUGIN_ROOT") };
    launcher
}

#[test]
fn hands_over_to_the_launcher_of_the_plugin_the_agent_names_when_it_is_another_one() {
    let _serial = serial();
    let other = temp_dir("gates-other-plugin-");
    assert_eq!(launcher_of(&other), None, "a plugin with no launcher");
    write_file(&other, "hooks/launcher.sh", "");
    let launcher = launcher_of(&other).expect("the launcher of the other plugin");
    assert!(launcher.ends_with("/hooks/launcher.sh"), "{launcher}");
    remove(&other);
}

#[test]
fn hands_over_to_no_launcher_in_the_plugin_it_is_in_nor_when_the_agent_names_none() {
    let _serial = serial();
    assert_eq!(launcher_of(env!("CARGO_MANIFEST_DIR")), None);
    assert_eq!(launcher_of(""), None);
    assert_eq!(launcher_of_another_plugin(), None);
}
