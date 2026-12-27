import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

// The plugin as an agent runs it: the command the hook declarations give for an event, started by a shell with the
// folder of the plugin in its environment and the event on its standard input. Nothing here knows what the command
// is: what the declarations call is what runs. The engine the command needs comes from a folder of this machine laid
// out as the releases are, and is kept in a temporary data folder: nothing reaches the network.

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

/** What an agent sets for the plugin: where its data folder is, and here where the releases are. */
export type Agent = Record<string, string>;

/** An agent that gives the plugin a data folder, as Claude Code does. */
export type AgentWithData = Agent & { CLAUDE_PLUGIN_DATA: string };

/** What a test may have around it, and an agent sets or not: only what the test gives counts. */
const SET_BY_AGENT = ["CLAUDE_PLUGIN_DATA", "PLUGIN_DATA", "XDG_CACHE_HOME", "GATES_RELEASES_URL", "GATES_ENGINE_DIR"];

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

/** The seconds the hooks give the command of that event. */
export function timeOf(name: string): number {
  const { timeout } = declared(name);
  assert.ok(timeout !== undefined, `the hooks give ${name} a time`);
  return timeout;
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

/** The releases as a folder of this machine: where an agent is told to find them, and the files of this version. */
export interface Releases {
  url: string;
  build: string;
  checksums: string;
}

/**
 * A new folder laid out as the releases are, which holds the build of this machine for the version of the plugin,
 * and the list of checksums of that release.
 */
export function releases(): Releases {
  const { version } = JSON.parse(readFileSync(join(PLUGIN, "package.json"), "utf8")) as { version: string };
  const root = folder();
  const name = `deterministic-gates-${version}-${process.platform}-${process.arch}`;
  const build = join(root, `v${version}`, name);
  const checksums = join(root, `v${version}`, "SHA256SUMS");
  mkdirSync(join(root, `v${version}`));
  copyFileSync(built(), build);
  writeFileSync(checksums, `${createHash("sha256").update(readFileSync(build)).digest("hex")}  ${name}\n`);
  return { url: pathToFileURL(root).href, build, checksums };
}

let suite: Agent | undefined;

/** The agent of a whole suite: one set of releases, and one data folder, empty at first. */
function shared(): Agent {
  suite ??= { GATES_RELEASES_URL: releases().url, CLAUDE_PLUGIN_DATA: folder() };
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
      env: { ...Object.fromEntries(around), CLAUDE_PLUGIN_ROOT: PLUGIN, ...agent },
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
 * the one of the whole suite runs it. Given a signal, the hook is told to end when the signal aborts.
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
