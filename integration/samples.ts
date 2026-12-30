// The sample projects of the catalogs: for each, a clean change that passes every gate, and a fault for each gate to
// catch. The texts are the files a turn writes.

export type Edits = Record<string, string>;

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
export type Changes = Pick<Fault, "edits" | "start" | "before" | "deletes">;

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

export const SAMPLES: Record<string, Sample> = {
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
      "tool.js": "console.log(1);\n",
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
        gate: "no-new-long-files",
        what: "a file created above the limit",
        edits: { "long.js": "console.log(1);\n".repeat(301) },
        says: /^long\.js: 301 lines, 300 allowed$/m,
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
