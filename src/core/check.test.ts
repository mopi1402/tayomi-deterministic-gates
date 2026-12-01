import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { chmodSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { basename, dirname, join } from "node:path";
import { afterEach, beforeEach, describe, test } from "node:test";
import { checkAll, checkTurn, startTurn } from "./check.ts";
import { gatesOf, readGatesFiles } from "./config.ts";
import { cachedReports } from "./report-cache.ts";
import { snapshot } from "./snapshot.ts";
import { readTurn, writeTurn } from "./turn-state.ts";
import { commitAll, git, tempRepo, writeGates } from "../testing.ts";

let repo = "";
let session = "";

const gates = (...list: object[]) => writeGates(repo, ...list);

/** Writes files of the repo, each with a content of its own, with the folders above them. */
function write(...paths: string[]): void {
  for (const path of paths) {
    mkdirSync(dirname(join(repo, path)), { recursive: true });
    writeFileSync(join(repo, path), String(Math.random()));
  }
}

function cachedNow(): string | undefined {
  const [gate] = gatesOf(readGatesFiles(repo)).gates;
  return gate && cachedReports(repo, snapshot(repo).tree)(gate);
}

beforeEach(() => {
  repo = tempRepo();
  session = `test-${randomUUID()}`;
  gates();
});

afterEach(() => {
  rmSync(repo, { recursive: true, force: true });
});

describe("a turn the owner interrupts", () => {
  test("is checked with the next turn: the next one starts where it did", async () => {
    await startTurn(session, repo);
    const interrupted = readTurn(session, repo)?.start;
    writeFileSync(join(repo, "written-before-the-interruption.ts"), "1");
    await startTurn(session, repo);
    assert.equal(readTurn(session, repo)?.start, interrupted);
  });

  test("never holds back a turn once a check covered it", async () => {
    await startTurn(session, repo);
    const checked = readTurn(session, repo)?.start;
    writeFileSync(join(repo, "checked.ts"), "1");
    await checkTurn(session, repo);
    await startTurn(session, repo);
    assert.notEqual(readTurn(session, repo)?.start, checked);
    assert.equal(readTurn(session, repo)?.checked, false);
  });
});

describe("a check with no recorded start", () => {
  test("still checks, from the last commit, and says so", async () => {
    const turn = await checkTurn(session, repo);
    assert.match(turn.note ?? "", /no turn start recorded/);
    assert.equal(readTurn(session, repo)?.checked, true);
  });

  test("says which compared gates had no report to compare with, instead of a silent green", async () => {
    writeFileSync(join(repo, "tool.mjs"), 'console.log("old problem")');
    gates({ name: "dead", severity: "error", files: "\\.ts$", run: ["tool.mjs"], compare: "turn-start" });
    writeFileSync(join(repo, "a.ts"), "1");
    const turn = await checkTurn(session, repo);
    assert.match(turn.note ?? "", /dead not compared: no report from the turn start/);
  });
});

describe("the gates a turn is checked with", () => {
  const failing = { name: "fail", severity: "error", files: "\\.ts$", run: ["fail.mjs"] };

  test("are the ones it started with, even when the turn weakens .gates.json, and the check says so", async () => {
    writeFileSync(join(repo, "fail.mjs"), "process.exit(1)");
    gates(failing);
    await startTurn(session, repo);
    gates();
    writeFileSync(join(repo, "a.ts"), "1");
    const turn = await checkTurn(session, repo);
    assert.equal(turn.outcomes.find(({ name }) => name === "fail")?.ok, false);
    assert.match(turn.note ?? "", /the turn changed \.gates\.json: checked with the gates as the turn started/);
  });

  test("are the ones it started with, even when the turn turns one off in an ignored .gates.local.json", async () => {
    writeFileSync(join(repo, "fail.mjs"), "process.exit(1)");
    writeFileSync(join(repo, ".gitignore"), ".gates.local.json\n");
    gates(failing);
    await startTurn(session, repo);
    writeFileSync(join(repo, ".gates.local.json"), JSON.stringify({ gates: [{ name: "fail", severity: "off" }] }));
    writeFileSync(join(repo, "a.ts"), "1");
    const turn = await checkTurn(session, repo);
    assert.equal(turn.outcomes.find(({ name }) => name === "fail")?.ok, false);
    assert.match(turn.note ?? "", /the turn changed \.gates\.local\.json/);
  });
});

describe("a check whose recorded start git no longer has", () => {
  test("checks from the last commit and says so, so the next turns are not held on it", async () => {
    writeTurn(session, repo, {
      start: "0123456789abcdef0123456789abcdef01234567",
      baselines: {},
      config: {},
      checked: false,
    });
    const turn = await checkTurn(session, repo);
    assert.match(turn.note ?? "", /turn start lost/);
    assert.equal(readTurn(session, repo)?.checked, true);
  });
});

describe("a check of the whole repo", () => {
  test("runs each gate on every file of the repo, committed or not, whatever the turn changed", async () => {
    writeFileSync(join(repo, "tool.mjs"), "console.log(process.argv.slice(2).join(' ')); process.exit(1)");
    gates({ name: "list", severity: "error", files: "\\.ts$", run: ["tool.mjs", "{files}"] });
    writeFileSync(join(repo, "committed.ts"), "1");
    commitAll(repo, "old");
    await startTurn(session, repo);
    writeFileSync(join(repo, "new.ts"), "1");
    const all = await checkAll(repo);
    assert.equal(all.outcomes.find(({ name }) => name === "list")?.output, "committed.ts new.ts");
  });

  test("counts every line of a compared gate, not only the ones a turn added", async () => {
    writeFileSync(join(repo, "tool.mjs"), 'console.log("old problem")');
    gates({ name: "dead", severity: "error", files: "\\.ts$", run: ["tool.mjs"], compare: "turn-start" });
    writeFileSync(join(repo, "a.ts"), "1");
    const all = await checkAll(repo);
    assert.deepEqual(
      all.outcomes.map(({ name, ok, output }) => ({ name, ok, output })),
      [{ name: "dead", ok: false, output: "old problem" }],
    );
  });
});

describe("a check of what changed since a commit", () => {
  // Says the turn and the files it is given.
  const says = 'console.log(process.argv.slice(2).join(" "))';
  const gate = { name: "says", severity: "error", files: "\\.ts$", run: ["tools/says.mjs", "{turn}", "{files}"] };

  beforeEach(() => {
    mkdirSync(join(repo, "tools"));
    writeFileSync(join(repo, "tools/says.mjs"), says);
    write("old.ts", "gone.ts", "api/project.json", "api/a.ts", "jobs/project.json", "jobs/c.ts");
    commitAll(repo, "base");
  });

  test("gives a gate that commit as the turn, and the files that differ from it, committed since or not", async () => {
    gates(gate);
    const base = git(repo, ["rev-parse", "HEAD"]);
    write("committed.ts");
    rmSync(join(repo, "gone.ts"));
    commitAll(repo, "more");
    write("written.ts");
    const all = await checkAll(repo, "HEAD~1");
    assert.deepEqual(all.changed, [".gates.json", "committed.ts", "gone.ts", "written.ts"]);
    assert.equal(all.outcomes[0]?.output, `${base} committed.ts written.ts`);
  });

  test("runs a gate in each project that changed since, and in no other", async () => {
    gates({ ...gate, each: "project.json", run: ["tools/says.mjs", "{files}"] });
    commitAll(repo, "gates");
    write("api/a.ts");
    assert.equal((await checkAll(repo, "HEAD")).outcomes[0]?.output, "a.ts");
  });

  test("skips a gate that looks at no file changed since", async () => {
    gates(gate);
    commitAll(repo, "gates");
    const all = await checkAll(repo, "HEAD");
    assert.deepEqual([all.outcomes, all.skipped], [[], ["says"]]);
  });

  test("does not judge a compared gate, which has no report as of that commit, and names it", async () => {
    writeFileSync(join(repo, "tools/old.mjs"), 'console.log("old problem"); process.exit(1)');
    gates(gate, { name: "dead", severity: "error", files: "\\.ts$", run: ["tools/old.mjs"], compare: "turn-start" });
    commitAll(repo, "gates");
    write("written.ts");
    const all = await checkAll(repo, "HEAD");
    assert.deepEqual(
      all.outcomes.map(({ name }) => name),
      ["says"],
    );
    assert.deepEqual([all.skipped, all.notJudged], [[], ["dead"]]);
    assert.match(all.note ?? "", /^dead not judged: a compared gate has no report as of the commit given to --since$/m);
  });

  test("skips a compared gate that looks at no file changed since, as any gate", async () => {
    gates({ name: "dead", severity: "error", files: "\\.ts$", run: ["tools/says.mjs"], compare: "turn-start" });
    commitAll(repo, "gates");
    const all = await checkAll(repo, "HEAD");
    assert.deepEqual([all.skipped, all.notJudged, all.note], [["dead"], undefined, undefined]);
  });

  test("refuses a commit git does not know", async () => {
    await assert.rejects(checkAll(repo, "no-such-branch"), /no-such-branch is not a commit of this repo/);
    await assert.rejects(checkAll(repo, "--all"), /--all is not a commit of this repo/);
  });
});

describe("the reports a check leaves for the next turn", () => {
  const cases = [
    { name: "a turn that changed nothing keeps the start report", run: ["tool.mjs"], changed: "", kept: true },
    { name: "a whole-project run keeps its report", run: ["tool.mjs"], changed: "a.ts", kept: true },
    { name: "a gate that did not run keeps none", run: ["tool.mjs"], changed: "tsconfig.json", kept: false },
  ];
  for (const { name, run, changed, kept } of cases) {
    test(name, async () => {
      writeFileSync(join(repo, "tool.mjs"), 'console.log("fine")');
      gates({ name: "dead", severity: "error", files: "\\.ts$", run, compare: "turn-start" });
      await startTurn(session, repo);
      if (changed) writeFileSync(join(repo, changed), "{}");
      await checkTurn(session, repo);
      assert.equal(cachedNow(), kept ? "fine" : undefined);
    });
  }
});

describe("a prompt whose hook is stopped before the reports of its turn start are ready", () => {
  test("has already started its turn: the send-backs of the turn before are gone", async () => {
    writeFileSync(join(repo, "tool.mjs"), 'setTimeout(() => console.log("old"), 300)');
    gates({ name: "dead", severity: "error", files: "\\.ts$", run: ["tool.mjs"], compare: "turn-start" });
    await startTurn(session, repo);
    await checkTurn(session, repo);
    const checked = readTurn(session, repo);
    assert.ok(checked);
    writeTurn(session, repo, { ...checked, sendBacks: { count: 2, waivers: {}, reports: {} } });
    writeFileSync(join(repo, "a.ts"), "1");
    const starting = startTurn(session, repo);
    const started = readTurn(session, repo);
    assert.equal(started?.checked, false);
    assert.equal(started?.sendBacks, undefined);
    await starting;
  });
});

describe("a report out of time as the turn started", () => {
  test("is no report: the turn says it has none to compare with, where its lines would all be new", async () => {
    writeFileSync(join(repo, "tool.mjs"), 'setTimeout(() => console.log("old"), 3000)');
    gates({
      name: "dead",
      severity: "error",
      files: "\\.ts$",
      run: ["tool.mjs"],
      compare: "turn-start",
      timeoutSeconds: 1,
    });
    await startTurn(session, repo);
    assert.deepEqual(readTurn(session, repo)?.baselines, {});
  });
});

describe("a report that broke as the turn started", () => {
  test("serves that turn, but is never kept for the next one", async () => {
    writeFileSync(join(repo, "tool.mjs"), 'console.log("boom"); process.exit(2)');
    gates({ name: "dead", severity: "error", files: "\\.ts$", run: ["tool.mjs"], compare: "turn-start" });
    await startTurn(session, repo);
    assert.deepEqual(readTurn(session, repo)?.baselines, { dead: "boom" });
    assert.equal(cachedNow(), undefined);
  });
});

describe("a report that broke as the turn started, after a turn that changed nothing", () => {
  test("is still not kept: the next turn runs the command again", async () => {
    writeFileSync(join(repo, "tool.mjs"), 'console.log("boom"); process.exit(2)');
    gates({ name: "dead", severity: "error", files: "\\.ts$", run: ["tool.mjs"], compare: "turn-start" });
    await startTurn(session, repo);
    await checkTurn(session, repo);
    assert.equal(cachedNow(), undefined);
  });
});

describe("a compared gate whose command breaks", () => {
  test("fails every turn it breaks in, whether it broke as the turn started or since: neither is excused", async () => {
    writeFileSync(join(repo, "tool.mjs"), 'console.log("boom"); process.exit(2)');
    gates({ name: "dead", severity: "error", files: "\\.ts$", run: ["tool.mjs"], compare: "turn-start" });
    for (const file of ["a.ts", "b.ts"]) {
      await startTurn(session, repo);
      writeFileSync(join(repo, file), "1");
      const [outcome] = (await checkTurn(session, repo)).outcomes;
      assert.deepEqual([outcome?.ok, outcome?.broken, outcome?.timedOut], [false, true, undefined], file);
    }
  });
});

describe("a compared gate the agent leaves failing", () => {
  test("fails the next turn too: what a turn added stays new until it is fixed", async () => {
    writeFileSync(
      join(repo, "tool.mjs"),
      'import { existsSync } from "node:fs"; console.log("fine"); if (existsSync("a.ts")) console.log("unused a");',
    );
    gates({ name: "dead", severity: "error", files: "\\.ts$", run: ["tool.mjs"], compare: "turn-start" });
    await startTurn(session, repo);
    writeFileSync(join(repo, "a.ts"), "1");
    assert.equal((await checkTurn(session, repo)).outcomes[0]?.output, "unused a");
    await startTurn(session, repo);
    writeFileSync(join(repo, "b.ts"), "1");
    assert.equal((await checkTurn(session, repo)).outcomes[0]?.output, "unused a");
  });
});

describe("a file the turn deleted", () => {
  const print = 'console.log(process.argv.slice(2).join(" ") || "no file")';
  const whole = { name: "whole", severity: "error", files: "\\.ts$", run: ["tool.mjs"] };
  const named = { name: "named", severity: "error", files: "\\.ts$", run: ["tool.mjs", "{files}"] };

  test("runs the gates that look at it, and is never named in {files}", async () => {
    writeFileSync(join(repo, "tool.mjs"), print);
    writeFileSync(join(repo, "a.ts"), "1");
    writeFileSync(join(repo, "b.ts"), "1");
    gates(whole, named);
    await startTurn(session, repo);
    rmSync(join(repo, "a.ts"));
    writeFileSync(join(repo, "b.ts"), "2");
    const turn = await checkTurn(session, repo);
    assert.deepEqual(turn.changed, ["a.ts", "b.ts"]);
    assert.deepEqual(
      turn.outcomes.map(({ name, output }) => [name, output]),
      [
        ["whole", "no file"],
        ["named", "b.ts"],
      ],
    );
  });

  test("skips a gate that would have nothing but deleted files to look at", async () => {
    writeFileSync(join(repo, "tool.mjs"), print);
    writeFileSync(join(repo, "a.ts"), "1");
    gates(whole, named);
    await startTurn(session, repo);
    rmSync(join(repo, "a.ts"));
    const turn = await checkTurn(session, repo);
    assert.deepEqual(
      turn.outcomes.map(({ name }) => name),
      ["whole"],
    );
    assert.deepEqual(turn.skipped, ["named"]);
  });
});

describe("a gate that runs in each project", () => {
  // Says the folder it runs in and the files it is given, and fails in a folder that holds bad.ts.
  const tool = [
    'import { existsSync } from "node:fs";',
    'import { basename } from "node:path";',
    'console.log(`${basename(process.cwd())}: ${process.argv.slice(2).join(" ")}`);',
    'process.exit(existsSync("bad.ts") ? 1 : 0);',
  ].join("\n");
  const gate = {
    name: "each",
    severity: "error",
    files: "\\.ts$",
    each: "project.json",
    run: ["tools/tool.mjs", "{files}"],
  };
  const each = async (check: () => ReturnType<typeof checkTurn>) => {
    const turn = await check();
    return { ...turn, each: turn.outcomes.find(({ name }) => name === "each") };
  };

  beforeEach(() => {
    mkdirSync(join(repo, "tools"));
    writeFileSync(join(repo, "tools/tool.mjs"), tool);
    write("api/project.json", "api/a.ts", "api/src/b.ts", "jobs/project.json", "jobs/c.ts", "web/project.json");
    write("web/d.ts", "docs/e.ts");
    gates(gate);
  });

  test("runs once per project the turn touched, from its folder, with the files of the project relative to it", async () => {
    await startTurn(session, repo);
    write("api/a.ts", "api/src/b.ts", "jobs/c.ts", "docs/e.ts");
    const turn = await each(() => checkTurn(session, repo));
    assert.equal(turn.each?.ok, true);
    assert.equal(turn.each?.output, "api: a.ts src/b.ts\njobs: c.ts");
  });

  test("runs nothing for a file with no marker above it, and is then skipped", async () => {
    await startTurn(session, repo);
    write("docs/e.ts");
    const turn = await each(() => checkTurn(session, repo));
    assert.deepEqual(turn.outcomes, []);
    assert.deepEqual(turn.skipped, ["each"]);
  });

  test("is red when one project fails, names it, and reports that project alone under its folder", async () => {
    await startTurn(session, repo);
    write("api/a.ts", "jobs/bad.ts");
    const turn = await each(() => checkTurn(session, repo));
    assert.equal(turn.each?.ok, false);
    assert.deepEqual(turn.each?.projects, ["jobs"]);
    assert.equal(turn.each?.output, "in jobs, paths relative to it:\njobs: bad.ts");
  });

  test("reports each failed project in a block of its own", async () => {
    await startTurn(session, repo);
    write("api/bad.ts", "jobs/bad.ts", "web/d.ts");
    const turn = await each(() => checkTurn(session, repo));
    assert.deepEqual(turn.each?.projects, ["api", "jobs"]);
    assert.equal(
      turn.each?.output,
      "in api, paths relative to it:\napi: bad.ts\n\nin jobs, paths relative to it:\njobs: bad.ts",
    );
  });

  test("is told as broken when its command breaks in a project", async () => {
    gates({ ...gate, brokenExitCodes: [1] });
    await startTurn(session, repo);
    write("jobs/bad.ts");
    assert.equal((await each(() => checkTurn(session, repo))).each?.broken, true);
  });

  test("names no folder for a project at the root of the repo, and reports as a gate that runs once", async () => {
    write("project.json", "bad.ts");
    rmSync(join(repo, "api/project.json"));
    await startTurn(session, repo);
    write("api/a.ts", "bad.ts");
    const turn = await each(() => checkTurn(session, repo));
    assert.equal(turn.each?.ok, false);
    assert.equal(turn.each?.projects, undefined);
    assert.match(turn.each?.output ?? "", /^[^\n]+: api\/a\.ts bad\.ts$/);
  });

  test("skips a project whose files are all deleted, when it is given the files", async () => {
    await startTurn(session, repo);
    rmSync(join(repo, "api/a.ts"));
    write("jobs/c.ts");
    assert.equal((await each(() => checkTurn(session, repo))).each?.output, "jobs: c.ts");
  });

  test("runs in the project of a deleted file, when it reads the whole project", async () => {
    gates({ ...gate, run: ["tools/tool.mjs"] });
    await startTurn(session, repo);
    rmSync(join(repo, "api/a.ts"));
    assert.equal((await each(() => checkTurn(session, repo))).each?.output, "api:");
  });

  test("prints a file of the project relative to its folder, and one of another project relative to the root", async () => {
    const said = `${join(repo, "jobs", "c.ts")} uses ${join(repo, "api", "a.ts")}`;
    writeFileSync(join(repo, "tools/tool.mjs"), `console.log(${JSON.stringify(said)}); process.exit(1);`);
    await startTurn(session, repo);
    write("jobs/c.ts");
    const turn = await each(() => checkTurn(session, repo));
    assert.deepEqual(turn.each?.blocks, [{ dir: "jobs", output: "c.ts uses api/a.ts" }]);
  });

  test("runs in every project of the repo on a check of the whole repo", async () => {
    const all = await each(() => checkAll(repo));
    assert.equal(all.each?.output, "api: a.ts src/b.ts\njobs: c.ts\nweb: d.ts");
  });
});

describe("a gate that runs in more projects than the machine has cores", () => {
  const cores = availableParallelism();
  // One project more than may run at once: the last one waits for a free slot.
  const dirs = Array.from({ length: cores + 1 }, (_, at) => `p${String(at).padStart(3, "0")}`);
  const last = dirs.at(-1) ?? "";
  // Marks in a log of the repo when it starts and ends, works for a second, and fails in a folder that holds bad.ts.
  const tool = [
    'import { appendFileSync, existsSync } from "node:fs";',
    'const log = new URL("../log", import.meta.url);',
    'appendFileSync(log, "+");',
    "await new Promise((done) => setTimeout(done, 1000));",
    'appendFileSync(log, "-");',
    'process.exit(existsSync("bad.ts") ? 1 : 0);',
  ].join("\n");
  const gate = { name: "each", severity: "error", files: "\\.ts$", each: "project.json", run: ["tools/tool.mjs"] };
  const touch = (...files: string[]) => {
    for (const file of files) writeFileSync(join(repo, file), String(Math.random()));
  };

  beforeEach(() => {
    mkdirSync(join(repo, "tools"));
    writeFileSync(join(repo, "tools/tool.mjs"), tool);
    writeFileSync(join(repo, ".gitignore"), "log\n");
    for (const dir of dirs) {
      mkdirSync(join(repo, dir));
      touch(`${dir}/project.json`, `${dir}/a.ts`);
    }
    gates({ ...gate, timeoutSeconds: 1.7 });
  });

  test("runs at most as many of them at once as there are cores", async () => {
    gates({ ...gate, timeoutSeconds: 30 });
    const all = await checkAll(repo);
    assert.equal(all.outcomes[0]?.ok, true);
    let running = 0;
    const most = Math.max(
      ...[...readFileSync(join(repo, "log"), "utf8")].map((mark) => (running += mark === "+" ? 1 : -1)),
    );
    assert.equal(most, cores);
  });

  test("shares its time between them at the stop: one that waited too long is out of time, and named", async () => {
    await startTurn(session, repo);
    touch(...dirs.map((dir) => `${dir}/a.ts`));
    const [each] = (await checkTurn(session, repo)).outcomes;
    assert.equal(each?.timedOut, true);
    assert.equal(each?.ok, false);
    assert.deepEqual(each?.projects, [last]);
    assert.equal(each?.output, "Out of time after 1.7 s, so not judged. Make it faster, or move it to CI.");
  });

  test("is red when a project failed, and says which ones it ran out of time for", async () => {
    await startTurn(session, repo);
    touch(...dirs.map((dir) => `${dir}/a.ts`), "p000/bad.ts");
    const [each] = (await checkTurn(session, repo)).outcomes;
    assert.equal(each?.timedOut, undefined);
    assert.equal(each?.ok, false);
    assert.deepEqual(each?.projects, ["p000"]);
    assert.deepEqual(each?.unjudged, [last]);
    assert.match(
      each?.output ?? "",
      new RegExp(`^in p000, paths relative to it:\\n[^]*\\n\\nout of time, so not judged: ${last}$`),
    );
  });

  test("gives each of them the whole time of the gate on a check of the whole repo", async () => {
    const all = await checkAll(repo);
    assert.deepEqual(
      all.outcomes.map(({ ok, timedOut }) => ({ ok, timedOut })),
      [{ ok: true, timedOut: undefined }],
    );
  });
});

describe("a gate whose tool this machine does not have", () => {
  const missing = { name: "lint", severity: "error", files: "\\.ts$", run: ["no-such-tool", "{files}"] };
  const present = { name: "true", severity: "error", files: "\\.ts$", run: ["true"] };

  test("is named as the turn starts, with why", async () => {
    gates(missing, present);
    assert.deepEqual(await startTurn(session, repo), [
      "lint: no-such-tool is not installed: it is neither a package of node_modules nor a program on the PATH.",
    ]);
  });

  test("never runs nor fails the turn, and the check names it when the turn concerned it", async () => {
    gates(missing, present);
    await startTurn(session, repo);
    writeFileSync(join(repo, "a.ts"), "1");
    const turn = await checkTurn(session, repo);
    assert.deepEqual(
      turn.outcomes.map(({ name, ok }) => [name, ok]),
      [["true", true]],
    );
    assert.match(turn.note ?? "", /^lint not run: no-such-tool is not installed/m);
  });

  test("is not named when the turn did not concern it", async () => {
    gates(missing, present);
    await startTurn(session, repo);
    writeFileSync(join(repo, "a.md"), "1");
    assert.equal((await checkTurn(session, repo)).note, undefined);
  });
});

describe("a gate that runs in each project, with a tool of node_modules", () => {
  const gate = { name: "each", severity: "error", files: "\\.ts$", each: "project.json", run: ["say-where"] };

  /** Installs the tool in the node_modules of a folder: it says the folder it comes from. */
  function install(dir: string): void {
    const bin = join(repo, dir, "node_modules", ".bin");
    mkdirSync(bin, { recursive: true });
    writeFileSync(join(bin, "say-where"), `#!/bin/sh\necho "from ${dir}"\n`);
    chmodSync(join(bin, "say-where"), 0o755);
  }

  const each = async () => (await checkTurn(session, repo)).outcomes.find(({ name }) => name === "each");

  beforeEach(() => {
    writeFileSync(join(repo, ".gitignore"), "node_modules\n");
    write("api/project.json", "api/a.ts", "jobs/project.json", "jobs/c.ts");
    gates(gate);
  });

  test("finds it in the project alone", async () => {
    install("api");
    await startTurn(session, repo);
    write("api/a.ts");
    assert.deepEqual(await each().then((ran) => [ran?.ok, ran?.output]), [true, "from api"]);
  });

  test("finds it at the root of the repo alone", async () => {
    install(".");
    await startTurn(session, repo);
    write("api/a.ts");
    assert.deepEqual(await each().then((ran) => [ran?.ok, ran?.output]), [true, "from ."]);
  });

  test("takes the one of the project when the root has it too", async () => {
    install(".");
    install("api");
    await startTurn(session, repo);
    write("api/a.ts", "jobs/c.ts");
    assert.equal((await each())?.output, "from api\nfrom .");
  });

  test("gives its tools the node_modules/.bin of the project, then the one of the root, first on the PATH", async () => {
    write("tools/path.mjs");
    const says = [
      'import { basename, delimiter, dirname } from "node:path";',
      "const [project, root] = process.env.PATH.split(delimiter);",
      // The folder that holds each node_modules/.bin.
      "console.log(...[project, root].map((bin) => basename(dirname(dirname(bin)))));",
    ].join("\n");
    writeFileSync(join(repo, "tools/path.mjs"), says);
    gates({ ...gate, run: ["tools/path.mjs"] });
    await startTurn(session, repo);
    write("api/a.ts");
    assert.equal((await each())?.output, `api ${basename(repo)}`);
  });

  test("runs the command of a package of the node_modules of the project", async () => {
    const dir = join(repo, "api", "node_modules", "say-so");
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "package.json"), JSON.stringify({ bin: "say.mjs" }));
    writeFileSync(join(dir, "say.mjs"), 'console.log("the package of api")');
    gates({ ...gate, run: ["say-so"] });
    await startTurn(session, repo);
    write("api/a.ts");
    assert.equal((await each())?.output, "the package of api");
  });

  test("is off, and named as the turn starts, when neither a project nor the root has it", async () => {
    assert.deepEqual(await startTurn(session, repo), [
      "each: say-where is not installed: it is neither a package of node_modules nor a program on the PATH.",
    ]);
    write("api/a.ts");
    const turn = await checkTurn(session, repo);
    assert.deepEqual(turn.outcomes, []);
    assert.match(turn.note ?? "", /^each not run: say-where is not installed/m);
  });

  test("is not named as the turn starts when a project has it, and the root does not", async () => {
    install("jobs");
    assert.deepEqual(await startTurn(session, repo), []);
  });

  test("runs in the project that has it, and is broken in the one that does not, named with why", async () => {
    install("api");
    await startTurn(session, repo);
    write("api/a.ts", "jobs/c.ts");
    const ran = await each();
    assert.equal(ran?.ok, false);
    assert.equal(ran?.broken, true);
    assert.deepEqual(ran?.projects, ["jobs"]);
    assert.deepEqual(ran?.blocks, [
      {
        dir: "jobs",
        output: "say-where is not installed: it is neither a package of node_modules nor a program on the PATH.",
      },
    ]);
  });
});

describe("a gate with a problem of its own", () => {
  test("is left out and named, while the other gates of the file still run", async () => {
    gates(
      { name: "broken", severity: "error", files: "\\.ts$", run: ["true"], extra: 1 },
      { name: "fine", severity: "error", files: "\\.ts$", run: ["true"] },
    );
    await startTurn(session, repo);
    writeFileSync(join(repo, "a.ts"), "1");
    const turn = await checkTurn(session, repo);
    assert.deepEqual(
      turn.outcomes.map(({ name }) => name),
      ["fine"],
    );
    assert.match(turn.note ?? "", /^broken not run, its entry is wrong: unknown field extra$/m);
  });
});

describe("a turn that moves HEAD to code it did not write", () => {
  const as = ["-c", "user.name=test", "-c", "user.email=test@test.invalid"];
  const judged = async () => {
    const turn = await checkTurn(session, repo);
    return { ...turn, said: Object.fromEntries(turn.outcomes.map(({ name, output }) => [name, output])) };
  };

  // On main, a.ts. On feature, b.ts and c.ts more. The lint gate names the files it is given, and fails.
  beforeEach(() => {
    writeFileSync(join(repo, "lint.mjs"), 'console.log(process.argv.slice(2).join(" ")); process.exit(1)');
    gates({ name: "lint", severity: "error", files: "\\.ts$", run: ["lint.mjs", "{files}"] });
    writeFileSync(join(repo, "a.ts"), "a");
    commitAll(repo, "main");
    git(repo, ["branch", "-M", "main"]);
    git(repo, ["checkout", "--quiet", "-b", "feature"]);
    writeFileSync(join(repo, "b.ts"), "b");
    writeFileSync(join(repo, "c.ts"), "c");
    commitAll(repo, "feature");
    git(repo, ["checkout", "--quiet", "main"]);
  });

  // main and feature each change a.ts their own way, then the turn starts on main.
  const startInConflict = async () => {
    writeFileSync(join(repo, "a.ts"), "a, on main");
    commitAll(repo, "main again");
    git(repo, ["checkout", "--quiet", "feature"]);
    writeFileSync(join(repo, "a.ts"), "a, on feature");
    commitAll(repo, "feature again");
    git(repo, ["checkout", "--quiet", "main"]);
    await startTurn(session, repo);
  };

  // A turn commits d.ts on a branch of its own, and ends back on main.
  const leaveOnSide = async () => {
    await startTurn(session, repo);
    git(repo, ["checkout", "--quiet", "-b", "side"]);
    writeFileSync(join(repo, "d.ts"), "d");
    commitAll(repo, "agent");
    git(repo, ["checkout", "--quiet", "main"]);
    await checkTurn(session, repo);
  };

  // The turn commits d.ts on main, then rebases main on feature.
  const commitThenRebase = async () => {
    await startTurn(session, repo);
    writeFileSync(join(repo, "d.ts"), "d");
    commitAll(repo, "agent");
    git(repo, [...as, "rebase", "--quiet", "feature"]);
  };

  test("judges nothing after a checkout alone, and says HEAD moved", async () => {
    await startTurn(session, repo);
    git(repo, ["checkout", "--quiet", "feature"]);
    const turn = await judged();
    assert.deepEqual([turn.changed, turn.outcomes], [[], []]);
    assert.match(turn.note ?? "", /HEAD moved during the turn to code it did not write/);
  });

  test("judges only the file the turn wrote after a checkout", async () => {
    await startTurn(session, repo);
    git(repo, ["checkout", "--quiet", "feature"]);
    writeFileSync(join(repo, "d.ts"), "d");
    writeFileSync(join(repo, "b.ts"), "b, edited");
    assert.equal((await judged()).said.lint, "b.ts d.ts");
  });

  test("judges a file the turn wrote before a checkout that kept it", async () => {
    await startTurn(session, repo);
    writeFileSync(join(repo, "d.ts"), "d");
    git(repo, ["checkout", "--quiet", "feature"]);
    assert.equal((await judged()).said.lint, "d.ts");
  });

  test("judges what the agent commits on its branch as before, without a note", async () => {
    await startTurn(session, repo);
    writeFileSync(join(repo, "d.ts"), "d");
    commitAll(repo, "agent");
    const turn = await judged();
    assert.equal(turn.said.lint, "d.ts");
    assert.equal(turn.note, undefined);
  });

  test("judges nothing a merge brought, as a pull does", async () => {
    await startTurn(session, repo);
    git(repo, [...as, "merge", "--quiet", "feature"]);
    assert.deepEqual((await judged()).outcomes, []);
  });

  test("judges nothing a reset to another commit brought", async () => {
    await startTurn(session, repo);
    git(repo, ["reset", "--quiet", "--hard", "feature"]);
    assert.deepEqual((await judged()).outcomes, []);
  });

  test("still judges what the turn committed before a rebase, and nothing the rebase brought", async () => {
    await commitThenRebase();
    assert.equal((await judged()).said.lint, "d.ts");
  });

  test("judges the file of a conflict the turn resolved in a merge, and no other file the merge brought", async () => {
    await startInConflict();
    assert.throws(() => git(repo, [...as, "merge", "--quiet", "feature"]));
    writeFileSync(join(repo, "a.ts"), "a, resolved");
    commitAll(repo, "merge");
    assert.equal((await judged()).said.lint, "a.ts");
  });

  test("judges the file of a conflict the turn resolved in a rebase", async () => {
    await startInConflict();
    assert.throws(() => git(repo, [...as, "rebase", "--quiet", "feature"]));
    writeFileSync(join(repo, "a.ts"), "a, resolved");
    git(repo, ["add", "a.ts"]);
    git(repo, [...as, "-c", "core.editor=true", "rebase", "--continue"]);
    assert.equal((await judged()).said.lint, "a.ts");
  });

  describe("and back to code the turn knows", () => {
    // The gate says whether the commit it is given as the turn start has d.ts.
    beforeEach(() => {
      writeFileSync(
        join(repo, "had.mjs"),
        'import { execFileSync } from "node:child_process"; try { execFileSync("git", ["cat-file", "-e", `${process.argv[2]}:d.ts`], { stdio: "ignore" }); console.log("had d.ts"); } catch { console.log("had no d.ts"); } process.exit(1)',
      );
      gates({ name: "had", severity: "error", files: "\\.ts$", run: ["had.mjs", "{turn}"] });
    });

    test("is a turn as any other when it leaves a branch and comes back, whatever it committed", async () => {
      await startTurn(session, repo);
      writeFileSync(join(repo, "d.ts"), "d");
      commitAll(repo, "agent");
      git(repo, ["checkout", "--quiet", "feature"]);
      git(repo, ["checkout", "--quiet", "main"]);
      const turn = await judged();
      assert.equal(turn.said.had, "had no d.ts");
      assert.equal(turn.note, undefined);
    });

    test("judges what it commits again after a reset to an older commit", async () => {
      await startTurn(session, repo);
      git(repo, ["checkout", "--quiet", "feature"]);
      await checkTurn(session, repo);
      await startTurn(session, repo);
      git(repo, ["reset", "--quiet", "--soft", "HEAD~1"]);
      writeFileSync(join(repo, "d.ts"), "d");
      commitAll(repo, "again");
      const turn = await judged();
      assert.deepEqual([turn.said.had, turn.changed], ["had no d.ts", ["d.ts"]]);
    });

    test("gives a gate a turn start without what the turn committed before a rebase", async () => {
      await commitThenRebase();
      assert.equal((await judged()).said.had, "had no d.ts");
    });
  });

  test("judges nothing when it goes back to an older commit of its branch", async () => {
    git(repo, ["checkout", "--quiet", "feature"]);
    await startTurn(session, repo);
    git(repo, ["checkout", "--quiet", "main"]);
    assert.deepEqual((await judged()).outcomes, []);
  });

  test("judges the file of a conflict the turn resolved in a rebase that applies patches", async () => {
    await startInConflict();
    assert.throws(() => git(repo, [...as, "rebase", "--quiet", "--apply", "feature"]));
    writeFileSync(join(repo, "a.ts"), "a, resolved");
    git(repo, ["add", "a.ts"]);
    git(repo, [...as, "rebase", "--continue"]);
    assert.equal((await judged()).said.lint, "a.ts");
  });

  test("judges what it committed in another worktree and merged, with no note", async () => {
    await startTurn(session, repo);
    const side = `${repo}-side`;
    try {
      git(repo, ["worktree", "add", "--quiet", "-b", "side", side]);
      writeFileSync(join(side, "d.ts"), "d");
      commitAll(side, "in a worktree");
      git(repo, [...as, "merge", "--quiet", "side"]);
      const turn = await judged();
      assert.deepEqual([turn.said.lint, turn.note], ["d.ts", undefined]);
    } finally {
      rmSync(side, { recursive: true, force: true });
    }
  });

  test("judges at the turn that brings it back a commit an earlier turn of the session left on another branch", async () => {
    await startTurn(session, repo);
    writeFileSync(join(repo, "d.ts"), "d");
    commitAll(repo, "agent");
    git(repo, ["checkout", "--quiet", "feature"]);
    assert.deepEqual((await judged()).outcomes, []);
    await startTurn(session, repo);
    git(repo, ["checkout", "--quiet", "main"]);
    assert.equal((await judged()).said.lint, "d.ts");
  });

  describe("with a remote", () => {
    let remote = "";
    // Before the turn, as a commit someone else pushed.
    const yesterday = { GIT_COMMITTER_DATE: "2020-01-01T00:00:00Z", GIT_AUTHOR_DATE: "2020-01-01T00:00:00Z" };

    beforeEach(() => {
      remote = `${repo}-remote`;
      execFileSync("git", ["init", "--quiet", "--bare", remote]);
      git(repo, ["remote", "add", "origin", remote]);
      git(repo, ["push", "--quiet", "--set-upstream", "origin", "main"]);
    });

    afterEach(() => {
      rmSync(remote, { recursive: true, force: true });
    });

    test("judges what it commits and pushes, with no note", async () => {
      await startTurn(session, repo);
      writeFileSync(join(repo, "d.ts"), "d");
      commitAll(repo, "agent");
      git(repo, ["push", "--quiet", "origin", "main"]);
      const turn = await judged();
      assert.deepEqual([turn.said.lint, turn.note], ["d.ts", undefined]);
    });

    test("judges at the turn that brings it back a commit an earlier turn pushed on another branch", async () => {
      await startTurn(session, repo);
      git(repo, ["checkout", "--quiet", "-b", "mine"]);
      writeFileSync(join(repo, "d.ts"), "d");
      commitAll(repo, "agent");
      git(repo, ["push", "--quiet", "--set-upstream", "origin", "mine"]);
      git(repo, ["checkout", "--quiet", "main"]);
      assert.deepEqual((await judged()).outcomes, []);
      await startTurn(session, repo);
      git(repo, ["checkout", "--quiet", "mine"]);
      assert.equal((await judged()).said.lint, "d.ts");
    });

    test("judges nothing of an older commit fetched with no branch of the remote, as the pull request of a fork", async () => {
      const fork = `${repo}-fork`;
      try {
        execFileSync("git", ["clone", "--quiet", "--branch", "main", remote, fork]);
        writeFileSync(join(fork, "theirs.ts"), "theirs");
        git(fork, ["add", "--all"]);
        execFileSync("git", [...as, "commit", "--quiet", "-m", "theirs"], {
          cwd: fork,
          env: { ...process.env, ...yesterday },
        });
        await startTurn(session, repo);
        git(repo, ["fetch", "--quiet", fork, "HEAD"]);
        git(repo, ["checkout", "--quiet", "-b", "pr", "FETCH_HEAD"]);
        assert.deepEqual((await judged()).outcomes, []);
      } finally {
        rmSync(fork, { recursive: true, force: true });
      }
    });

    test("judges nothing a pull brought from the remote", async () => {
      const other = `${repo}-other`;
      try {
        execFileSync("git", ["clone", "--quiet", "--branch", "main", remote, other]);
        writeFileSync(join(other, "theirs.ts"), "theirs");
        git(other, ["add", "--all"]);
        execFileSync("git", [...as, "commit", "--quiet", "-m", "theirs"], {
          cwd: other,
          env: { ...process.env, ...yesterday },
        });
        git(other, ["push", "--quiet", "origin", "HEAD:main"]);
        await startTurn(session, repo);
        git(repo, [...as, "pull", "--quiet", "origin", "main"]);
        writeFileSync(join(repo, "d.ts"), "d");
        assert.equal((await judged()).said.lint, "d.ts");
      } finally {
        rmSync(other, { recursive: true, force: true });
      }
    });
  });

  test("still judges a commit it left on another branch after a turn of the session in another repo", async () => {
    await leaveOnSide();
    const other = tempRepo();
    try {
      writeGates(other);
      await startTurn(session, other);
      await checkTurn(session, other);
      await startTurn(session, repo);
      git(repo, [...as, "merge", "--quiet", "side"]);
      assert.equal((await judged()).said.lint, "d.ts");
    } finally {
      rmSync(other, { recursive: true, force: true });
    }
  });

  test("tells a checkout again once git lost a branch the session knew", async () => {
    git(repo, ["checkout", "--quiet", "-b", "gone"]);
    writeFileSync(join(repo, "gone.ts"), "gone");
    commitAll(repo, "gone");
    git(repo, ["checkout", "--quiet", "main"]);
    await startTurn(session, repo);
    await checkTurn(session, repo);
    git(repo, ["branch", "--quiet", "-D", "gone"]);
    git(repo, ["reflog", "expire", "--expire=now", "--all"]);
    git(repo, ["gc", "--quiet", "--prune=now"]);
    await startTurn(session, repo);
    await checkTurn(session, repo);
    await startTurn(session, repo);
    git(repo, ["checkout", "--quiet", "feature"]);
    assert.deepEqual((await judged()).outcomes, []);
  });

  test("judges nothing when it goes back to main from a branch the session committed on in an earlier turn", async () => {
    await startTurn(session, repo);
    git(repo, ["checkout", "--quiet", "-b", "mine"]);
    writeFileSync(join(repo, "d.ts"), "d");
    commitAll(repo, "agent");
    assert.equal((await judged()).said.lint, "d.ts");
    await startTurn(session, repo);
    git(repo, ["checkout", "--quiet", "main"]);
    const back = await judged();
    assert.deepEqual(back.outcomes, []);
    assert.match(back.note ?? "", /HEAD moved during the turn/);
    await startTurn(session, repo);
    git(repo, ["checkout", "--quiet", "mine"]);
    writeFileSync(join(repo, "e.ts"), "e");
    assert.equal((await judged()).said.lint, "e.ts");
  });

  test("still judges what it committed when the agent stops again after a send-back", async () => {
    await startTurn(session, repo);
    writeFileSync(join(repo, "d.ts"), "d");
    commitAll(repo, "agent");
    assert.equal((await judged()).said.lint, "d.ts");
    assert.equal((await judged()).said.lint, "d.ts");
  });

  test("judges what it committed in the main worktree when a later turn merges it from another worktree", async () => {
    await leaveOnSide();
    const linked = `${repo}-linked`;
    try {
      git(repo, ["worktree", "add", "--quiet", "-b", "linked", linked]);
      await startTurn(session, linked);
      git(linked, [...as, "merge", "--quiet", "side"]);
      const turn = await checkTurn(session, linked);
      assert.equal(turn.outcomes.find(({ name }) => name === "lint")?.output, "d.ts");
    } finally {
      rmSync(linked, { recursive: true, force: true });
    }
  });

  test("gives a gate the commit HEAD moved to as the turn start", async () => {
    writeFileSync(join(repo, "start.mjs"), "console.log(process.argv[2]); process.exit(1)");
    gates({ name: "start", severity: "error", files: "\\.ts$", run: ["start.mjs", "{turn}"] });
    await startTurn(session, repo);
    git(repo, ["checkout", "--quiet", "feature"]);
    writeFileSync(join(repo, "d.ts"), "d");
    assert.equal((await judged()).said.start, git(repo, ["rev-parse", "feature"]));
  });

  describe("with a compared gate", () => {
    const tool =
      'import { readdirSync } from "node:fs"; for (const file of readdirSync(".")) if (file.endsWith(".ts")) console.log(`${file}: unused`)';
    const dead = { name: "dead", severity: "error", files: "\\.ts$", run: ["dead.mjs"], compare: "turn-start" };

    test("counts only the lines that name a file of the turn", async () => {
      writeFileSync(join(repo, "dead.mjs"), tool);
      gates({ ...dead, lineKey: "^(?<file>[^:]+)" });
      await startTurn(session, repo);
      git(repo, ["checkout", "--quiet", "feature"]);
      writeFileSync(join(repo, "d.ts"), "d");
      assert.equal((await judged()).said.dead, "d.ts: unused");
    });

    test("does not compare one whose lines name no file, and says so", async () => {
      writeFileSync(join(repo, "dead.mjs"), tool);
      gates(dead);
      await startTurn(session, repo);
      git(repo, ["checkout", "--quiet", "feature"]);
      writeFileSync(join(repo, "d.ts"), "d");
      const turn = await judged();
      assert.equal(turn.outcomes[0]?.ok, true);
      assert.match(turn.note ?? "", /dead not compared: its report of the turn start is of the code HEAD left/);
    });

    test("still compares one whose lines name no file when the turn amends the commit it started on", async () => {
      writeFileSync(join(repo, "dead.mjs"), tool);
      gates(dead);
      await startTurn(session, repo);
      writeFileSync(join(repo, "d.ts"), "d");
      git(repo, ["add", "--all"]);
      git(repo, [...as, "commit", "--quiet", "--amend", "--no-edit"]);
      const turn = await judged();
      assert.deepEqual([turn.said.dead, turn.note], ["d.ts: unused", undefined]);
    });

    test("does not hold the turn to a line that came with the only file a pull brought, which the turn then edited", async () => {
      writeFileSync(join(repo, "dead.mjs"), tool);
      gates(dead);
      await startTurn(session, repo);
      git(repo, [...as, "merge", "--quiet", "feature"]);
      writeFileSync(join(repo, "b.ts"), "b, edited");
      writeFileSync(join(repo, "c.ts"), "c, edited");
      const turn = await judged();
      assert.equal(turn.outcomes[0]?.ok, true);
      assert.match(turn.note ?? "", /dead not compared/);
    });

    test("leaves the next turn a report of the code HEAD moved to", async () => {
      writeFileSync(join(repo, "dead.mjs"), tool);
      gates(dead);
      await startTurn(session, repo);
      git(repo, ["checkout", "--quiet", "feature"]);
      await checkTurn(session, repo);
      await startTurn(session, repo);
      writeFileSync(join(repo, "a.ts"), "a, edited");
      assert.equal((await judged()).outcomes[0]?.ok, true);
    });
  });
});

describe("a gate given the folders the turn touched", () => {
  // Says the folder it runs in and the arguments it is given.
  const tool = [
    'import { basename } from "node:path";',
    'console.log(`${basename(process.cwd())}: ${process.argv.slice(2).join(" ")}`);',
  ].join("\n");
  const gate = { name: "dirs", severity: "error", files: "\\.ts$", run: ["tools/tool.mjs", "--in", "{dirs}"] };
  const inEach = { ...gate, each: "project.json" };
  const said = async (check: () => ReturnType<typeof checkTurn>) => {
    const turn = await check();
    return turn.outcomes.find(({ name }) => name === "dirs")?.output.replace(/^[^:]*: /gm, "");
  };

  beforeEach(() => {
    mkdirSync(join(repo, "tools"));
    writeFileSync(join(repo, "tools/tool.mjs"), tool);
    write("api/project.json", "api/a.ts", "api/src/b.ts", "api/src/c.ts", "api/src/deep/d.ts", "api/notes.md");
    write("jobs/project.json", "jobs/lib/e.ts", "top.ts");
    gates(gate);
  });

  test("is given each folder once, sorted, from the root of the repo", async () => {
    await startTurn(session, repo);
    write("jobs/lib/e.ts", "api/src/c.ts", "api/src/b.ts", "api/a.ts");
    assert.equal(await said(() => checkTurn(session, repo)), "--in ./api ./api/src ./jobs/lib");
  });

  test("is given a dot for the folder it runs in, and a folder inside another next to it", async () => {
    await startTurn(session, repo);
    write("top.ts", "api/src/b.ts", "api/src/deep/d.ts");
    assert.equal(await said(() => checkTurn(session, repo)), "--in . ./api/src ./api/src/deep");
  });

  test("is given only the folders of the files it looks at", async () => {
    await startTurn(session, repo);
    write("api/notes.md", "jobs/lib/e.ts");
    assert.equal(await said(() => checkTurn(session, repo)), "--in ./jobs/lib");
  });

  test("is given, in each project, the folders relative to that project", async () => {
    gates(inEach);
    await startTurn(session, repo);
    write("api/a.ts", "api/src/b.ts", "jobs/lib/e.ts", "top.ts");
    assert.equal(await said(() => checkTurn(session, repo)), "--in . ./src\n--in ./lib");
  });

  test("is given the folder a file was deleted from, as long as the folder is there", async () => {
    await startTurn(session, repo);
    rmSync(join(repo, "api/src/b.ts"));
    assert.equal(await said(() => checkTurn(session, repo)), "--in ./api/src");
  });

  test("is not given a folder that is gone", async () => {
    await startTurn(session, repo);
    rmSync(join(repo, "jobs/lib"), { recursive: true });
    write("api/a.ts");
    assert.equal(await said(() => checkTurn(session, repo)), "--in ./api");
  });

  test("does not run when no folder is left", async () => {
    await startTurn(session, repo);
    rmSync(join(repo, "jobs/lib"), { recursive: true });
    const turn = await checkTurn(session, repo);
    assert.deepEqual(turn.outcomes, []);
    assert.deepEqual(turn.skipped, ["dirs"]);
  });

  test("leaves out a project with no folder left, and does not run when no project is", async () => {
    gates(inEach);
    await startTurn(session, repo);
    rmSync(join(repo, "jobs/lib"), { recursive: true });
    assert.deepEqual((await checkTurn(session, repo)).skipped, ["dirs"]);
    write("api/a.ts");
    assert.equal(await said(() => checkTurn(session, repo)), "--in .");
  });

  test("is given the files and the folders when it asks for both", async () => {
    gates({ ...gate, run: ["tools/tool.mjs", "{files}", "--in", "{dirs}"] });
    await startTurn(session, repo);
    write("api/a.ts", "api/src/b.ts");
    assert.equal(await said(() => checkTurn(session, repo)), "api/a.ts api/src/b.ts --in ./api ./api/src");
  });

  test("does not run with no file left for {files}, whatever folders are left", async () => {
    gates({ ...gate, run: ["tools/tool.mjs", "{files}", "--in", "{dirs}"] });
    await startTurn(session, repo);
    rmSync(join(repo, "api/src/b.ts"));
    assert.deepEqual((await checkTurn(session, repo)).skipped, ["dirs"]);
  });

  test("is given every folder that holds a file it looks at, by the whole check", async () => {
    assert.equal(await said(() => checkAll(repo)), "--in . ./api ./api/src ./api/src/deep ./jobs/lib");
  });

  test("keeps the token as it is inside a longer argument", async () => {
    gates({ ...gate, run: ["tools/tool.mjs", "{dirs}/..."] });
    await startTurn(session, repo);
    write("api/a.ts");
    assert.equal(await said(() => checkTurn(session, repo)), "{dirs}/...");
  });
});
