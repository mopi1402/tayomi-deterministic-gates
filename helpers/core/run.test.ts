import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, test, type TestContext } from "node:test";
import { commandOf, headed, report, type Command } from "./run.ts";

let root = "";

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), "gates-run-"));
});

afterEach(() => {
  rmSync(root, { recursive: true, force: true });
});

function pick({ file, args }: Command): string[] {
  return [file, ...args];
}

describe("commandOf", () => {
  test("runs the command of a package of node_modules on Node", () => {
    mkdirSync(join(root, "node_modules", "typescript"), { recursive: true });
    const bin = { tsc: "./bin/tsc", tsserver: "./bin/tsserver" };
    writeFileSync(join(root, "node_modules", "typescript", "package.json"), JSON.stringify({ bin }));
    const tsc = join(root, "node_modules", "typescript", "bin", "tsc");
    assert.deepEqual(pick(commandOf(root, "typescript")), [process.execPath, tsc]);
  });

  test("runs any other name from the PATH, a path from the repo, and an absolute path as it is", () => {
    assert.deepEqual(pick(commandOf(root, "gofmt")), ["gofmt"]);
    assert.deepEqual(pick(commandOf(root, ".venv/bin/ruff")), [join(root, ".venv/bin/ruff")]);
    assert.deepEqual(pick(commandOf(root, "/usr/bin/env")), ["/usr/bin/env"]);
  });
});

describe("headed", () => {
  test("heads the list of a helper with its own line, unless the repo replaces the prompt of the gate", () => {
    assert.equal(headed("New clones: factor out.", ["a ~ b"], {}), "New clones: factor out.\na ~ b");
    assert.equal(headed("New clones: factor out.", ["a ~ b"], { GATES_PROMPT_REPLACED: "1" }), "a ~ b");
  });
});

describe("report", () => {
  /** What a helper prints and whether it fails, without failing this test run. */
  function ended(context: TestContext, find: () => string[]): { said: unknown[]; failed: boolean } {
    const log = context.mock.method(console, "log", () => {});
    report("Found: fix them.", find);
    const failed = process.exitCode === 1;
    process.exitCode = undefined;
    return { said: log.mock.calls.flatMap((call) => call.arguments), failed };
  }

  test("says nothing and passes when nothing is found", (context) => {
    assert.deepEqual(
      ended(context, () => []),
      { said: [], failed: false },
    );
  });

  test("prints what is found under its own line, and fails", (context) => {
    assert.deepEqual(
      ended(context, () => ["a.ts: 3"]),
      { said: ["Found: fix them.\na.ts: 3"], failed: true },
    );
  });

  test("tells what the helper throws in one line, and fails", (context) => {
    const thrown = () => {
      throw new Error("--max takes a number of lines.");
    };
    assert.deepEqual(ended(context, thrown), { said: ["--max takes a number of lines."], failed: true });
  });
});
