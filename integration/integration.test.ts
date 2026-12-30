import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import {
  chmodSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { homedir, tmpdir } from "node:os";
import { basename, delimiter, join } from "node:path";
import { describe, test } from "node:test";
import { stripVTControlCharacters } from "node:util";
import { CATALOG_DIR, type Entry, readCatalogs } from "../scripts/catalog.ts";
import { hook } from "./hook-command.ts";

// Each sample project is checked with the gates of its catalog, by the plugin as it is in this folder: the test
// plays the agent, with the events Claude Code and Codex send, each to the command its hook declares. A clean change
// passes every gate, and each gate catches the fault written for it. A sample never depends on the engine.

type Edits = Record<string, string>;

interface Fault {
  gate: string;
  what: string;
  edits: Edits;
  /** The project as the session finds it, before any turn. */
  start?: Edits;
  /** A turn before the one with the fault, in the same project, such as for a watch that keeps its state. */
  before?: Edits;
  /** The files the turn deletes. */
  deletes?: string[];
  /** What the report of the gate says, when the header alone could come from another failure. */
  says?: RegExp;
  /** What the report of the gate never says, such as an old problem printed otherwise. */
  saysNot?: RegExp;
}

/** What a turn changes, and the project it changes it in. */
type Changes = Pick<Fault, "edits" | "start" | "before" | "deletes">;

interface Sample {
  clean: Edits;
  faults: Fault[];
}

const ORDER = `export function describeOrder(items: string[], total: number, currency: string): string {
  const lines: string[] = [];
  for (const item of items) {
    lines.push(\`- \${item}\`);
  }
  lines.push(\`Total: \${total.toFixed(2)} \${currency}\`);
  if (items.length === 0) {
    lines.push("No item");
  }
  if (total > 100) {
    lines.push("Free shipping");
  }
  return lines.join("\\n");
}
`;

const GRADE = `export function grade(score: number, bonus: number): string {
  if (score < 0 || bonus < 0) return "invalid";
  if (score + bonus >= 90) return "A";
  if (score + bonus >= 75) return "B";
  if (score + bonus >= 60) return "C";
  return bonus ? "D" : "E";
}
`;

const TAGS = "export function tags(k: string): string[] | undefined {\n  return k ? undefined : [k];\n}\n";
const SPREAD = (name: string) => `import { tags } from "./tags.ts";\n\nexport const ${name} = [...tags("${name}")];\n`;

const MAYBE = (name: string) => `export const ${name}: string = ["a"].find(Boolean);\n`;

const ADD = (body: string) => `export function add(a: number, b: number): number {\n  return ${body};\n}\n`;

/** A component whose template is a file of its own, which the template lint reads. */
const LOGO = `import { Component } from "@angular/core";

/** The logo of the application. */
@Component({ selector: "app-logo", templateUrl: "./logo.html" })
export class Logo {}
`;

const GREET =
  "/** A greeting by name. */\nexport function greet(name: string): string {\n  return `Hello, ${name}!`;\n}\n";

/** A badge of the card, given the default of its label input. */
const BADGE = (label: string) => `import { Component, input } from "@angular/core";

/** A count, with the label that says what it counts. */
@Component({ selector: "app-badge", template: "<span>{{ label() }} {{ count() }}</span>" })
export class Badge {
  readonly count = input(0);
  readonly label = input(${label});
}
`;

/** One more spec of add, which expects that sum of 1 and 1. */
const EXTRA_SPEC = (sum: string) =>
  `import { add } from "./add";\n\ndescribe("add", () => {\n  it("adds one", () => {\n    expect(add(1, 1)).toBe(${sum});\n  });\n});\n`;

const SAMPLES: Record<string, Sample> = {
  angular: {
    clean: {
      "src/app/add.ts": `/** The sum of two numbers. */\n${ADD("a + b")}`,
      "src/app/logo.ts": LOGO,
      "src/app/logo.html": '<img src="logo.png" alt="The logo" />\n',
      // The card's template has a strict template error from the start: moved down, it stays old.
      "src/app/card.html": '<h2>{{ title }}</h2>\n<app-badge [count]="title" />\n<app-badge [label]="title" />\n',
    },
    faults: [
      {
        gate: "tests",
        what: "a change that breaks a spec",
        edits: { "src/app/add.ts": ADD("a - b") },
        says: /^FAIL src\/app\/add\.spec\.ts > add > adds two numbers$/m,
      },
      {
        gate: "tests",
        what: "a new spec that fails, which a running ng test never finds by itself",
        // A turn first, so that the watch is past its first build when the spec is created.
        before: { "src/app/greet.ts": GREET },
        edits: {
          "src/app/extra.spec.ts": EXTRA_SPEC("3"),
        },
        says: /^FAIL src\/app\/extra\.spec\.ts > add > adds one$/m,
      },
      {
        gate: "tests",
        what: "a change that breaks a spec, in a turn that deletes another one ng test still lists",
        start: { "src/app/extra.spec.ts": EXTRA_SPEC("2") },
        // A turn first, so that the watch is past its first build when the spec is deleted.
        before: { "src/app/greet.ts": GREET },
        edits: { "src/app/add.ts": ADD("a - b") },
        deletes: ["src/app/extra.spec.ts"],
        says: /^FAIL src\/app\/add\.spec\.ts > add > adds two numbers$/m,
        saysNot: /Could not resolve|TS6053/,
      },
      {
        gate: "tests",
        what: "a build that does not compile",
        edits: { "src/app/add.ts": ADD('a + b + "1"') },
        says: /bundle generation failed[^]*TS2322/,
      },
      {
        gate: "tests",
        what: "a spec still red from the turn before, when the change reruns only another one",
        before: { "src/app/add.ts": ADD("a - b") },
        says: /^FAIL src\/app\/add\.spec\.ts > add > adds two numbers$/m,
        edits: { "src/app/greet.ts": GREET },
      },
      {
        gate: "build",
        // Made as soon as the prompt has started the watch: ng build has then read the files of the sample, and
        // does not look for changes yet. Measured: up to 200 ms after the prompt, it never rebuilds for this change.
        what: "a change made while ng build builds for the first time, which it never sees by itself",
        edits: { "src/app/add.ts": ADD('a + b + "1"') },
        says: /^## build\n[^#]*TS2322/m,
      },
      {
        gate: "build",
        what: "a template that does not compile, in a component no spec imports",
        edits: {
          "src/app/hello.ts": `import { Component, input } from "@angular/core";

/** A greeting, in a template that calls a method a string does not have. */
@Component({ selector: "app-hello", template: "<p>{{ name().toFixed(2) }}</p>" })
export class Hello {
  readonly name = input.required<string>();
}
`,
        },
        says: /^## build\n[^#]*TS2551/m,
      },
      {
        gate: "template-lint",
        what: "an image with no text for a screen reader",
        edits: {
          "src/app/logo.ts": LOGO,
          "src/app/logo.html": '<img src="logo.png" />\n',
        },
        says: /template\/alt-text/,
      },
      {
        gate: "no-new-strict-errors",
        what: "an input whose new type breaks the template of a component the turn did not change",
        edits: { "src/app/badge.ts": BADGE("0") },
        says: /^src\/app\/card\.html: error TS2322 at `<app-badge \[label\]="title" \/>`/m,
        saysNot: /\[count\]/,
      },
      {
        gate: "no-new-strict-errors",
        what: "a value that may be undefined, in the TypeScript, in the same turn as a template the compiler reads again",
        edits: {
          "src/app/greet.ts": "export function greet(name?: string): string {\n  return name;\n}\n",
          "src/app/card.html": '<h2>{{ title }}</h2>\n<app-badge [count]="title" />\n<app-badge [label]="title" />\n',
        },
        says: /^src\/app\/greet\.ts: error TS2322 at `return name;`/m,
        saysNot: /card\.html/,
      },
    ],
  },
  typescript: {
    clean: {
      "src/add.ts":
        "/** The sum of two numbers. */\nexport function add(a: number, b: number): number {\n  return a + b;\n}\n",
      "eslint-suppressions.json": "{}\n",
    },
    faults: [
      { gate: "lint", what: "an unused variable", edits: { "src/unused.ts": "const unused = 1;\n" } },
      {
        gate: "typecheck",
        what: "a string returned as a number",
        edits: { "src/add.ts": 'export function add(a: number, b: number): number {\n  return a + b + "1";\n}\n' },
      },
      {
        gate: "format",
        what: "a file Prettier would rewrite",
        edits: { "src/add.ts": "export function add(a: number, b: number): number {\n  return a+b;\n}\n" },
      },
      {
        gate: "related-tests",
        what: "a change that breaks the test of the file",
        edits: { "src/add.ts": "export function add(a: number, b: number): number {\n  return a - b;\n}\n" },
      },
      {
        gate: "related-node-tests",
        what: "a change that breaks the node:test test of the file",
        edits: { "src/add.ts": "export function add(a: number, b: number): number {\n  return a * b;\n}\n" },
      },
      {
        gate: "no-new-clones",
        what: "a function pasted twice",
        edits: { "src/first.ts": ORDER, "src/second.ts": ORDER },
      },
      {
        gate: "no-new-crap",
        what: "a new function with branches and no test",
        edits: { "src/grade.ts": GRADE },
        says: /^src\/grade\.ts:1: Function 'grade': score 56, complexity 7, coverage 0%$/m,
      },
      {
        gate: "lint-config",
        what: "a rule turned off in the ESLint config",
        edits: {
          "eslint.config.js":
            'import tseslint from "typescript-eslint";\n\nexport default tseslint.config(...tseslint.configs.recommended, {\n  rules: { "@typescript-eslint/no-explicit-any": "off" },\n});\n',
        },
        says: /^src\/index\.ts: @typescript-eslint\/no-explicit-any: "error" -> "off"$/m,
      },
      {
        gate: "typecheck-config",
        what: "a compiler option changed in the tsconfig",
        edits: {
          "tsconfig.json":
            '{\n  "compilerOptions": {\n    "target": "es2024",\n    "lib": ["es2024"],\n    "module": "nodenext",\n    "moduleResolution": "nodenext",\n    "types": ["node"],\n    "noEmit": true,\n    "allowImportingTsExtensions": true,\n    "strict": true,\n    "strictNullChecks": false,\n    "strictPropertyInitialization": false,\n    "skipLibCheck": false\n  },\n  "include": ["src"]\n}\n',
        },
        says: /^tsconfig\.json: skipLibCheck: true -> false$/m,
      },
      {
        gate: "no-new-strict-errors",
        what: "a value that may be undefined, which the project lets through with strictNullChecks off",
        edits: {
          "src/first.ts":
            "export function first(items: string[]): string {\n  return items.find((item) => item.length > 0);\n}\n",
        },
        says: /^src\/first\.ts: error TS2322 at `return items\.find\(\(item\) => item\.length > 0\);`\tType 'string \| undefined'/m,
      },
      {
        gate: "no-new-strict-errors",
        what: "a new error in a file others import, and not an old one tsc then reports in another of them",
        // tsc reports an iterated union once per type: in the first file it checks, and a watch checking again the
        // files that import a changed one checks them in another order.
        start: { "src/tags.ts": TAGS, "src/tags-a.ts": SPREAD("a"), "src/tags-b.ts": SPREAD("b") },
        edits: { "src/tags.ts": `${TAGS}\nexport const broken: Set<string> = null;\n` },
        says: /^src\/tags\.ts: error TS2322 at `export const broken: Set<string> = null;`/m,
        saysNot: /TS2488/,
      },
      {
        gate: "no-new-strict-errors",
        what: "a new error that says what an old one the turn fixed in another file said",
        start: { "src/old.ts": MAYBE("old") },
        edits: { "src/old.ts": MAYBE("old").replace(";\n", ' ?? "";\n'), "src/fresh.ts": MAYBE("fresh") },
        says: /^src\/fresh\.ts: error TS2322/m,
      },
      {
        gate: "no-new-dead-code",
        what: "an export nothing imports",
        edits: {
          "src/add.ts":
            "export function add(a: number, b: number): number {\n  return a + b;\n}\n\nexport function unused(): number {\n  return 0;\n}\n",
        },
      },
      {
        gate: "boundaries",
        what: "code that imports a test, which a rule of the repo forbids",
        edits: { "src/leak.ts": 'import "./add.test.ts";\n' },
        says: /^error not-to-test: src\/leak\.ts → src\/add\.test\.ts$/m,
      },
      {
        gate: "no-new-suppressions",
        what: "a lint rule silenced",
        edits: {
          "src/add.ts":
            "// eslint-disable-next-line no-unused-vars\nexport function add(a: number, b: number): number {\n  return a + b;\n}\n",
        },
      },
      {
        gate: "no-new-bulk-suppressions",
        what: "the violations of a rule written into the suppressions file of ESLint",
        edits: { "eslint-suppressions.json": '{ "src/add.ts": { "no-unused-vars": { "count": 1 } } }\n' },
        says: /^eslint-suppressions\.json: src\/add\.ts: no-unused-vars 0 -> 1$/m,
      },
    ],
  },
  go: {
    clean: {
      "sum.go":
        "package main\n\n// Sum adds two integers, left to right.\nfunc Sum(a, b int) int {\n\treturn a + b\n}\n",
    },
    faults: [
      {
        gate: "build",
        what: "an undefined name",
        edits: { "sum.go": "package main\n\nfunc Sum(a, b int) int {\n\treturn a + b + c\n}\n" },
      },
      {
        gate: "vet",
        what: "a string where Printf expects a number",
        edits: { "main.go": 'package main\n\nimport "fmt"\n\nfunc main() {\n\tfmt.Printf("%d\\n", "five")\n}\n' },
      },
      {
        gate: "format",
        what: "a file gofmt would rewrite",
        edits: { "sum.go": "package main\n\nfunc Sum(a, b int) int {\n\treturn a+b\n}\n" },
      },
      {
        gate: "test",
        what: "a change that breaks a test",
        edits: { "sum.go": "package main\n\nfunc Sum(a, b int) int {\n\treturn a - b\n}\n" },
      },
      { gate: "lint", what: "a function nothing calls", edits: { "unused.go": "package main\n\nfunc unused() {}\n" } },
      {
        gate: "no-new-suppressions",
        what: "a lint rule silenced",
        edits: { "sum.go": "package main\n\n//nolint:all\nfunc Sum(a, b int) int {\n\treturn a + b\n}\n" },
      },
    ],
  },
  rust: {
    clean: {
      "src/sum.rs": "/// Adds two integers, left to right.\npub fn sum(a: i32, b: i32) -> i32 {\n    a + b\n}\n",
    },
    faults: [
      {
        gate: "clippy",
        what: "a return Clippy knows a simpler form of",
        edits: { "src/sum.rs": "/// Adds two integers.\npub fn sum(a: i32, b: i32) -> i32 {\n    return a + b;\n}\n" },
        says: /needless_return/,
      },
      {
        gate: "format",
        what: "a file rustfmt would rewrite",
        edits: { "src/sum.rs": "/// Adds two integers.\npub fn sum(a:i32,b:i32)->i32{a+b}\n" },
      },
      {
        gate: "related-tests",
        what: "a change that breaks the test of its module",
        edits: { "src/sum.rs": "/// Adds two integers.\npub fn sum(a: i32, b: i32) -> i32 {\n    a - b\n}\n" },
        says: /adds_two_integers/,
      },
      {
        gate: "related-tests",
        what: "a new module no test reaches",
        edits: {
          "src/lib.rs": "pub mod double;\npub mod sum;\n",
          "src/double.rs": "/// Twice an integer.\npub fn double(a: i32) -> i32 {\n    a * 2\n}\n",
        },
        says: /^No test reaches src\/double\.rs: write one that uses its module\.$/m,
      },
      {
        gate: "no-new-crap",
        what: "a function with six branches that no test runs",
        edits: {
          "src/sum.rs": [
            "/// Adds two integers.",
            "pub fn sum(a: i32, b: i32) -> i32 {",
            "    a + b",
            "}",
            "",
            "/// The grade of a score.",
            "pub fn grade(score: i32) -> i32 {",
            "    if score > 90 {",
            "        5",
            "    } else if score > 80 {",
            "        4",
            "    } else if score > 70 {",
            "        3",
            "    } else if score > 60 {",
            "        2",
            "    } else if score > 50 {",
            "        1",
            "    } else {",
            "        0",
            "    }",
            "}",
            "",
          ].join("\n"),
        },
        says: /^src\/sum\.rs:7: grade: score 42, complexity 6, coverage 0%$/m,
      },
      {
        gate: "no-new-suppressions",
        what: "a Clippy rule silenced",
        edits: {
          "src/sum.rs":
            "/// Adds two integers.\n#[allow(clippy::needless_return)]\npub fn sum(a: i32, b: i32) -> i32 {\n    return a + b;\n}\n",
        },
      },
    ],
  },
  python: {
    clean: {
      "greet.py": 'def greet(name: str) -> str:\n    """Greet someone by name."""\n    return f"Hello, {name}!"\n',
    },
    faults: [
      {
        gate: "lint",
        what: "an unused import",
        edits: { "greet.py": 'import os\n\n\ndef greet(name: str) -> str:\n    return f"Hello, {name}!"\n' },
      },
      {
        gate: "format",
        what: "a file Ruff would reformat",
        edits: { "greet.py": 'def greet(name:str)->str:\n    return f"Hello, {name}!"\n' },
      },
      {
        gate: "no-new-suppressions",
        what: "a lint rule silenced",
        edits: {
          "greet.py": 'import os  # noqa: F401\n\n\ndef greet(name: str) -> str:\n    return f"Hello, {name}!"\n',
        },
      },
    ],
  },
  repo: {
    clean: {
      "docs/guide.md": "# Guide\n\nBack to [the sample](../README.md), and its [first lines](../README.md#sample).\n",
    },
    faults: [
      {
        gate: "secrets",
        what: "a key written in a file",
        // In pieces: whole, the key would be a secret of this repo to every scanner that reads it.
        edits: { "deploy.env": `API_KEY=${["sk_live_", "4eC39HqLyjWDarjtT1zdp7dc", "9aB2xK7Q"].join("")}\n` },
        says: /^File: +deploy\.env$/m,
        saysNot: /sk_live_/,
      },
      {
        gate: "links",
        what: "a link to a file that does not exist",
        edits: { "README.md": "# Sample\n\nSee [the guide](docs/missing.md).\n" },
        says: /Cannot find file `docs\/missing\.md`/,
      },
    ],
  },
};

function sampleDir(technology: string): string {
  return join(import.meta.dirname, technology);
}

/** A tool of a gate comes from the sample's node_modules, or from the PATH. */
function installed(technology: string, tool: string): boolean {
  if (existsSync(join(sampleDir(technology), "node_modules", tool))) return true;
  // A command of Cargo is also found in the folder Cargo installs into, on the PATH or not.
  const cargo = join(process.env.CARGO_HOME ?? join(homedir(), ".cargo"), "bin");
  return [...(process.env.PATH ?? "").split(delimiter), cargo].some((dir) => existsSync(join(dir, tool)));
}

function missingTools(technology: string, entry: Entry): string[] {
  return entry.requires.map(({ tool }) => tool).filter((tool) => !installed(technology, tool));
}

// A gate whose tool is missing fails its test, with how to install it: a test passed over in silence would let a gate
// of the catalog go untested with every check green.
function assertInstalled(technology: string, entry: Entry): void {
  const missing = entry.requires.filter(({ tool }) => missingTools(technology, entry).includes(tool));
  assert.deepEqual(
    missing.map(({ tool }) => tool),
    [],
    missing.map(({ tool, install }) => `${tool} is not installed: ${install}`).join("\n"),
  );
}

// The node_modules of a package of the sample, in the copy: its packages by a link, and each command as a script
// that starts the one of the sample, since a command pnpm writes finds its package from the folder it is in.
function installedAs(modules: string, copy: string): void {
  if (!existsSync(join(modules, ".bin"))) return;
  mkdirSync(join(copy, ".bin"), { recursive: true });
  for (const name of readdirSync(modules)) if (name !== ".bin") symlinkSync(join(modules, name), join(copy, name));
  for (const name of readdirSync(join(modules, ".bin"))) {
    writeFileSync(join(copy, ".bin", name), `#!/bin/sh\nexec "${join(modules, ".bin", name)}" "$@"\n`);
    chmodSync(join(copy, ".bin", name), 0o755);
  }
}

/** A copy of the sample as a repo of its own, with the given gates, that the agent works in. */
function project(technology: string, entries: Pick<Entry, "definition">[], start: Edits = {}, settings: object = {}) {
  const sample = sampleDir(technology);
  const root = mkdtempSync(join(tmpdir(), `gates-${technology}-`));
  cpSync(sample, root, { recursive: true, filter: (source) => basename(source) !== "node_modules" });
  for (const [file, text] of Object.entries(start)) writeFileSync(join(root, file), text);
  if (existsSync(join(sample, "node_modules"))) symlinkSync(join(sample, "node_modules"), join(root, "node_modules"));
  for (const dir of readdirSync(sample))
    installedAs(join(sample, dir, "node_modules"), join(root, dir, "node_modules"));
  writeFileSync(
    join(root, ".gates.json"),
    JSON.stringify({ ...settings, gates: entries.map(({ definition }) => definition) }),
  );
  execFileSync("git", ["init", "--quiet"], { cwd: root });
  const session = `integration-${randomUUID()}`;
  const send = (name: string, fields: object) =>
    hook({ session_id: session, cwd: root, hook_event_name: name, ...fields });
  return {
    root,
    start: () => send("SessionStart", { source: "startup" }),
    prompt: () => send("UserPromptSubmit", { prompt: "hi" }),
    edit: (edits: Edits, deletes: string[] = []) => {
      for (const [file, text] of Object.entries(edits)) writeFileSync(join(root, file), text);
      for (const file of deletes) rmSync(join(root, file));
    },
    stop: (retry = false) => send("Stop", { stop_hook_active: retry }),
    // The session ends, which stops the watches it started.
    remove: async () => {
      await send("SessionEnd", { reason: "other" });
      rmSync(root, { recursive: true, force: true });
    },
  };
}

/** One turn of the agent: prompt, edits, stop. Given edits before, a turn with them comes first, in the same project. */
async function turn(technology: string, entries: Entry[], { edits, before, start, deletes }: Changes) {
  const agent = project(technology, entries, start);
  try {
    assert.equal(await agent.start(), undefined, "the session starts");
    if (before !== undefined) {
      await agent.prompt();
      agent.edit(before);
      await agent.stop();
    }
    assert.equal(await agent.prompt(), undefined, "the turn starts");
    agent.edit(edits, deletes);
    const output = await agent.stop();
    assert.ok(output, "the stop is checked");
    return { ...output, systemMessage: stripVTControlCharacters(output.systemMessage) };
  } finally {
    await agent.remove();
  }
}

// Each turn plays in a copy of its sample, with watches of its own: the catalogs run side by side, and the turns of
// one two at a time, which keeps the tools of a catalog from crowding the machine. CI runs them one at a time: its
// machines have few cores and cold caches, and no stop waits on it.
const SIDE_BY_SIDE = !process.env.CI;

describe("the catalogs", { concurrency: SIDE_BY_SIDE }, () => {
  for (const catalog of readCatalogs(CATALOG_DIR)) {
    const sample = SAMPLES[catalog.id];
    describe(catalog.id, { concurrency: SIDE_BY_SIDE ? 2 : 1 }, () => {
      test("has a sample project, and a fault for every gate of the catalog", () => {
        assert.ok(sample, `integration/${catalog.id} is missing`);
        assert.deepEqual(
          [...new Set(sample.faults.map(({ gate }) => gate))].sort(),
          catalog.entries.map(({ gate }) => gate.name).sort(),
        );
      });
      if (sample === undefined) return;

      // The gates whose tools are installed: a turn whose gates miss a tool starts by asking for it.
      const runnable = catalog.entries.filter((entry) => !missingTools(catalog.id, entry).length);

      test("passes every gate on a clean change", async () => {
        for (const entry of catalog.entries) assertInstalled(catalog.id, entry);
        const { decision, systemMessage } = await turn(catalog.id, runnable, { edits: sample.clean });
        assert.equal(decision, undefined, systemMessage);
        assert.match(systemMessage, new RegExp(`${runnable.length}/${runnable.length} gates green`));
        assert.doesNotMatch(systemMessage, /not compared|skipped/);
      });

      for (const fault of sample.faults) {
        const entry = catalog.entries.find(({ gate }) => gate.name === fault.gate);
        test(`${fault.gate} catches ${fault.what}`, async () => {
          assert.ok(entry, `the catalog has no gate ${fault.gate}`);
          assertInstalled(catalog.id, entry);
          const { decision, reason, systemMessage } = await turn(catalog.id, runnable, fault);
          assert.equal(decision, "block", systemMessage);
          assert.match(reason ?? "", new RegExp(`^## ${fault.gate}\\n`, "m"));
          if (fault.says) assert.match(reason ?? "", fault.says);
          if (fault.saysNot) assert.doesNotMatch(reason ?? "", fault.saysNot);
        });
      }
    });
  }
});

// A repo of several Go modules, one nested in another, with none at its root, next to a folder that holds no Go: the
// gates of the Go catalog run in each module the turn touched, from its folder, and in no other place.
describe("a repo of several Go modules, with none at its root", { concurrency: SIDE_BY_SIDE ? 2 : 1 }, () => {
  const entries = readCatalogs(CATALOG_DIR).flatMap((catalog) => (catalog.id === "go" ? catalog.entries : []));
  const inEach = ["build", "vet", "test", "lint"];
  const BROKEN =
    "package main\n\nfunc main() {\n\tprintln(Double(missing))\n}\n\nfunc Double(n int) int {\n\treturn n * 2\n}\n";

  test("passes every gate on a clean change in two of them", async () => {
    for (const entry of entries) assertInstalled("go", entry);
    const { decision, systemMessage } = await turn("go-modules", entries, {
      edits: {
        "api/sum.go":
          "package main\n\n// Sum adds two integers, left to right.\nfunc Sum(a, b int) int {\n\treturn a + b\n}\n",
        "cli/test/main.go":
          'package main\n\nimport "fmt"\n\nfunc main() {\n\tfmt.Println(Double(3))\n}\n\n// Double gives twice a number.\nfunc Double(n int) int {\n\treturn n * 2\n}\n',
      },
    });
    assert.equal(decision, undefined, systemMessage);
    assert.match(systemMessage, new RegExp(`${entries.length}/${entries.length} gates green`));
    assert.doesNotMatch(systemMessage, /skipped|\[/);
  });

  test("is red on a fault in one module, the nested one, and names that module alone", async () => {
    const { decision, reason, systemMessage } = await turn("go-modules", entries, {
      edits: {
        "cli/test/main.go": BROKEN,
        "api/sum.go": "package main\n\n// Sum adds.\nfunc Sum(a, b int) int {\n\treturn a + b\n}\n",
      },
    });
    assert.equal(decision, "block", systemMessage);
    assert.match(systemMessage, /^✗ build \[cli\/test\] /m);
    assert.match(
      reason ?? "",
      /^## build\nin cli\/test, paths relative to it:\n# example\.com\/cli\/test\n\.\/main\.go:4:\d+: undefined: missing/m,
    );
    assert.doesNotMatch(reason ?? "", /in (api|cli),/);
  });

  test("lints only what the turn added, from the folder of a module", async () => {
    const { decision, reason, systemMessage } = await turn("go-modules", entries, {
      edits: { "cli/unused.go": "package main\n\nfunc unused() {}\n" },
    });
    assert.equal(decision, "block", systemMessage);
    assert.match(systemMessage, /^✗ lint \[cli\] /m);
    assert.match(reason ?? "", /^## lint\nin cli, paths relative to it:\n[^#]*unused\.go/m);
  });

  // A gate aimed at the folders the turn touched: go vet reads one package of the module, and not the others.
  const vetDirs = entries.flatMap((entry) =>
    entry.gate.name === "vet" ? [{ ...entry, definition: { ...entry.definition, run: ["go", "vet", "{dirs}"] } }] : [],
  );
  const TWICE = "package text\n\n// Twice repeats a text, once.\nfunc Twice(s string) string {\n\treturn s + s\n}\n";

  test("vets the folder the turn touched alone, given {dirs}", async () => {
    const { decision, systemMessage } = await turn("go-modules", vetDirs, {
      edits: { "api/internal/text/twice.go": TWICE },
    });
    assert.equal(decision, undefined, systemMessage);
    assert.match(systemMessage, /1\/1 gates green/);
  });

  test("is red on a fault in the folder the turn touched, given {dirs}, and names the module", async () => {
    const { decision, reason, systemMessage } = await turn("go-modules", vetDirs, {
      edits: {
        "api/internal/text/twice.go":
          'package text\n\nimport "fmt"\n\n// Twice repeats a text.\nfunc Twice(s string) string {\n\treturn fmt.Sprintf("%d", s)\n}\n',
      },
    });
    assert.equal(decision, "block", systemMessage);
    assert.match(systemMessage, /^✗ vet \[api\] /m);
    assert.match(reason ?? "", /^## vet\nin api, paths relative to it:\n[^]*internal\/text\/twice\.go:7:\d+: /m);
  });

  test("runs none of them for a change outside any module", async () => {
    const { decision, systemMessage } = await turn("go-modules", entries, {
      edits: { "docs/snippet.go": "package docs\n" },
    });
    assert.equal(decision, undefined, systemMessage);
    assert.match(
      systemMessage,
      new RegExp(`${inEach.map((name) => `- ${name}`).join("  ")}  · no matching file changed`),
    );
  });
});

// A repo of two TypeScript packages, each with its own node_modules and none at the root, as a package manager
// installs them: a gate that names tsc alone runs the one of each package the turn touched.
describe("a repo of several packages, with no node_modules at its root", { concurrency: SIDE_BY_SIDE ? 2 : 1 }, () => {
  const typecheck = {
    definition: {
      name: "typecheck",
      severity: "error",
      files: "(\\.tsx?|(^|/)tsconfig\\.json)$",
      each: "package.json",
      run: ["tsc", "--noEmit", "--pretty", "false"],
    },
  };
  const SUM = "export function sum(a: number, b: number): number {\n  return b + a;\n}\n";
  const LABEL = (count: string) => `export function label(count: number): string {\n  return ${count};\n}\n`;

  /** One turn in the sample, with what the prompt asked the agent to install. */
  async function turnIn(edits: Edits) {
    const agent = project("typescript-packages", [typecheck]);
    try {
      await agent.start();
      const asked = await agent.prompt();
      agent.edit(edits);
      const output = await agent.stop();
      assert.ok(output, "the stop is checked");
      return { ...output, asked, systemMessage: stripVTControlCharacters(output.systemMessage) };
    } finally {
      await agent.remove();
    }
  }

  test("has the tool in each package, and none at its root", () => {
    const sample = sampleDir("typescript-packages");
    for (const dir of ["api", "web"]) assert.ok(existsSync(join(sample, dir, "node_modules", ".bin", "tsc")), dir);
    assert.equal(existsSync(join(sample, "node_modules")), false);
  });

  test("passes on a clean change in both, with the tsc of each", async () => {
    const { decision, asked, systemMessage } = await turnIn({
      "api/src/sum.ts": SUM,
      "web/src/label.ts": LABEL("`${count}`"),
    });
    assert.equal(asked, undefined, "no tool is announced as missing");
    assert.equal(decision, undefined, systemMessage);
    assert.match(systemMessage, /1\/1 gates green/);
  });

  test("is red on a type fault in one package, and names that package alone", async () => {
    const { decision, reason, systemMessage } = await turnIn({
      "api/src/sum.ts": SUM,
      "web/src/label.ts": LABEL("count"),
    });
    assert.equal(decision, "block", systemMessage);
    assert.match(systemMessage, /^✗ typecheck \[web\] /m);
    assert.match(reason ?? "", /^## typecheck\nin web, paths relative to it:\nsrc\/label\.ts\(2,3\): error TS2322/m);
  });
});

// What a repo sets in its gates file reaches the agent through the hook, and the command of the gate.
describe("the settings of a repo", () => {
  test("word a send-back whole once a session, and the report of a gate", async () => {
    const entry = readCatalogs(CATALOG_DIR)
      .flatMap((catalog) => (catalog.id === "typescript" ? catalog.entries : []))
      .find(({ gate }) => gate.name === "no-new-suppressions");
    assert.ok(entry, "the catalog has no gate no-new-suppressions");
    const definition = { ...entry.definition, prompt: { replace: "Ask the owner before you silence a rule." } };
    const agent = project(
      "typescript",
      [{ ...entry, definition }],
      {},
      { prompts: { sendBack: "Never edit src/gen." } },
    );
    try {
      await agent.start();
      await agent.prompt();
      agent.edit({ "src/add.ts": "// eslint-disable-next-line no-unused-vars\nexport const add = 1;\n" });
      const first = (await agent.stop())?.reason ?? "";
      assert.match(first, /settle a question first\.\n\nNever edit src\/gen\.\n\nTo leave a gate red/);
      assert.match(first, /## no-new-suppressions\nAsk the owner before you silence a rule\.\nsrc\/add\.ts/);
      assert.doesNotMatch(first, /New rule suppressions/);
      const second = (await agent.stop(true))?.reason ?? "";
      assert.match(second, /^Gates fail again: /);
      assert.doesNotMatch(second, /Never edit src\/gen/);
      assert.match(second, /## no-new-suppressions\nAsk the owner before you silence a rule\.\nsrc\/add\.ts/);
    } finally {
      await agent.remove();
    }
  });
});

// A branch the agent checks out mid-turn brings files the turn did not write: the hook judges only the ones it did.
describe("a turn that checks out another branch", () => {
  test("is not judged on what the branch brought, only on what it wrote since", async () => {
    const lint = readCatalogs(CATALOG_DIR)
      .flatMap((catalog) => (catalog.id === "typescript" ? catalog.entries : []))
      .find(({ gate }) => gate.name === "lint");
    assert.ok(lint, "the catalog has no gate lint");
    const agent = project("typescript", [lint]);
    const git = (...args: string[]) =>
      execFileSync("git", ["-c", "user.name=test", "-c", "user.email=test@test.invalid", ...args], { cwd: agent.root });
    try {
      git("add", "--all");
      git("commit", "--quiet", "-m", "main");
      git("branch", "-M", "main");
      git("checkout", "--quiet", "-b", "feature");
      agent.edit({ "src/theirs.ts": "const theirs = 1;\n" });
      git("add", "--all");
      git("commit", "--quiet", "-m", "feature");
      git("checkout", "--quiet", "main");

      await agent.start();
      await agent.prompt();
      git("checkout", "--quiet", "feature");
      const alone = await agent.stop();
      assert.equal(alone?.decision, undefined, alone?.systemMessage);
      assert.match(stripVTControlCharacters(alone?.systemMessage ?? ""), /no file changed\nHEAD moved during the turn/);

      await agent.prompt();
      git("checkout", "--quiet", "main");
      git("checkout", "--quiet", "feature");
      agent.edit({ "src/mine.ts": "const mine = 1;\n" });
      const edited = await agent.stop();
      assert.equal(edited?.decision, "block", edited?.systemMessage);
      assert.match(edited?.reason ?? "", /src\/mine\.ts/);
      assert.doesNotMatch(edited?.reason ?? "", /src\/theirs\.ts/);
    } finally {
      await agent.remove();
    }
  });
});
