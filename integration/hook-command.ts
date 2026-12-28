import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import {
  chmodSync,
  copyFileSync,
  cpSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

// The plugin as an agent runs it: the command the hook declarations give for an event, started by a shell with the
// folder of the plugin in its environment and the event on its standard input. Nothing here knows what the command
// is: what the declarations call is what runs. The plugin is a copy of this one in a temporary folder, as an agent
// installs it, whose build for this machine is the engine built from the sources of this folder.

const PLUGIN = join(import.meta.dirname, "..");

/** The hooks every agent reads, then the ones Claude Code alone reads. */
const DECLARATIONS = [join(PLUGIN, "hooks", "hooks.json"), join(PLUGIN, "hooks", "claude.json")];

/** What a hook answers the agent with, as the agent reads it. */
export interface Answer {
  decision?: "block";
  reason?: string;
  systemMessage: string;
}

/** An event as an agent sends it: its name, the folder the agent works in, and the fields of that event. */
interface Event {
  hook_event_name: string;
  cwd: string;
  [field: string]: unknown;
}

interface Declarations {
  hooks: Record<string, { hooks: { type: string; command: string; timeout?: number }[] }[] | undefined>;
}

/** What an agent sets for the plugin, such as where the plugin is, and what a test changes of the machine. */
export type Agent = Record<string, string>;

/** What a test may have around it, and an agent sets or not: only what the test gives counts. */
const SET_BY_AGENT = ["CLAUDE_PLUGIN_DATA", "PLUGIN_DATA", "GATES_ENGINE_DIR", "GATES_PLUGIN_ROOT"];

/** The one command hook declared for an event, named as the agent names it, such as `Stop`. */
function declared(name: string): { command: string; timeout?: number } {
  const commands = DECLARATIONS.flatMap((file) => {
    const { hooks } = JSON.parse(readFileSync(file, "utf8")) as Declarations;
    return (hooks[name] ?? []).flatMap((group) => group.hooks.filter(({ type }) => type === "command"));
  });
  const [command] = commands;
  assert.ok(command !== undefined && commands.length === 1, `the hooks declare one command for ${name}`);
  return command;
}

const temporary: string[] = [];
process.on("exit", () => {
  for (const folder of temporary) rmSync(folder, { recursive: true, force: true });
});

/** A new folder, removed when the tests end. */
export function folder(): string {
  const created = mkdtempSync(join(tmpdir(), "gates-plugin-"));
  temporary.push(created);
  return created;
}

let engine: string | undefined;

/** The engine, built from the sources of this folder, once. */
function built(): string {
  if (engine === undefined) {
    const manifest = join(PLUGIN, "rust", "Cargo.toml");
    execFileSync("cargo", ["build", "--release", "--quiet", "--manifest-path", manifest], { stdio: "inherit" });
    engine = join(PLUGIN, "rust", "target", "release", "deterministic-gates");
  }
  return engine;
}

/** The name of the build of this machine, in the folder of the builds of a plugin. */
export const BUILD = `deterministic-gates-${process.platform}-${process.arch}`;

/**
 * A new copy of the plugin, as an agent installs it: its hooks, its manifest, its helpers and its catalogs, and in
 * its folder of builds the engine built from the sources, under the name of this machine. Given a manifest, the copy
 * holds that one in place of the manifest of the plugin.
 */
export function installed(manifest?: string): string {
  const plugin = folder();
  cpSync(join(PLUGIN, "hooks"), join(plugin, "hooks"), { recursive: true });
  for (const linked of ["src", "catalog", "node_modules"]) symlinkSync(join(PLUGIN, linked), join(plugin, linked));
  if (manifest === undefined) copyFileSync(join(PLUGIN, "package.json"), join(plugin, "package.json"));
  else writeFileSync(join(plugin, "package.json"), manifest);
  mkdirSync(join(plugin, "engine"));
  copyFileSync(built(), join(plugin, "engine", BUILD));
  chmodSync(join(plugin, "engine", BUILD), 0o755);
  return plugin;
}

let copy: string | undefined;
let suite: Agent | undefined;

/** The agent of a whole suite: one data folder, empty at first, so that its hooks go by the link to the engine. */
function shared(): Agent {
  suite ??= { CLAUDE_PLUGIN_DATA: folder() };
  return suite;
}

/**
 * Starts a command as an agent does, gives it its input, and gives back what it printed. Given a signal, the command
 * and all it started are told to end when the signal aborts, as an agent ends a hook.
 */
function started(command: string, cwd: string, agent: Agent, input: string, ended?: AbortSignal): Promise<string> {
  const around = Object.entries(process.env).filter(([name]) => !SET_BY_AGENT.includes(name));
  return new Promise((resolve, reject) => {
    const child = spawn(command, {
      shell: true,
      cwd,
      detached: ended !== undefined,
      env: { ...Object.fromEntries(around), CLAUDE_PLUGIN_ROOT: (copy ??= installed()), ...agent },
    });
    ended?.addEventListener("abort", () => {
      if (child.pid !== undefined) process.kill(-child.pid, "SIGTERM");
    });
    let printed = "";
    let errors = "";
    child.stdout.setEncoding("utf8").on("data", (text: string) => (printed += text));
    child.stderr.setEncoding("utf8").on("data", (text: string) => (errors += text));
    child.on("error", reject);
    child.on("close", (code, signal) => {
      if (code !== 0) reject(new Error(`${command} ended with ${code ?? signal}:\n${errors}`));
      else resolve(printed.trim());
    });
    // A command that ends without reading its input closes the pipe: its exit says what happened.
    child.stdin.on("error", () => {});
    child.stdin.end(input);
  });
}

/**
 * Sends an event to the command its hook declares, and gives what the command answers, or nothing when it prints
 * nothing. A command that exits with an error is refused, with what it wrote on its error output. Given no agent,
 * the one of the whole suite runs it. An agent that names no plugin runs the copy the whole suite runs. Given a signal, the hook is told to end when the signal aborts.
 */
export async function hook(event: Event, agent: Agent = shared(), ended?: AbortSignal): Promise<Answer | undefined> {
  const { command } = declared(event.hook_event_name);
  const printed = await started(command, event.cwd, agent, JSON.stringify(event), ended);
  return printed === "" ? undefined : (JSON.parse(printed) as Answer);
}

/** What Claude Code shows of a batch of lines of a reply, or nothing when the display hook leaves the batch as it is. */
export async function shown(delta: string, agent: Agent = shared()): Promise<string | undefined> {
  const printed = await started(declared("MessageDisplay").command, PLUGIN, agent, JSON.stringify({ delta }));
  if (printed === "") return undefined;
  return (JSON.parse(printed) as { hookSpecificOutput: { displayContent: string } }).hookSpecificOutput.displayContent;
}
