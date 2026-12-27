import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";

// The plugin as an agent runs it: the command the hook declarations give for an event, started by a shell with the
// folder of the plugin in its environment and the event on its standard input. Nothing here knows what the command
// is: what the declarations call is what runs.

const PLUGIN = join(import.meta.dirname, "..");

/** The hooks every agent reads. */
const DECLARATIONS = join(PLUGIN, "hooks", "hooks.json");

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
  hooks: Record<string, { hooks: { type: string; command: string }[] }[] | undefined>;
}

/** The command declared for an event, named as the agent names it, such as `Stop`. */
function declared(name: string): string {
  const { hooks } = JSON.parse(readFileSync(DECLARATIONS, "utf8")) as Declarations;
  const commands = (hooks[name] ?? []).flatMap((group) =>
    group.hooks.flatMap(({ type, command }) => (type === "command" ? [command] : [])),
  );
  const [command] = commands;
  assert.ok(command !== undefined && commands.length === 1, `${DECLARATIONS} declares one command for ${name}`);
  return command;
}

/**
 * Sends an event to the command its hook declares, and gives what the command answers, or nothing when it prints
 * nothing. A command that exits with an error is refused, with what it wrote on its error output.
 */
export function hook(event: Event): Promise<Answer | undefined> {
  const command = declared(event.hook_event_name);
  return new Promise((resolve, reject) => {
    const child = spawn(command, {
      shell: true,
      cwd: event.cwd,
      env: { ...process.env, CLAUDE_PLUGIN_ROOT: PLUGIN },
    });
    let printed = "";
    let errors = "";
    child.stdout.setEncoding("utf8").on("data", (text: string) => (printed += text));
    child.stderr.setEncoding("utf8").on("data", (text: string) => (errors += text));
    child.on("error", reject);
    child.on("close", (code, signal) => {
      if (code !== 0) reject(new Error(`${command} ended with ${code ?? signal}:\n${errors}`));
      else resolve(printed.trim() === "" ? undefined : (JSON.parse(printed) as Answer));
    });
    // A command that ends without reading its input closes the pipe: its exit says what happened.
    child.stdin.on("error", () => {});
    child.stdin.end(JSON.stringify(event));
  });
}
