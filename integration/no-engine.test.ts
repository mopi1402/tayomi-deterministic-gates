import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { chmodSync, rmSync, writeFileSync } from "node:fs";
import { machine, type } from "node:os";
import { join } from "node:path";
import { describe, test } from "node:test";
import { type Agent, type Answer, BUILD, folder, hook, installed, shown } from "./hook-command.ts";

// A hook in a plugin that cannot start an engine: it blocks nothing, and never passes for green. The owner reads, in
// the answer of the hook, the line a broken engine prints: that the gates did not run, and why. Each case goes
// through the command the hooks declare, in a copy of the plugin.

/** The line a broken engine prints to the owner, for that reason, and nothing else: nothing is blocked. */
function couldNotRun(reason: string): Answer {
  return { systemMessage: `\u001b[1;31m● gates\u001b[0m  could not run: ${reason}` };
}

/** The hooks of one session of that agent, in a folder of its own. */
function session(agent: Agent): (name: string, fields?: object) => Promise<Answer | undefined> {
  const cwd = folder();
  const id = `no-engine-${randomUUID()}`;
  return (name, fields = {}) => hook({ session_id: id, cwd, hook_event_name: name, ...fields }, agent);
}

/** A reply with a waive line, which the display hook hides only when it has the engine. */
const REPLY = 'Done.\n\n[deterministic-gates:lint]: waive "the rule contradicts the task"\n';

/** This machine, as the launcher names it. */
const MACHINE = `${type()} ${machine()}`;

/** A session start, a prompt and a stop say that and block nothing; a session end and a display print nothing. */
async function saysOnly(agent: Agent, reason: string): Promise<void> {
  const send = session(agent);
  assert.deepEqual(await send("SessionStart", { source: "startup" }), couldNotRun(reason));
  assert.deepEqual(await send("UserPromptSubmit", { prompt: "hi" }), couldNotRun(reason));
  assert.deepEqual(await send("Stop", { stop_hook_active: false }), couldNotRun(reason));
  assert.equal(await send("SessionEnd", { reason: "other" }), undefined);
  assert.equal(await shown(REPLY, agent), undefined, "the reply renders as it is");
}

describe("a hook with no engine", () => {
  test("says the build of this machine is not in the plugin, in a plugin that does not hold it", async () => {
    const plugin = installed();
    rmSync(join(plugin, "engine", BUILD));
    const missing = `the engine for this platform (${MACHINE}) is not in the plugin, or cannot be started.`;
    await saysOnly({ CLAUDE_PLUGIN_ROOT: plugin }, missing);
  });

  test("says the same of a build that cannot be started", async () => {
    const plugin = installed();
    chmodSync(join(plugin, "engine", BUILD), 0o644);
    const missing = `the engine for this platform (${MACHINE}) is not in the plugin, or cannot be started.`;
    await saysOnly({ CLAUDE_PLUGIN_ROOT: plugin }, missing);
  });

  test("names the system and the processor of a platform with no build", async () => {
    const bin = folder();
    writeFileSync(join(bin, "uname"), "#!/bin/sh\necho FreeBSD riscv64\n");
    chmodSync(join(bin, "uname"), 0o755);
    const agent = { PATH: `${bin}:${process.env.PATH ?? ""}` };
    await saysOnly(agent, "there is no engine for this platform (FreeBSD riscv64).");
  });

  test("says the version of the plugin could not be read, in a plugin whose manifest gives none", async () => {
    const send = session({ CLAUDE_PLUGIN_ROOT: installed("{}\n") });
    const noVersion = couldNotRun("the version of the plugin could not be read in its package.json.");
    assert.deepEqual(await send("SessionStart", { source: "startup" }), noVersion);
    assert.deepEqual(await send("UserPromptSubmit", { prompt: "hi" }), noVersion);
    assert.deepEqual(await send("Stop", { stop_hook_active: false }), noVersion);
    assert.equal(await send("SessionEnd", { reason: "other" }), undefined);
  });
});
