import assert from "node:assert/strict";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, beforeEach, describe, test } from "node:test";
import { commitAll, tempRepo } from "../testing.ts";
import { filesAs, listFiles } from "./snapshot.ts";

let repo = "";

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
  test("is listed, at the root of the repo too", () => {
    writeFileSync(join(repo, " lead.ts"), "1");
    writeFileSync(join(repo, "\nbreak.ts"), "1");
    const listed = listFiles(repo);
    assert.ok(listed.includes(" lead.ts"));
    assert.ok(listed.includes("\nbreak.ts"));
  });
});
