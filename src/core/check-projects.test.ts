import assert from "node:assert/strict";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { join } from "node:path";
import { beforeEach, describe, test } from "node:test";
import { checkAll, checkTurn, startTurn } from "./check.ts";
import { gates, repo, session } from "./testing.ts";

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
