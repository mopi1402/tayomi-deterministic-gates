import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { tempRepo } from "../testing.ts";
import { handleHook, type HookOutput } from "./hook.ts";

// What the tests of the hook share: an agent session, and the fake watch of the tests of a gate that keeps one.

export const CLI = join(import.meta.dirname, "..", "cli.ts");

const FAILING_GATE = JSON.stringify({
  gates: [{ name: "fail", severity: "error", files: "\\.ts$", run: ["false"] }],
});

/**
 * One agent session over several folders, with the events as Codex sends them: Claude Code sends a subset of the
 * same fields.
 */
export function session() {
  const id = `test-${randomUUID()}`;
  const folders: string[] = [];
  const folder = () => {
    const path = mkdtempSync(join(tmpdir(), "gates-hook-"));
    folders.push(path);
    return path;
  };
  const event = (name: string, cwd: string, fields: object) =>
    JSON.stringify({
      session_id: id,
      transcript_path: "/t",
      cwd,
      hook_event_name: name,
      model: "m",
      turn_id: "t",
      ...fields,
    });
  return {
    id,
    folder,
    /** A repo whose gate fails on any changed .ts file. */
    repo: (gates: string | undefined = FAILING_GATE) => {
      const path = tempRepo();
      folders.push(path);
      writeFileSync(join(path, "fail.mjs"), "process.exit(1)");
      if (gates !== undefined) writeFileSync(join(path, ".gates.json"), gates);
      return path;
    },
    start: (cwd: string, source: string) => handleHook("session-start", event("SessionStart", cwd, { source })),
    prompt: (cwd: string) => handleHook("turn-start", event("UserPromptSubmit", cwd, { prompt: "hi" })),
    stop: (cwd: string, retry = false, said = "") =>
      handleHook("check", event("Stop", cwd, { stop_hook_active: retry, last_assistant_message: said })),
    end: (cwd: string) => handleHook("session-end", event("SessionEnd", cwd, { reason: "other" })),
    cleanup: () => {
      for (const path of folders) rmSync(path, { recursive: true, force: true });
    },
  };
}

// A gate that keeps a watch: each test has a session of its own, so the tests run side by side.
export type Agent = ReturnType<typeof session>;

// A watch of the .ts files of its folder, and of watch.sync, the file the engine touches to ask it for a cycle: each
// change opens a cycle, saying so twice as Angular does, that prints a FAIL line per file holding "broken", and a build failure with its errors after
// it for a file holding "syntax". It exits on a file holding "crash", and goes when its repo does. Given a file, it
// writes there when it starts and when it is stopped. Given a number of milliseconds after it, it looks for changes
// that seldom, as a watch slowed by a busy machine. Given a number of milliseconds after that, its first cycle reads
// the files, then takes that long to end, and the watch looks for changes only once it has ended, as Angular does: a
// change made in between is one it never sees by itself, since a cycle reads again only the files whose date changed
// since it last read them, as a watch that builds incrementally does. Given "known" after that, it reads only the files there
// were when it started, as ng test with a spec created since, and fails to build once one of them is gone, as ng test
// with a spec deleted since. Given a number of milliseconds after that, it looks for changes only that long after its
// first cycle has ended, as a watch that says it has built before it follows its files.
const WATCH = [
  'import { appendFileSync, existsSync, readdirSync, readFileSync, statSync } from "node:fs";',
  'if (process.argv[2]) appendFileSync(process.argv[2], "started\\n");',
  'process.on("SIGTERM", () => {',
  '  if (process.argv[2]) appendFileSync(process.argv[2], "stopped\\n");',
  "  process.exit(0);",
  "});",
  'const listed = () => readdirSync(".").filter((file) => file.endsWith(".ts")).sort();',
  "const known = listed();",
  'const sources = () => (process.argv[5] === "known" ? known : listed());',
  "const dated = (file) => `${file}:${existsSync(file) ? statSync(file).mtimeMs : 0}`;",
  'const state = () => [...sources(), "watch.sync"].map(dated).join("|");',
  "const dates = new Map();",
  "const texts = new Map();",
  "const read = () =>",
  "  sources().map((file) => {",
  "    if (dates.get(file) !== dated(file)) {",
  "      dates.set(file, dated(file));",
  '      texts.set(file, existsSync(file) ? readFileSync(file, "utf8") : "syntax");',
  "    }",
  "    return [file, texts.get(file)];",
  "  });",
  "const report = (texts) => {",
  '  const syntax = texts.filter(([, text]) => text.includes("syntax"));',
  "  if (syntax.length) {",
  '    console.log("build failed");',
  "    for (const [file] of syntax) console.log(`error: ${file}`);",
  "    return;",
  "  }",
  "  for (const [file, text] of texts)",
  '    if (text.includes("crash")) {',
  "      console.log(`crashing on ${file}`);",
  "      process.exit(1);",
  "    }",
  '  for (const [file, text] of texts) if (text.includes("broken")) console.log(`FAIL ${file}`);',
  '  console.log("done");',
  "};",
  "const look = () =>",
  "  setInterval(() => {",
  '    if (!existsSync(".git")) process.exit(0);',
  "    const now = state();",
  "    if (now === seen) return;",
  "    seen = now;",
  '    console.log("rebuilding\\nrebuilding");',
  "    setTimeout(() => report(read()), 100);",
  "  }, Number(process.argv[3] ?? 300));",
  "let seen = state();",
  "const first = read();",
  "setTimeout(() => {",
  "  report(first);",
  "  setTimeout(() => {",
  "    for (const file of dates.keys()) dates.set(file, dated(file));",
  "    seen = state();",
  "    look();",
  "  }, Number(process.argv[6] ?? 0));",
  "}, Number(process.argv[4] ?? 0));",
].join("\n");

export const gate = (watchRun: string[] = ["watch.mjs"], watch: object = {}) => ({
  name: "tests",
  severity: "error",
  files: "\\.ts$",
  run: ["fail.mjs"],
  watch: {
    run: watchRun,
    cycleStart: "^rebuilding$",
    cycleEnd: "^done$|^build failed$",
    failed: "^FAIL |^build failed$",
    sync: "watch.sync",
    ...watch,
  },
});

export function watched(agent: Agent, entry: object = gate()): string {
  const repo = agent.repo(JSON.stringify({ gates: [entry] }));
  writeFileSync(join(repo, "watch.mjs"), WATCH);
  writeFileSync(join(repo, "watch.sync"), "");
  return repo;
}

// The agent sent back by the watch gate, with the failure of the file in the last cycle.
export function assertSentBackFor(stopped: HookOutput | undefined, file: string): void {
  assert.equal(stopped?.decision, "block");
  assert.match(stopped?.reason ?? "", new RegExp(`^## tests\\nFAIL ${file.replace(".", "\\.")}$`, "m"));
}

// A turn that breaks nothing, which the watch gate still fails, saying why.
export async function assertFailsACleanTurn(agent: Agent, repo: string, why: RegExp): Promise<void> {
  await agent.prompt(repo);
  writeFileSync(join(repo, "a.ts"), "fine");
  const stopped = await agent.stop(repo);
  assert.equal(stopped?.decision, "block");
  assert.match(stopped?.reason ?? "", why);
}

// Runs with the idle delay of the watches shortened to the given milliseconds.
export async function idleAfter(ms: number, run: () => Promise<void>): Promise<void> {
  process.env.GATES_WATCH_IDLE_MS = String(ms);
  try {
    await run();
  } finally {
    delete process.env.GATES_WATCH_IDLE_MS;
  }
}

// A repo whose session started 1.2 s ago, with a watch that writes its life in events.log.
export async function startedAWhileAgo(agent: Agent): Promise<string> {
  const repo = watched(agent, gate(["watch.mjs", "events.log"]));
  await agent.start(repo, "startup");
  await new Promise((resolve) => setTimeout(resolve, 1200));
  return repo;
}

// A compared watch: no failed pattern, it fails on the lines its last cycle added to the one the turn started on.
export const compared = () => ({ ...gate(undefined, { failed: undefined }), compare: "turn-start" });

// What the watch of the repo wrote of its life, once it wrote that many lines, and a while after for any other.
export async function events(repo: string, lines: number): Promise<string[]> {
  const file = join(repo, "events.log");
  const read = () => (existsSync(file) ? readFileSync(file, "utf8").split("\n").filter(Boolean) : []);
  for (let waited = 0; waited < 3000 && read().length < lines; waited += 50)
    await new Promise((resolve) => setTimeout(resolve, 50));
  await new Promise((resolve) => setTimeout(resolve, 500));
  return read();
}

// A turn that changes a file the watch knows, which leaves it past its first cycle, then the prompt of the next turn.
export async function pastFirstCycle(agent: Agent, repo: string): Promise<void> {
  writeFileSync(join(repo, "a.ts"), "fine");
  await agent.prompt(repo);
  writeFileSync(join(repo, "a.ts"), "still fine");
  await agent.stop(repo);
  await agent.prompt(repo);
}

// The stop of a turn that breaks a file the watch never reads: the fake one only reads the .ts files at the root, as
// a build never reaches a file no test imports.
export async function stopOnUnreadFile(agent: Agent, repo: string): Promise<HookOutput | undefined> {
  await agent.prompt(repo);
  mkdirSync(join(repo, "unused"));
  writeFileSync(join(repo, "unused", "b.ts"), "broken");
  return agent.stop(repo);
}

// The watch another version of the engine started for the tests gate of the repo, which these sessions use: a process
// that leads a group of its own, as the supervisor of a watch does.
export function watchOfAnotherVersion(repo: string, sessions: string[]) {
  const key = createHash("sha256")
    .update(`${realpathSync(repo)}\0tests`)
    .digest("hex")
    .slice(0, 16);
  const folder = join(tmpdir(), `gates-watch-${key}-0.0.1`);
  const watch = spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)"], { detached: true, stdio: "ignore" });
  const exited = new Promise<boolean>((resolve) => watch.on("exit", () => resolve(true)));
  mkdirSync(join(folder, "sessions"), { recursive: true });
  for (const id of sessions) writeFileSync(join(folder, "sessions", id), "");
  writeFileSync(join(folder, "pid"), String(watch.pid));
  return {
    stoppedWithin: (ms: number) =>
      Promise.race([exited, new Promise<boolean>((resolve) => setTimeout(() => resolve(false), ms))]),
    remove: () => {
      watch.kill("SIGKILL");
      rmSync(folder, { recursive: true, force: true });
    },
  };
}

export function watchTest(name: string, run: (agent: Agent) => Promise<void>): void {
  test(name, async () => {
    const agent = session();
    try {
      await run(agent);
    } finally {
      agent.cleanup();
    }
  });
}
