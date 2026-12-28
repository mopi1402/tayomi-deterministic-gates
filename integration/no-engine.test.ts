import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import {
  chmodSync,
  copyFileSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  renameSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, test } from "node:test";
import { type Agent, type AgentWithData, type Answer, folder, hook, releases, shown, timeOf } from "./hook-command.ts";

// A hook on a machine that cannot have the engine: it blocks nothing, and never passes for green. The owner reads,
// in the answer of the hook, the line a broken engine prints: that the gates did not run, and why. Each case goes
// through the command the hooks declare, with the releases as a folder of this machine.

/** The line a broken engine prints to the owner, for that reason, and nothing else: nothing is blocked. */
function couldNotRun(reason: string): Answer {
  return { systemMessage: `\u001b[1;31m● gates\u001b[0m  could not run: ${reason}` };
}

const NOT_DOWNLOADED = "the engine could not be downloaded. The next prompt tries again.";

/** The hooks of one session of that agent, in a folder of its own. */
function session(agent: Agent): (name: string, fields?: object) => Promise<Answer | undefined> {
  const cwd = folder();
  const id = `no-engine-${randomUUID()}`;
  return (name, fields = {}) => hook({ session_id: id, cwd, hook_event_name: name, ...fields }, agent);
}

const REFUSED = "the downloaded engine is not the expected file, and was deleted.";

/** A reply with a waive line, which the display hook hides only when it has the engine. */
const REPLY = 'Done.\n\n[deterministic-gates:lint]: waive "the rule contradicts the task"\n';

/** An agent with an empty data folder, told to find the releases in that folder. */
function agentOf(url: string): AgentWithData {
  return { GATES_RELEASES_URL: url, CLAUDE_PLUGIN_DATA: folder() };
}

/** The agent whose releases hold that file in place of the build, and the build is still the one on the list. */
function withInPlaceOfTheBuild(content: string): AgentWithData {
  const { url, build } = releases();
  writeFileSync(build, content);
  chmodSync(build, 0o755);
  return agentOf(url);
}

/** A prompt is told the file was refused, the stop after it runs no engine, and nothing of the file is kept. */
async function refuses(agent: AgentWithData): Promise<void> {
  const send = session(agent);
  assert.deepEqual(await send("UserPromptSubmit", { prompt: "hi" }), couldNotRun(REFUSED));
  assert.deepEqual(await send("Stop", { stop_hook_active: false }), couldNotRun(NOT_DOWNLOADED));
  assert.deepEqual(readdirSync(agent.CLAUDE_PLUGIN_DATA), [], "the refused file is deleted");
}

/** A folder of commands to put first on the path, which holds that one. */
function command(name: string, script: string): string {
  const bin = folder();
  writeFileSync(join(bin, name), `#!/bin/sh\n${script}\n`);
  chmodSync(join(bin, name), 0o755);
  return bin;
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

/** A plugin folder that holds the launcher, and a manifest with that content. */
function pluginWith(manifest: string): string {
  const plugin = folder();
  mkdirSync(join(plugin, "hooks"));
  copyFileSync(join(import.meta.dirname, "..", "hooks", "launcher.sh"), join(plugin, "hooks", "launcher.sh"));
  writeFileSync(join(plugin, "package.json"), manifest);
  return plugin;
}

/** A `curl` that downloads nothing, and writes down the words it is given, one call a line, in the file given back. */
function curlThatWritesDownItsWords(): { bin: string; calls: () => string[][] } {
  const written = join(folder(), "calls");
  const script = `echo "$*" >>"${written}"\nfor word; do [ "$previous" = -o ] && : >"$word"; previous=$word; done`;
  return {
    bin: command("curl", script),
    calls: () =>
      readFileSync(written, "utf8")
        .split("\n")
        .filter((call) => call !== "")
        .map((call) => call.split(" ")),
  };
}

/** The seconds a call of `curl` gives that limit. */
function limit(call: string[], option: string): number {
  return Number(call[call.indexOf(option) + 1]);
}

/** Releases on this machine alone that give the list of checksums, then never answer for a build. */
async function releasesThatNeverSendABuild(): Promise<{ url: string; close: () => void }> {
  const { checksums } = releases();
  const server = createServer((request, response) => {
    if (request.url?.endsWith("/SHA256SUMS") === true) response.end(readFileSync(checksums));
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  return {
    url: `http://127.0.0.1:${port}`,
    close: () => {
      server.closeAllConnections();
      server.close();
    },
  };
}

describe("a hook with no engine", () => {
  test("says at a session start, a prompt and a stop that the gates did not run, with no release to reach", async () => {
    const { url } = releases();
    rmSync(fileURLToPath(url), { recursive: true });
    const send = session(agentOf(url));
    assert.deepEqual(await send("SessionStart", { source: "startup" }), couldNotRun(NOT_DOWNLOADED));
    assert.deepEqual(await send("UserPromptSubmit", { prompt: "hi" }), couldNotRun(NOT_DOWNLOADED));
    assert.deepEqual(await send("Stop", { stop_hook_active: false }), couldNotRun(NOT_DOWNLOADED));
  });

  test("tries the download again at the next prompt, by itself", async () => {
    const { url } = releases();
    const there = fileURLToPath(url);
    const away = `${there}-away`;
    renameSync(there, away);
    const agent = agentOf(url);
    const send = session(agent);
    assert.deepEqual(await send("UserPromptSubmit", { prompt: "hi" }), couldNotRun(NOT_DOWNLOADED));
    renameSync(away, there);
    assert.notDeepEqual(await send("UserPromptSubmit", { prompt: "again" }), couldNotRun(NOT_DOWNLOADED));
    assert.equal(await shown(REPLY, agent), "Done.\n\n", "the engine is there");
  });

  test("refuses a build whose checksum is not on the list, deletes it and never runs it", async () => {
    await refuses(withInPlaceOfTheBuild('#!/bin/sh\necho \'{"systemMessage":"1/1 gates green"}\'\n'));
  });

  test("refuses a page answered in place of the build", async () => {
    await refuses(withInPlaceOfTheBuild("<!DOCTYPE html>\n<title>Not Found</title>\n"));
  });

  test("names the system and the processor of a platform with no build", async () => {
    const uname = command("uname", "case $1 in -s) echo FreeBSD ;; -m) echo riscv64 ;; esac");
    const agent = { ...agentOf(releases().url), PATH: `${uname}:${process.env.PATH ?? ""}` };
    const send = session(agent);
    const noBuild = couldNotRun("there is no engine for this platform (FreeBSD riscv64).");
    assert.deepEqual(await send("UserPromptSubmit", { prompt: "hi" }), noBuild);
    assert.deepEqual(await send("Stop", { stop_hook_active: false }), noBuild);
    assert.equal(await send("SessionEnd", { reason: "other" }), undefined);
    assert.equal(await shown(REPLY, agent), undefined);
  });

  test("names curl when it is missing", async () => {
    const agent = { ...agentOf(releases().url), PATH: pathWithout("curl") };
    const send = session(agent);
    const noCurl = couldNotRun("curl is needed to download the engine, and is not installed.");
    assert.deepEqual(await send("UserPromptSubmit", { prompt: "hi" }), noCurl);
    assert.deepEqual(await send("Stop", { stop_hook_active: false }), noCurl);
    assert.equal(await send("SessionEnd", { reason: "other" }), undefined);
    assert.equal(await shown(REPLY, agent), undefined);
  });

  test("names the checksum tool when there is none, and downloads nothing", async () => {
    const agent = { ...agentOf(releases().url), PATH: pathWithout("sha256sum", "shasum") };
    const send = session(agent);
    const noTool = couldNotRun("sha256sum or shasum is needed to check the engine, and neither is installed.");
    assert.deepEqual(await send("UserPromptSubmit", { prompt: "hi" }), noTool);
    assert.deepEqual(await send("Stop", { stop_hook_active: false }), noTool);
    assert.equal(await send("SessionEnd", { reason: "other" }), undefined);
    assert.equal(await shown(REPLY, agent), undefined);
    assert.deepEqual(readdirSync(agent.CLAUDE_PLUGIN_DATA), [], "no download was tried");
  });

  test("says the version of the plugin could not be read, in a plugin whose manifest gives none", async () => {
    const agent = { ...agentOf(releases().url), CLAUDE_PLUGIN_ROOT: pluginWith("{}\n") };
    const send = session(agent);
    const noVersion = couldNotRun("the version of the plugin could not be read in its package.json.");
    assert.deepEqual(await send("SessionStart", { source: "startup" }), noVersion);
    assert.deepEqual(await send("UserPromptSubmit", { prompt: "hi" }), noVersion);
    assert.deepEqual(await send("Stop", { stop_hook_active: false }), noVersion);
    assert.equal(await send("SessionEnd", { reason: "other" }), undefined);
    assert.equal(await shown(REPLY, agent), undefined);
  });

  test("downloads nothing at a stop, a session end and a display, which print nothing but for the stop", async () => {
    const agent = agentOf(releases().url);
    const send = session(agent);
    assert.deepEqual(await send("Stop", { stop_hook_active: false }), couldNotRun(NOT_DOWNLOADED));
    assert.equal(await send("SessionEnd", { reason: "other" }), undefined);
    assert.equal(await shown(REPLY, agent), undefined, "the reply renders as it is");
    assert.deepEqual(readdirSync(agent.CLAUDE_PLUGIN_DATA), [], "no download was tried");
  });

  test("gives up a download that does not come before the time of its hook is over", async () => {
    const { url, close } = await releasesThatNeverSendABuild();
    try {
      const send = session({ ...agentOf(url), NO_PROXY: "127.0.0.1" });
      const before = Date.now();
      assert.deepEqual(await send("SessionStart", { source: "startup" }), couldNotRun(NOT_DOWNLOADED));
      assert.ok((Date.now() - before) / 1000 < timeOf("SessionStart"), "the hook answers within its time");
    } finally {
      close();
    }
  });

  test("leaves a third of the time of its hook after a whole download, and waits little for a connection", async () => {
    for (const name of ["SessionStart", "UserPromptSubmit"]) {
      const { bin, calls } = curlThatWritesDownItsWords();
      const agent = { ...agentOf(releases().url), PATH: `${bin}:${process.env.PATH ?? ""}` };
      await session(agent)(name);
      const files = calls();
      assert.equal(files.length, 2, `${name} asks for the list and for the build`);
      const whole = files.reduce((seconds, call) => seconds + limit(call, "--max-time"), 0);
      assert.ok(whole <= (timeOf(name) * 2) / 3, `${name} downloads for ${whole} s of ${timeOf(name)} s`);
      for (const call of files) assert.ok(limit(call, "--connect-timeout") <= 3, `${name} waits to connect`);
    }
  });

  test("leaves nothing in the data folder when it is ended during a download", async () => {
    const { url, close } = await releasesThatNeverSendABuild();
    try {
      const agent = { ...agentOf(url), NO_PROXY: "127.0.0.1" };
      const ended = new AbortController();
      const event = { session_id: randomUUID(), cwd: folder(), hook_event_name: "UserPromptSubmit", prompt: "hi" };
      const answer = hook(event, agent, ended.signal).catch(() => undefined);
      while (readdirSync(agent.CLAUDE_PLUGIN_DATA).length === 0) await new Promise((wait) => setTimeout(wait, 20));
      ended.abort();
      await answer;
      assert.deepEqual(readdirSync(agent.CLAUDE_PLUGIN_DATA), [], "the files of the download are removed");
    } finally {
      close();
    }
  });

  test("answers two prompts started together on an empty data folder, and leaves one whole engine", async () => {
    const { url } = releases();
    const agent = agentOf(url);
    const prompt = () => session(agent)("UserPromptSubmit", { prompt: "hi" });
    const answers = await Promise.all([prompt(), prompt()]);
    for (const answer of answers) assert.doesNotMatch(answer?.systemMessage ?? "", /could not run/);
    assert.deepEqual(readdirSync(agent.CLAUDE_PLUGIN_DATA).length, 1, "one file is left: the engine");
    rmSync(fileURLToPath(url), { recursive: true });
    assert.equal(await shown(REPLY, agent), "Done.\n\n", "the engine runs, with no releases");
  });
});
