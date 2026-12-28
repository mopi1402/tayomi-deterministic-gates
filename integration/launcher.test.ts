import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chmodSync, readdirSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { describe, test } from "node:test";
import { stripVTControlCharacters } from "node:util";
import { type Agent, type Answer, BUILD, folder, hook, installed, shown } from "./hook-command.ts";

// The launcher every hook starts, in a plugin as an agent installs it: the builds are files of the plugin, so a hook
// answers on a machine with no network, no download tool and no data folder. Only what a hook answers is read.

const GATES = JSON.stringify({
  gates: [{ name: "always", severity: "error", files: "\\.txt$", run: ["true"] }],
});

/** One turn in a repo of its own, on the machine of that agent: a prompt, an edit, and what the stop answers. */
async function turn(agent: Agent): Promise<string | undefined> {
  const root = folder();
  execFileSync("git", ["init", "--quiet"], { cwd: root });
  writeFileSync(join(root, ".gates.json"), GATES);
  const session = `launcher-${randomUUID()}`;
  const send = (name: string, fields: object) =>
    hook({ session_id: session, cwd: root, hook_event_name: name, ...fields }, agent);
  await send("UserPromptSubmit", { prompt: "hi" });
  writeFileSync(join(root, "note.txt"), "a note\n");
  const answer = await send("Stop", { stop_hook_active: false });
  await send("SessionEnd", { reason: "other" });
  return answer && stripVTControlCharacters(answer.systemMessage);
}

/** A path with the commands of the system, less those. */
function pathWithout(...names: string[]): string {
  const bin = folder();
  // Linked by name, never by asking whether the link exists: a link of the system that points to nothing, as a Linux
  // has some, does not exist to that question, and the second folder would write it again.
  const linked = new Set(names);
  for (const dir of ["/usr/bin", "/bin"]) {
    for (const entry of readdirSync(dir)) {
      if (linked.has(entry)) continue;
      linked.add(entry);
      symlinkSync(join(dir, entry), join(bin, entry));
    }
  }
  return bin;
}

/** One prompt of a session of its own, and what the hook answers. */
function prompt(agent: Agent): Promise<Answer | undefined> {
  return hook({ session_id: randomUUID(), cwd: folder(), hook_event_name: "UserPromptSubmit", prompt: "hi" }, agent);
}

const NO_VERSION = /could not run: the version of the plugin could not be read/;

describe("the link to the engine of this machine", () => {
  for (const data of ["CLAUDE_PLUGIN_DATA", "PLUGIN_DATA"]) {
    test(`is left in ${data} by the first hook, and starts the engine with the launcher taken away`, async () => {
      const plugin = installed();
      const agent = { CLAUDE_PLUGIN_ROOT: plugin, [data]: folder() };
      assert.match((await turn(agent)) ?? "", /1\/1 gates green/, "the first turn is checked");
      assert.deepEqual(readdirSync(agent[data] ?? ""), ["current"]);
      rmSync(join(plugin, "hooks", "launcher.sh"));
      assert.match((await turn(agent)) ?? "", /1\/1 gates green/, "the second turn is checked, with no launcher");
      assert.deepEqual(readdirSync(join(plugin, "engine")), [BUILD], "nothing is written in the plugin");
    });
  }

  test("is left anew when it names a file that is gone or cannot be started", async () => {
    const plugin = installed();
    const agent = { CLAUDE_PLUGIN_ROOT: plugin, CLAUDE_PLUGIN_DATA: folder() };
    const link = join(agent.CLAUDE_PLUGIN_DATA, "current");
    const notStarted = join(folder(), "build");
    writeFileSync(notStarted, "not a program\n");
    for (const named of [join(folder(), "gone"), notStarted]) {
      rmSync(link, { force: true });
      symlinkSync(named, link);
      assert.match((await turn(agent)) ?? "", /1\/1 gates green/);
      assert.equal(realpathSync(link), realpathSync(join(plugin, "engine", BUILD)));
    }
  });

  test("is answered by the plugin the agent names when it names the build of another, and names its build after", async () => {
    const before = installed();
    const inUse = installed("{}\n");
    const data = folder();
    assert.equal(await prompt({ CLAUDE_PLUGIN_ROOT: before, CLAUDE_PLUGIN_DATA: data }), undefined);
    assert.equal(realpathSync(join(data, "current")), realpathSync(join(before, "engine", BUILD)));
    const answer = await prompt({ CLAUDE_PLUGIN_ROOT: inUse, CLAUDE_PLUGIN_DATA: data });
    assert.match(answer?.systemMessage ?? "", NO_VERSION, "the plugin in use answers: its manifest gives no version");
    assert.equal(realpathSync(join(data, "current")), realpathSync(join(inUse, "engine", BUILD)));
  });

  test("is not needed: every hook answers with a data folder that cannot be written, and leaves nothing", async () => {
    const data = folder();
    chmodSync(data, 0o555);
    const agent = { CLAUDE_PLUGIN_ROOT: installed(), CLAUDE_PLUGIN_DATA: data };
    assert.match((await turn(agent)) ?? "", /1\/1 gates green/);
    assert.match((await turn(agent)) ?? "", /1\/1 gates green/);
    assert.deepEqual(readdirSync(data), []);
  });
});

describe("the launcher, in a plugin as an agent installs it", () => {
  test("checks a turn on a machine with no data folder and no tool to download or to check a file with", async () => {
    const agent = { CLAUDE_PLUGIN_ROOT: installed(), PATH: pathWithout("curl", "wget", "sha256sum", "shasum") };
    assert.match((await turn(agent)) ?? "", /1\/1 gates green/);
  });

  test("hides a waive line in the display of a reply", async () => {
    const waive = '[deterministic-gates:lint]: waive "the rule contradicts the task"';
    assert.equal(await shown(`Done.\n\n${waive}\n`), "Done.\n\n");
  });
});
