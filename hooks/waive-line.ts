// The waive line on its own, with no import: the mod of Claude Code, which runs with no Node, hides it from each
// reply. The engine reads the same line by a pattern of its own.

/** The tag that opens a waive line: the plugin's name, so the display can hide the line without hiding anything else. */
const WAIVE_TAG = "deterministic-gates";

// A markdown link reference definition, which Codex hides: [deterministic-gates:<gate>]: waive "<reason>". The
// reason may also sit between single quotes or parentheses, as a link title may.
const WAIVE_SOURCE = `^ {0,3}\\[${WAIVE_TAG}:([^\\]\\s]+)\\]:[ \\t]*waive[ \\t]+(?:"([^"]*)"|'([^']*)'|\\(([^)]*)\\))[ \\t]*$`;

/** The text with its waive lines taken out, line ending included; the same text when it holds none. */
export function hideWaives(text: string): string {
  return text.replace(new RegExp(`${WAIVE_SOURCE}\\r?\\n?`, "gm"), "");
}
