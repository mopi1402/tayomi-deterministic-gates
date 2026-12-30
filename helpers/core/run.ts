import { accessSync, constants } from "node:fs";
import { delimiter, isAbsolute, join, resolve } from "node:path";
import { isRecord, messageOf, readJsonFile } from "./json.ts";

// What the scripts of the catalog share to find and start a tool of the repo, as the engine starts the command of a gate.

/** Where a tool is looked up: the folder its command runs in, a project under `each`, then the root of the repo. */
function homes(root: string, dir: string): string[] {
  return dir === root ? [root] : [dir, root];
}

/** The Node a script of the repo or of its packages runs on: the one the repo pins in its node_modules, as npx finds it, or the one of the engine. */
function repoNode(root: string, dir = root): string {
  const pinned = homes(root, dir).map((home) => join(home, "node_modules", ".bin", "node"));
  return pinned.find((node) => executable(node)) ?? process.execPath;
}

/** Set for a gate whose prompt the repo replaces: its command leaves out the line it would tell the agent itself. */
const PROMPT_REPLACED = "GATES_PROMPT_REPLACED";

/**
 * Set for every gate of a whole check, since a commit or not: no turn ends there, so nobody is kept from approving
 * their own change, and no waiver is read. A command that guards against the turn reads it to stand down.
 */
export const NO_TURN = "GATES_NO_TURN";

/** The report of an engine helper: its own line for the agent, unless the repo says another instead, then its list. */
export function headed(own: string, lines: string[], env = process.env): string {
  return [...(env[PROMPT_REPLACED] ? [] : [own]), ...lines].join("\n");
}

/**
 * Ends an engine helper on what it found: nothing when the list is empty, else its report and a failure. What it
 * throws, such as a file or an argument it cannot read, is told in one line, without the stack of the script around.
 */
export function report(own: string, find: () => string[]): void {
  let said: string;
  try {
    const found = find();
    if (!found.length) return;
    said = headed(own, found);
  } catch (error) {
    said = messageOf(error);
  }
  console.log(said);
  process.exitCode = 1;
}

/** How a gate's command starts: the program to execute, the arguments before the gate's own, and why it may be missing. */
export interface Command {
  file: string;
  args: string[];
  missing: string;
}

/** The script of a package of the node_modules of a folder, or nothing when the folder does not have the package. */
export function packageScript(home: string, name: string): string | undefined {
  const dir = resolve(home, "node_modules", name);
  const manifest = readJsonFile(resolve(dir, "package.json"));
  if (manifest === undefined) return undefined;
  const bin = isRecord(manifest) ? manifest.bin : undefined;
  const commands = isRecord(bin) ? bin : {};
  const script = typeof bin === "string" ? bin : (commands[name] ?? Object.values(commands)[0]);
  if (typeof script !== "string") throw new Error(`${name} has no command.`);
  return resolve(dir, script);
}

/**
 * Resolves the name of a tool, in this order: a package of the repo's node_modules, then a program: by its path in the
 * repo, or by its name on the PATH. For a tool that runs in a project, a package is looked up in the node_modules of
 * the project first, then in the ones of the root.
 */
export function commandOf(root: string, name: string, dir = root): Command {
  for (const home of homes(root, dir)) {
    const script = packageScript(home, name);
    if (script !== undefined) return { file: repoNode(root, dir), args: [script], missing: "" };
  }
  if (name.includes("/")) return { file: resolve(root, name), args: [], missing: `${name} does not exist.` };
  return {
    file: name,
    args: [],
    missing: `${name} is not installed: it is neither a package of node_modules nor a program on the PATH.`,
  };
}

// A program by its path, or by its name on the PATH, that the system would execute.
function executable(file: string, path = process.env.PATH ?? ""): boolean {
  const candidates = isAbsolute(file) ? [file] : path.split(delimiter).map((dir) => join(dir, file));
  return candidates.some((candidate) => {
    try {
      accessSync(candidate, constants.X_OK);
      return true;
    } catch {
      return false;
    }
  });
}
