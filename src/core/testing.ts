import { randomUUID } from "node:crypto";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { afterEach, beforeEach } from "node:test";
import { tempRepo, writeGates } from "../testing.ts";

// What the tests of a check share: importing this gives each test of the file a repo and a session of its own.

export let repo = "";
export let session = "";

export const gates = (...list: object[]) => writeGates(repo, ...list);

/** Writes files of the repo, each with a content of its own, with the folders above them. */
export function write(...paths: string[]): void {
  for (const path of paths) {
    mkdirSync(dirname(join(repo, path)), { recursive: true });
    writeFileSync(join(repo, path), String(Math.random()));
  }
}

beforeEach(() => {
  repo = tempRepo();
  session = `test-${randomUUID()}`;
  gates();
});

afterEach(() => {
  rmSync(repo, { recursive: true, force: true });
});
