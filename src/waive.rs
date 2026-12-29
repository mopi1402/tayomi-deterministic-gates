use crate::js::{regex_flags, remove_all};
use regress::Regex;

/** The tag that opens a waive line: the plugin's name, so the display can hide the line without hiding anything else. */
pub const WAIVE_TAG: &str = "deterministic-gates";

// A markdown link reference definition, which Codex hides: [deterministic-gates:<gate>]: waive "<reason>". The
// reason may also sit between single quotes or parentheses, as a link title may.
fn source() -> String {
    format!(
        r#"^ {{0,3}}\[{WAIVE_TAG}:([^\]\s]+)\]:[ \t]*waive[ \t]+(?:"([^"]*)"|'([^']*)'|\(([^)]*)\))[ \t]*$"#
    )
}

/** Every waive line of a text, its gate and its reason captured. */
pub fn waive_lines() -> Regex {
    regex_flags(&source(), "gm").expect("the waive line is a pattern")
}

/** The text with its waive lines taken out, line ending included; the same text when it holds none. */
pub fn hide_waives(text: &str) -> String {
    let lines = regex_flags(&format!("{}\\r?\\n?", source()), "gm").expect("the waive line is a pattern");
    remove_all(&lines, text)
}
