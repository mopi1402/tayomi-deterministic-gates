import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chmodSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, test } from "node:test";
import { stripVTControlCharacters } from "node:util";
import { folder, hook, releases, shown } from "./hook-command.ts";

// The launcher every hook starts, on a machine that never held the engine: the data folder the agent gives is empty,
// and the releases are a folder of this machine. Only what a hook answers is read: an engine that answers the stop of
// a turn is an engine the prompt before it brought, since a stop never downloads.

type Agent = Record<string, string>;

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

/** The first prompt brings the engine, and a turn after the releases are gone still has it. */
async function keepsTheEngine(dataFolder: (dir: string) => Agent): Promise<void> {
  const { url } = releases();
  const agent = { GATES_RELEASES_URL: url, ...dataFolder(folder()) };
  assert.match((await turn(agent)) ?? "", /1\/1 gates green/, "the first turn is checked");
  rmSync(fileURLToPath(url), { recursive: true });
  assert.match((await turn(agent)) ?? "", /1\/1 gates green/, "the second turn is checked, with no releases");
}

describe("the launcher, on a machine with no engine yet", () => {
  test("downloads the engine at the first prompt, and keeps it in the data folder Claude Code gives", async () => {
    await keepsTheEngine((dir) => ({ CLAUDE_PLUGIN_DATA: dir }));
  });

  test("keeps it in the data folder Codex gives", async () => {
    await keepsTheEngine((dir) => ({ PLUGIN_DATA: dir }));
  });

  test("keeps it in the cache of the user, given no data folder", async () => {
    await keepsTheEngine((dir) => ({ HOME: dir }));
  });

  test("downloads the engine at the start of a session, for the display of a reply too", async () => {
    const { url } = releases();
    const agent = { GATES_RELEASES_URL: url, CLAUDE_PLUGIN_DATA: folder() };
    const waive = '[deterministic-gates:lint]: waive "the rule contradicts the task"';
    assert.equal(await shown(`Done.\n\n${waive}\n`, agent), undefined, "no engine yet, and a display brings none");
    const start = { session_id: randomUUID(), cwd: folder(), hook_event_name: "SessionStart", source: "startup" };
    await hook(start, agent);
    assert.equal(await shown(`Done.\n\n${waive}\n`, agent), "Done.\n\n");
  });

  test("never runs a build whose checksum is not on the list of its release", async () => {
    const { url, build } = releases();
    writeFileSync(build, '#!/bin/sh\necho \'{"systemMessage":"1/1 gates green"}\'\n');
    chmodSync(build, 0o755);
    const agent = { GATES_RELEASES_URL: url, CLAUDE_PLUGIN_DATA: folder() };
    assert.equal(await turn(agent), undefined);
  });

  test("never runs a build of a release with no list of checksums", async () => {
    const { url, checksums } = releases();
    rmSync(checksums);
    const agent = { GATES_RELEASES_URL: url, CLAUDE_PLUGIN_DATA: folder() };
    assert.equal(await turn(agent), undefined);
  });
});
