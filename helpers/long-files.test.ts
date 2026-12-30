import assert from "node:assert/strict";
import { existsSync, rmSync } from "node:fs";
import { join } from "node:path";
import { describe, test } from "node:test";
import { snapshot } from "./core/snapshot.ts";
import { commitAll, tempRepo, writeFiles } from "./testing.ts";
import { lineCount, longFiles, optionsOf } from "./long-files.ts";

const lines = (count: number) => "line\n".repeat(count);

/** The files a gate is given: the ones the turn left, never one it removed. */
function changed(repo: string): string[] {
  return ["old.ts", "new.ts", "moved/old.ts", "part.ts"].filter((file) => existsSync(join(repo, file)));
}

/** What the gate finds after a turn, in a repo that held the files given as the turn started. */
function after(before: Record<string, string>, act: (repo: string) => void, max = 10): string[] {
  const repo = tempRepo();
  try {
    writeFiles(repo, { "README.md": "", ...before });
    commitAll(repo, "start");
    const turn = snapshot(repo).commit;
    act(repo);
    return longFiles(repo, turn, changed(repo), max);
  } finally {
    rmSync(repo, { recursive: true, force: true });
  }
}

describe("lineCount", () => {
  test("counts the lines of a text, whether or not a line break ends the last", () => {
    assert.equal(lineCount(""), 0);
    assert.equal(lineCount("one\n"), 1);
    assert.equal(lineCount("one\ntwo"), 2);
    assert.equal(lineCount("one\n\n\n"), 3);
  });
});

describe("optionsOf", () => {
  test("reads the limit wherever it stands, and 300 without one", () => {
    assert.deepEqual(optionsOf(["a.ts", "b.ts"]), { max: 300, files: ["a.ts", "b.ts"] });
    assert.deepEqual(optionsOf(["--max", "120", "a.ts"]), { max: 120, files: ["a.ts"] });
    assert.deepEqual(optionsOf(["a.ts", "--max", "120"]), { max: 120, files: ["a.ts"] });
  });

  test("refuses a limit that is not a number of lines", () => {
    assert.throws(() => optionsOf(["--max", "many", "a.ts"]), /--max takes a number of lines/);
    assert.throws(() => optionsOf(["a.ts", "--max"]), /--max takes a number of lines/);
  });
});

describe("longFiles", () => {
  test("refuses a file the turn created above the limit", () => {
    const found = after({}, (repo) => writeFiles(repo, { "new.ts": lines(11) }));
    assert.deepEqual(found, ["new.ts: 11 lines, 10 allowed"]);
  });

  test("leaves a file at the limit, and one under it", () => {
    const found = after({ "old.ts": lines(3) }, (repo) =>
      writeFiles(repo, { "new.ts": lines(10), "old.ts": lines(9) }),
    );
    assert.deepEqual(found, []);
  });

  test("refuses a file the turn took above the limit, and says how long it was", () => {
    const found = after({ "old.ts": lines(8) }, (repo) => writeFiles(repo, { "old.ts": lines(12) }));
    assert.deepEqual(found, ["old.ts: 12 lines, 8 before, 10 allowed"]);
  });

  test("refuses a file already too long that the turn made longer", () => {
    const found = after({ "old.ts": lines(40) }, (repo) => writeFiles(repo, { "old.ts": lines(41) }));
    assert.deepEqual(found, ["old.ts: 41 lines, 40 before, 10 allowed"]);
  });

  test("leaves a file already too long that the turn edited without making it longer", () => {
    const same = after({ "old.ts": lines(40) }, (repo) => writeFiles(repo, { "old.ts": "other\n".repeat(40) }));
    const shorter = after({ "old.ts": lines(40) }, (repo) => writeFiles(repo, { "old.ts": lines(25) }));
    assert.deepEqual([same, shorter], [[], []]);
  });

  test("leaves a long file the turn moved, and the parts it split one into", () => {
    const moved = after({ "old.ts": lines(40) }, (repo) => {
      rmSync(join(repo, "old.ts"));
      writeFiles(repo, { "moved/old.ts": lines(40) });
    });
    const split = after({ "old.ts": lines(40) }, (repo) => {
      rmSync(join(repo, "old.ts"));
      writeFiles(repo, { "new.ts": lines(25), "part.ts": lines(15) });
    });
    assert.deepEqual([moved, split], [[], []]);
  });

  test("refuses a created file longer than any file the turn removed", () => {
    const found = after({ "old.ts": lines(20) }, (repo) => {
      rmSync(join(repo, "old.ts"));
      writeFiles(repo, { "new.ts": lines(21) });
    });
    assert.deepEqual(found, ["new.ts: 21 lines, 10 allowed"]);
  });
});
