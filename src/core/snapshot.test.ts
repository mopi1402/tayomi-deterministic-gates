import assert from "node:assert/strict";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, beforeEach, describe, test } from "node:test";
import { commitAll, git, tempRepo } from "../testing.ts";
import { changedSince, filesAs, hasCommit, lastCommit, listFiles, snapshot, workingTree } from "./snapshot.ts";

let repo = "";
const sleep = (ms: number) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);

beforeEach(() => {
  repo = tempRepo();
  writeFileSync(join(repo, ".gitignore"), "ignored.ts\n");
  writeFileSync(join(repo, "kept.ts"), "1");
  writeFileSync(join(repo, "edited.ts"), "1");
  writeFileSync(join(repo, "removed.ts"), "1");
  commitAll(repo, "start");
  writeFileSync(join(repo, "edited.ts"), "2");
  writeFileSync(join(repo, "before.ts"), "untracked before the turn");
});

afterEach(() => {
  rmSync(repo, { recursive: true, force: true });
});

describe("a turn", () => {
  test("holds what changed after its start, untracked and deleted files included, ignored ones left out", () => {
    const start = snapshot(repo).commit;
    writeFileSync(join(repo, "edited.ts"), "3");
    writeFileSync(join(repo, "new.ts"), "added in the turn");
    writeFileSync(join(repo, "ignored.ts"), "ignored");
    rmSync(join(repo, "removed.ts"));
    assert.deepEqual(changedSince(repo, start), ["edited.ts", "new.ts", "removed.ts"]);
  });

  test("names a changed file as it is, accents and spaces included", () => {
    const start = snapshot(repo).commit;
    writeFileSync(join(repo, "café crème.ts"), "added in the turn");
    assert.deepEqual(changedSince(repo, start), ["café crème.ts"]);
  });

  test("sees a file rewritten to the same size within the second the index was written", () => {
    // Git trusts a file's size and date only when the index is older than the file, so a copy of the index that takes
    // a newer date hides this rewrite.
    sleep(1000 - (Date.now() % 1000));
    writeFileSync(join(repo, "kept.ts"), "a");
    git(repo, ["add", "kept.ts"]);
    writeFileSync(join(repo, "kept.ts"), "b");
    sleep(1100);
    assert.equal(git(repo, ["show", `${snapshot(repo).commit}:kept.ts`]), "b");
  });

  test("sees a staged change and an unstaged change on top of it", () => {
    writeFileSync(join(repo, "kept.ts"), "staged");
    git(repo, ["add", "kept.ts"]);
    const start = snapshot(repo).commit;
    writeFileSync(join(repo, "kept.ts"), "edited after staging");
    assert.deepEqual(changedSince(repo, start), ["kept.ts"]);
  });

  test("holds the same tree when the files are the same, and another one when they change", () => {
    const first = snapshot(repo).tree;
    assert.equal(snapshot(repo).tree, first);
    writeFileSync(join(repo, "edited.ts"), "3");
    assert.notEqual(snapshot(repo).tree, first);
  });

  test("tells a start git still has from one it pruned", () => {
    assert.equal(hasCommit(repo, snapshot(repo).commit), true);
    assert.equal(hasCommit(repo, "0123456789abcdef0123456789abcdef01234567"), false);
  });

  test("runs from the last commit when its start was not recorded", () => {
    assert.deepEqual(changedSince(repo, lastCommit(repo)), ["before.ts", "edited.ts"]);
  });

  test("runs from nothing in a repo with no commit yet", () => {
    const empty = tempRepo();
    try {
      writeFileSync(join(empty, "first.ts"), "1");
      assert.deepEqual(changedSince(empty, lastCommit(empty)), ["first.ts"]);
    } finally {
      rmSync(empty, { recursive: true, force: true });
    }
  });

  test("records the files listed, so a file gone since the listing is left out without an error", () => {
    const listed = listFiles(repo).filter((file) => file !== "before.ts");
    const tree = workingTree(repo, [...listed, "gone.ts"]);
    rmSync(join(repo, "before.ts"));
    assert.equal(tree, workingTree(repo));
  });

  test("leaves the index, the branch and the status untouched", () => {
    git(repo, ["add", "before.ts"]);
    const status = git(repo, ["status", "--porcelain"]);
    const head = git(repo, ["rev-parse", "HEAD"]);
    snapshot(repo);
    assert.equal(git(repo, ["status", "--porcelain"]), status);
    assert.equal(git(repo, ["rev-parse", "HEAD"]), head);
  });
});

describe("filesAs", () => {
  test("reads files as a commit holds them, however long or named, and nothing for one the commit does not have", () => {
    const repo = tempRepo();
    try {
      const long = "x".repeat(2 * 1024 * 1024);
      writeFileSync(join(repo, "long.json"), long);
      writeFileSync(join(repo, "é à.ts"), "accentué\n");
      writeFileSync(join(repo, "\nbreak.ts"), "after a break");
      writeFileSync(join(repo, "empty.ts"), "");
      mkdirSync(join(repo, "dir"));
      writeFileSync(join(repo, "dir/in.ts"), "inside");
      commitAll(repo, "one");
      writeFileSync(join(repo, "dir/in.ts"), "changed since");
      assert.deepEqual(
        filesAs(repo, "HEAD", ["long.json", "missing.json", "é à.ts", "\nbreak.ts", "empty.ts", "dir/in.ts", "dir"]),
        [long, undefined, "accentué\n", "after a break", "", "inside", undefined],
      );
      assert.deepEqual(filesAs(repo, "HEAD", []), []);
    } finally {
      rmSync(repo, { recursive: true, force: true });
    }
  });

  test("reads a thousand files in less than five seconds", () => {
    const repo = tempRepo();
    try {
      const names = Array.from({ length: 1000 }, (_, at) => `src/file-${at}.go`);
      mkdirSync(join(repo, "src"));
      for (const name of names) writeFileSync(join(repo, name), `package src // ${name}\n`);
      commitAll(repo, "one");
      const started = performance.now();
      const read = filesAs(repo, "HEAD", names);
      const ms = performance.now() - started;
      assert.equal(read[999], "package src // src/file-999.go\n");
      assert.ok(ms < 5000, `${Math.round(ms)} ms`);
    } finally {
      rmSync(repo, { recursive: true, force: true });
    }
  });
});

describe("a file whose name starts with a space or a line break", () => {
  test("is listed and counted as changed, at the root of the repo too", () => {
    const start = snapshot(repo).commit;
    writeFileSync(join(repo, " lead.ts"), "1");
    writeFileSync(join(repo, "\nbreak.ts"), "1");
    assert.deepEqual(changedSince(repo, start), ["\nbreak.ts", " lead.ts"]);
    assert.ok(listFiles(repo).includes(" lead.ts"));
  });
});
