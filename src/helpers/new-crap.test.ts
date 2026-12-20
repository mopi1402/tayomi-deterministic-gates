import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { describe, test } from "node:test";
import { emptyCommit } from "../core/snapshot.ts";
import { commitAll, tempRepo, writeFiles } from "../testing.ts";
import { coverageOf, crap, madeByTurn } from "./new-crap.ts";

describe("crap", () => {
  test("is the complexity squared, times the uncovered share cubed, plus the complexity", () => {
    assert.equal(crap(7, 0), 56);
    assert.equal(crap(7, 1), 7);
    assert.equal(crap(10, 0.5), 22.5);
  });
});

describe("coverageOf", () => {
  // function outer(a) {
  //   const b = 1;
  //   if (a) return 2;
  //   const inner = () => {
  //     return 3;
  //   };
  //   return inner;
  // }
  const at = (line: number, column: number | null) => ({ line, column });
  const file = {
    fnMap: {
      "0": { name: "outer", decl: { start: at(1, 9), end: at(1, 14) }, loc: { start: at(1, 18), end: at(8, null) } },
      "1": {
        name: "(anonymous_1)",
        decl: { start: at(4, 16), end: at(4, 18) },
        loc: { start: at(4, 22), end: at(6, null) },
      },
    },
    statementMap: {
      "0": { start: at(2, 2), end: at(2, null) },
      "1": { start: at(3, 2), end: at(3, null) },
      "2": { start: at(4, 8), end: at(6, null) },
      "3": { start: at(5, 4), end: at(5, null) },
    },
    s: { "0": 1, "1": 0, "2": 4, "3": 0 },
  };
  // Where ESLint reports each function: its head, with columns from 1.
  const outer = { line: 1, column: 1, endLine: 1, endColumn: 15 };
  const inner = { line: 4, column: 20, endLine: 4, endColumn: 22 };

  test("is the share of the statements of the function that ran, a nested function keeping its own", () => {
    assert.equal(coverageOf(file, outer), 2 / 3);
    assert.equal(coverageOf(file, inner), 0);
  });

  test("is whole for a function with no statement, and nothing for a file the report does not hold", () => {
    const empty = { ...file, statementMap: {}, s: {} };
    assert.equal(coverageOf(empty, outer), 1);
    assert.equal(coverageOf(undefined, outer), 0);
  });

  test("tells a function in a default value from the one that takes it", () => {
    // function taking(a = () => 1) { return a; }
    const defaults = {
      fnMap: {
        "0": { name: "taking", decl: { start: at(1, 9), end: at(1, 15) }, loc: { start: at(1, 29), end: at(1, null) } },
        "1": {
          name: "(anonymous_1)",
          decl: { start: at(1, 20), end: at(1, 22) },
          loc: { start: at(1, 26), end: at(1, 27) },
        },
      },
      statementMap: { "0": { start: at(1, 26), end: at(1, 27) }, "1": { start: at(1, 31), end: at(1, 40) } },
      s: { "0": 0, "1": 1 },
    };
    assert.equal(coverageOf(defaults, { line: 1, column: 1, endLine: 1, endColumn: 16 }), 1);
    assert.equal(coverageOf(defaults, { line: 1, column: 24, endLine: 1, endColumn: 26 }), 0);
  });

  test("reads a function Istanbul does not know, as the initializer of a class field, where ESLint reports it", () => {
    // class Held {
    //   field = [1].map((x) => (x ? 1 : 2));
    // }
    const field = {
      fnMap: {
        "0": {
          name: "(anonymous_0)",
          decl: { start: at(2, 18), end: at(2, 21) },
          loc: { start: at(2, 26), end: at(2, 36) },
        },
      },
      statementMap: { "0": { start: at(2, 10), end: at(2, null) }, "1": { start: at(2, 26), end: at(2, 36) } },
      s: { "0": 1, "1": 0 },
    };
    assert.equal(coverageOf(field, { line: 2, column: 11, endLine: 2, endColumn: 38 }), 1);
  });
});

describe("madeByTurn", () => {
  const fn = (name: string, complexity: number) => ({ name, complexity });

  test("keeps a function the file did not hold as the turn started", () => {
    assert.deepEqual(madeByTurn([fn("old", 9), fn("added", 9)], [fn("old", 9)]), [fn("added", 9)]);
  });

  test("keeps a function whose complexity grew, and leaves one that kept it or lost some", () => {
    const before = [fn("grown", 9), fn("same", 9), fn("split", 9)];
    assert.deepEqual(madeByTurn([fn("grown", 10), fn("same", 9), fn("split", 4)], before), [fn("grown", 10)]);
  });

  test("pairs two functions of the same name in their order", () => {
    const before = [fn("Arrow function", 2), fn("Arrow function", 9)];
    assert.deepEqual(madeByTurn([fn("Arrow function", 2), fn("Arrow function", 9)], before), []);
    assert.deepEqual(madeByTurn([fn("Arrow function", 3), fn("Arrow function", 9), fn("Arrow function", 1)], before), [
      fn("Arrow function", 3),
      fn("Arrow function", 1),
    ]);
  });

  test("leaves a function the turn only moved, and keeps one it renamed", () => {
    const before = [fn("first", 9), fn("second", 8)];
    assert.deepEqual(madeByTurn([fn("second", 8), fn("first", 9)], before), []);
    assert.deepEqual(madeByTurn([fn("first", 9), fn("renamed", 8)], before), [fn("renamed", 8)]);
  });
});

describe("the helper, with the ESLint and the Vitest of a repo", () => {
  const sample = join(import.meta.dirname, "..", "..", "integration", "typescript");
  const BRANCHY = [
    "export function branchy(a: number, b: string): string {",
    '  if (a > 1) return "x";',
    '  if (a > 2 && b) return "y";',
    '  for (const c of b) if (c === "z") return c;',
    '  return a ? "p" : "q";',
    "}",
    "",
  ].join("\n");

  const TOOLS = ["eslint", "typescript-eslint", "vitest", "@vitest/coverage-v8"];
  // A repo with the tools of the TypeScript sample, and the files it held as the turn started, in a commit. Then the
  // files the turn wrote, and the helper on them, as a gate runs it.
  const judged = (
    files: Record<string, string>,
    args: string[],
    {
      tools = TOOLS,
      before = {},
      turn = () => "HEAD",
    }: { tools?: string[]; before?: Record<string, string>; turn?: (repo: string) => string } = {},
  ) => {
    const repo = tempRepo();
    try {
      mkdirSync(join(repo, "node_modules", "@vitest"), { recursive: true });
      for (const tool of tools) symlinkSync(join(sample, "node_modules", tool), join(repo, "node_modules", tool));
      copyFileSync(join(sample, "eslint.config.js"), join(repo, "eslint.config.js"));
      writeFileSync(join(repo, ".gitignore"), "node_modules\n");
      writeFileSync(join(repo, "package.json"), JSON.stringify({ type: "module" }));
      writeFiles(repo, before);
      commitAll(repo, "start");
      writeFiles(repo, files);
      const helper = join(import.meta.dirname, "new-crap.ts");
      const { status, stdout, stderr } = spawnSync(process.execPath, [helper, turn(repo), ...args], {
        cwd: repo,
        encoding: "utf8",
      });
      return { status, stdout, stderr };
    } finally {
      rmSync(repo, { recursive: true, force: true });
    }
  };

  test("refuses a function with branches that no test runs, and says where it is and what it scores", () => {
    const { status, stdout } = judged({ "src/a.ts": `export const one = 1;\n\n${BRANCHY}` }, ["src/a.ts"]);
    assert.equal(
      stdout,
      [
        "Functions with too many branches for what their tests run: split the function, or test it.",
        "src/a.ts:3: Function 'branchy': score 56, complexity 7, coverage 0%",
        "",
      ].join("\n"),
    );
    assert.equal(status, 1);
  });

  test("passes in silence a function with branches that its tests run, and a simple one with no test", () => {
    const test = [
      'import { expect, test } from "vitest";',
      'import { branchy } from "./a.ts";',
      "",
      'test("branchy", () => {',
      '  expect([branchy(2, ""), branchy(3, "b"), branchy(1, "z"), branchy(1, "b"), branchy(0, "")]).toEqual(',
      '    ["x", "x", "z", "p", "q"],',
      "  );",
      "});",
      "",
    ].join("\n");
    const simple = "export function twice(a: number): number {\n  return a * 2;\n}\n";
    const { status, stdout } = judged({ "src/a.ts": BRANCHY, "src/a.test.ts": test, "src/b.ts": simple }, [
      "src/a.ts",
      "src/b.ts",
    ]);
    assert.equal(stdout, "");
    assert.equal(status, 0);
  });

  test("lists the refused functions from the highest score, with the share of each that tests ran", () => {
    const half = [
      "export function half(a: number, b: number, c: number, d: number): number {",
      "  if (a && b && c && d) {",
      "    return 1;",
      "  }",
      "  return 2;",
      "}",
      "",
    ].join("\n");
    const test = [
      'import { expect, test } from "vitest";',
      'import { half } from "./b.ts";',
      "",
      'test("half", () => expect(half(0, 0, 0, 0)).toBe(2));',
      "",
    ].join("\n");
    const { stdout } = judged({ "src/b.ts": half, "src/b.test.ts": test, "src/a.ts": BRANCHY }, [
      "--max",
      "5",
      "src/b.ts",
      "src/a.ts",
    ]);
    assert.deepEqual(stdout.split("\n").slice(1), [
      "src/a.ts:1: Function 'branchy': score 56, complexity 7, coverage 0%",
      "src/b.ts:1: Function 'half': score 5.9, complexity 5, coverage 67%",
      "",
    ]);
  });

  test("refuses a function above the limit the gate names, never one at it", () => {
    const files = { "src/a.ts": BRANCHY };
    assert.equal(judged(files, ["--max", "56", "src/a.ts"]).status, 0);
    assert.equal(judged(files, ["src/a.ts", "--max", "55.9"]).status, 1);
  });

  test("says in one line that tests which fail leave no coverage to read, and nothing of what Vitest said", () => {
    const failing =
      'import { expect, test } from "vitest";\nimport "./a.ts";\n\ntest("fails", () => expect(1).toBe(2));\n';
    const { status, stdout } = judged({ "src/a.ts": BRANCHY, "src/a.test.ts": failing }, ["src/a.ts"]);
    assert.equal(stdout, "The tests did not pass: there is no coverage to read.\n");
    assert.equal(status, 1);
  });

  test("tells a missing ESLint, Vitest or coverage provider as not installed", () => {
    for (const missing of ["eslint", "vitest", "@vitest/coverage-v8"]) {
      const { status, stderr } = judged({ "src/a.ts": BRANCHY }, ["src/a.ts"], {
        tools: TOOLS.filter((tool) => tool !== missing),
      });
      assert.match(stderr, new RegExp(`Error: ${missing} is not installed in node_modules`));
      assert.equal(status, 1);
    }
  });

  test("counts a function whose comment turns the complexity rule off", () => {
    const { status } = judged({ "src/a.ts": `/* eslint-disable complexity */\n${BRANCHY}` }, ["src/a.ts"]);
    assert.equal(status, 1);
  });

  test("leaves an old function above the limit that the turn edited with no new branch", () => {
    const edited = BRANCHY.replace('"q"', '"r"');
    const { status, stdout } = judged({ "src/a.ts": edited }, ["src/a.ts"], { before: { "src/a.ts": BRANCHY } });
    assert.equal(stdout, "");
    assert.equal(status, 0);
  });

  test("refuses an old function above the limit that the turn added a branch to", () => {
    const grown = BRANCHY.replace("  return a ?", '  if (a > 3) return "w";\n  return a ?');
    const { status, stdout } = judged({ "src/a.ts": grown }, ["src/a.ts"], { before: { "src/a.ts": BRANCHY } });
    assert.match(stdout, /^src\/a\.ts:1: Function 'branchy': score 72, complexity 8, coverage 0%$/m);
    assert.equal(status, 1);
  });

  test("leaves an old function the turn moved down its file, and refuses the new one beside it", () => {
    const added = BRANCHY.replace("function branchy", "function added");
    const before = { "src/a.ts": BRANCHY };
    const moved = `import { sep } from "node:path";\n\nexport const one = sep;\n\n${BRANCHY}`;
    assert.equal(judged({ "src/a.ts": moved }, ["src/a.ts"], { before }).status, 0);
    const { stdout } = judged({ "src/a.ts": `${added}\n${BRANCHY}` }, ["src/a.ts"], { before });
    assert.deepEqual(stdout.split("\n").slice(1), [
      "src/a.ts:1: Function 'added': score 56, complexity 7, coverage 0%",
      "",
    ]);
  });

  test("refuses a renamed function, as a new one", () => {
    const renamed = BRANCHY.replace("function branchy", "function renamed");
    const { status } = judged({ "src/a.ts": renamed }, ["src/a.ts"], { before: { "src/a.ts": BRANCHY } });
    assert.equal(status, 1);
  });

  test("refuses every function above the limit given the commit with no file, as the whole check gives", () => {
    const { status, stdout } = judged({}, ["src/a.ts"], { before: { "src/a.ts": BRANCHY }, turn: emptyCommit });
    assert.match(stdout, /^src\/a\.ts:1: Function 'branchy': score 56, complexity 7, coverage 0%$/m);
    assert.equal(status, 1);
  });
});
