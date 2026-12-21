import assert from "node:assert/strict";
import { chmodSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { beforeEach, describe, test } from "node:test";
import { checkAll, checkTurn, startTurn } from "./check.ts";
import { gates, repo, session, write } from "./testing.ts";
import { gatesOf, readGatesFiles } from "./config.ts";
import { cachedReports } from "./report-cache.ts";
import { snapshot } from "./snapshot.ts";
import { readTurn, writeTurn } from "./turn-state.ts";
import { commitAll, git } from "../testing.ts";

function cachedNow(): string | undefined {
  const [gate] = gatesOf(readGatesFiles(repo)).gates;
  return gate && cachedReports(repo, snapshot(repo).tree)(gate);
}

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
