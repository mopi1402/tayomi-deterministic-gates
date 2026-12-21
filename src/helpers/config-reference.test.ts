import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, test } from "node:test";
import { emptyCommit } from "../core/snapshot.ts";
import { commitAll, git, tempRepo, writeFiles } from "../testing.ts";
import { configReference, differences, eslintOptions, normalized } from "./config-reference.ts";

// A check that runs these tests says there is no turn, through the environment they inherit: they start without it.
delete process.env.GATES_NO_TURN;

describe("differences", () => {
  test("names an option whose value changed, with the value of the reference and the one of now", () => {
    assert.deepEqual(
      differences(
        { "tsconfig.json": { strict: true, lib: ["es2024"] } },
        { "tsconfig.json": { strict: false, lib: ["es2024"] } },
      ),
      ["tsconfig.json: strict: true -> false"],
    );
  });

  test("names an option that went and one that came, the missing side told as absent", () => {
    assert.deepEqual(differences({ "tsconfig.json": { strict: true } }, { "tsconfig.json": { skipLibCheck: true } }), [
      "tsconfig.json: skipLibCheck: absent -> true",
      "tsconfig.json: strict: true -> absent",
    ]);
  });

  test("prints a value that is a list or an object as compact JSON", () => {
    assert.deepEqual(differences({ a: { paths: { "@/*": ["src/*"] } } }, { a: { paths: { "@/*": ["lib/*"] } } }), [
      'a: paths: {"@/*":["src/*"]} -> {"@/*":["lib/*"]}',
    ]);
  });

  test("finds nothing in two configs that hold the same, whatever the order of their keys", () => {
    assert.deepEqual(differences({ a: { one: { x: 1, y: 2 }, two: 2 } }, { a: { two: 2, one: { y: 2, x: 1 } } }), []);
  });

  test("names a section only one side holds, in one line", () => {
    assert.deepEqual(differences({ a: { strict: true } }, { b: { strict: true } }), [
      "a: present -> absent",
      "b: absent -> present",
    ]);
  });
});

describe("normalized", () => {
  test("sorts the keys at every depth, and takes the root of the repo out of the values that hold it", () => {
    const config = normalized("/home/me/repo", { b: { z: "/home/me/repo/dist", a: ["/home/me/repo/src"] }, a: 1 });
    assert.equal(JSON.stringify(config), '{"a":1,"b":{"a":["src"],"z":"dist"}}');
  });
});

const SCRIPT = "/engine/config-reference.ts";
const HEADING =
  "The config left its reference. Restore it, or when the change was asked for, write the reference again with `node /engine/config-reference.ts --write tsc` and waive.";

describe("configReference, with tsc", () => {
  // A repo with the tsc of the engine, a tsconfig, and the reference the helper wrote of it, all committed. The turn
  // starts there, and the helper is run once the test has acted.
  const after = (act: (repo: string) => void, words = ["tsc", "{turn}"]) => {
    const repo = tempRepo();
    try {
      const modules = resolve(import.meta.dirname, "..", "..", "node_modules");
      writeFiles(repo, {
        ".gitignore": "node_modules\n",
        "node_modules/.keep": "",
        "tsconfig.json": JSON.stringify({ compilerOptions: { noEmit: true, lib: ["es2024"] }, include: ["src"] }),
        "src/a.ts": "export const a = 1;\n",
      });
      symlinkSync(join(modules, "typescript"), join(repo, "node_modules", "typescript"));
      configReference(repo, ["--write", "tsc"], SCRIPT);
      commitAll(repo, "start");
      act(repo);
      const turn = git(repo, ["rev-parse", "HEAD"]);
      return configReference(
        repo,
        words.map((word) => (word === "{turn}" ? turn : word)),
        SCRIPT,
      );
    } finally {
      rmSync(repo, { recursive: true, force: true });
    }
  };
  const tsconfig = (repo: string, compilerOptions: object) =>
    writeFileSync(join(repo, "tsconfig.json"), JSON.stringify({ compilerOptions, include: ["src"] }));

  test("writes the reference with one line per option, and passes on the config it was written from", () => {
    let reference = "";
    const report = after((repo) => {
      reference = readFileSync(join(repo, "tsconfig.reference.json"), "utf8");
    });
    assert.equal(reference, '{\n  "tsconfig.json": {\n    "lib": ["es2024"],\n    "noEmit": true\n  }\n}\n');
    assert.equal(report, "");
  });

  test("refuses an option the turn changed, one it removed and one it added, and says what to do", () => {
    assert.equal(
      after((repo) => tsconfig(repo, { noEmit: false, skipLibCheck: true })),
      [
        HEADING,
        'tsconfig.json: lib: ["es2024"] -> absent',
        "tsconfig.json: noEmit: true -> false",
        "tsconfig.json: skipLibCheck: absent -> true",
      ].join("\n"),
    );
  });

  test("fails in one line, with the command that writes a reference, when neither the turn start nor the repo has one", () => {
    assert.equal(
      after((repo) => {
        rmSync(join(repo, "tsconfig.reference.json"));
        commitAll(repo, "no reference");
      }),
      "No reference to compare the config with: tsconfig.reference.json does not exist. Write it with `node /engine/config-reference.ts --write tsc`.",
    );
  });

  test("refuses a config the turn changed even when the turn wrote the reference again: the one of the turn start judges", () => {
    let reference = "";
    const report = after((repo) => {
      tsconfig(repo, { noEmit: false, lib: ["es2024"] });
      configReference(repo, ["--write", "tsc"], SCRIPT);
      reference = readFileSync(join(repo, "tsconfig.reference.json"), "utf8");
    });
    assert.match(reference, /"noEmit": false/);
    assert.equal(report, [HEADING, "tsconfig.json: noEmit: true -> false"].join("\n"));
  });

  test("passes at the next turn, once the reference written again is the one the turn starts with", () => {
    assert.equal(
      after((repo) => {
        tsconfig(repo, { noEmit: false, lib: ["es2024"] });
        configReference(repo, ["--write", "tsc"], SCRIPT);
        commitAll(repo, "a change the owner asked for");
      }),
      "",
    );
  });

  test("still judges a turn that deletes the reference, against the one it started with", () => {
    assert.equal(
      after((repo) => rmSync(join(repo, "tsconfig.reference.json"))),
      "",
    );
    assert.equal(
      after((repo) => {
        rmSync(join(repo, "tsconfig.reference.json"));
        tsconfig(repo, { noEmit: false, lib: ["es2024"] });
      }),
      [HEADING, "tsconfig.json: noEmit: true -> false"].join("\n"),
    );
  });

  test("compares with a first reference the turn wrote, when the turn start held none", () => {
    assert.equal(
      after((repo) => {
        rmSync(join(repo, "tsconfig.reference.json"));
        commitAll(repo, "no reference");
        tsconfig(repo, { noEmit: false, lib: ["es2024"] });
        configReference(repo, ["--write", "tsc"], SCRIPT);
      }),
      "",
    );
  });

  test("compares with the reference of the working tree when the turn is the commit with no file, as under check", () => {
    const words = ["tsc", ""];
    const report = (rewrite: boolean) =>
      after((repo) => {
        tsconfig(repo, { noEmit: false, lib: ["es2024"] });
        if (rewrite) configReference(repo, ["--write", "tsc"], SCRIPT);
        words[1] = emptyCommit(repo);
      }, words);
    assert.equal(report(true), "");
    assert.equal(report(false), [HEADING, "tsconfig.json: noEmit: true -> false"].join("\n"));
  });

  test("compares with the reference of the working tree when the engine says there is no turn, as under check --since", () => {
    const report = (rewrite: boolean) => {
      process.env.GATES_NO_TURN = "1";
      try {
        return after((repo) => {
          tsconfig(repo, { noEmit: false, lib: ["es2024"] });
          if (rewrite) configReference(repo, ["--write", "tsc"], SCRIPT);
        });
      } finally {
        delete process.env.GATES_NO_TURN;
      }
    };
    assert.equal(report(true), "");
    assert.equal(report(false), [HEADING, "tsconfig.json: noEmit: true -> false"].join("\n"));
  });

  test("reads the reference --reference names as the turn start held it too", () => {
    const words = ["--reference", "config/reference.json"];
    const report = after(
      (repo) => {
        configReference(repo, ["--write", "tsc", ...words], SCRIPT);
        commitAll(repo, "another reference");
        tsconfig(repo, { noEmit: false, lib: ["es2024"] });
        configReference(repo, ["--write", "tsc", ...words], SCRIPT);
      },
      ["tsc", "{turn}", ...words],
    );
    assert.match(report, /\ntsconfig\.json: noEmit: true -> false$/);
  });

  test("refuses a change made in a tsconfig the judged one extends", () => {
    const report = after((repo) => {
      writeFiles(repo, { "base.json": JSON.stringify({ compilerOptions: { noEmit: false } }) });
      writeFileSync(
        join(repo, "tsconfig.json"),
        JSON.stringify({ extends: "./base.json", compilerOptions: { lib: ["es2024"] }, include: ["src"] }),
      );
    });
    assert.equal(report, [HEADING, "tsconfig.json: noEmit: true -> false"].join("\n"));
  });

  test("leaves a turn that adds a source file: the files of the project are not its config", () => {
    assert.equal(
      after((repo) => writeFiles(repo, { "src/b.ts": "export const b = 2;\n" })),
      "",
    );
  });

  test("judges the tsconfig -p names against the reference --reference names, and writes that one", () => {
    const words = ["-p", "tsconfig.app.json", "--reference", "config/app.reference.json"];
    let reference = "";
    const report = after(
      (repo) => {
        writeFiles(repo, { "tsconfig.app.json": JSON.stringify({ compilerOptions: { noEmit: true } }) });
        configReference(repo, ["--write", "tsc", ...words], SCRIPT);
        reference = readFileSync(join(repo, "config/app.reference.json"), "utf8");
        writeFiles(repo, { "tsconfig.app.json": JSON.stringify({ compilerOptions: { noEmit: false } }) });
      },
      ["tsc", "{turn}", ...words],
    );
    assert.equal(reference, '{\n  "tsconfig.app.json": {\n    "noEmit": true\n  }\n}\n');
    assert.equal(
      report,
      [
        "The config left its reference. Restore it, or when the change was asked for, write the reference again with `node /engine/config-reference.ts --write tsc -p tsconfig.app.json --reference config/app.reference.json` and waive.",
        "tsconfig.app.json: noEmit: true -> false",
      ].join("\n"),
    );
  });

  test("leaves its heading out when the repo replaces the prompt of the gate", () => {
    process.env.GATES_PROMPT_REPLACED = "1";
    try {
      assert.equal(
        after((repo) => tsconfig(repo, { noEmit: false, lib: ["es2024"] })),
        "tsconfig.json: noEmit: true -> false",
      );
    } finally {
      delete process.env.GATES_PROMPT_REPLACED;
    }
  });

  test("tells a missing TypeScript as not installed", () => {
    assert.throws(
      () => after((repo) => rmSync(join(repo, "node_modules", "typescript"))),
      /^Error: typescript is not installed/,
    );
  });

  test("fails with what tsc said when it cannot print its config", () => {
    assert.throws(() => after((repo) => writeFileSync(join(repo, "tsconfig.json"), "{ nope")), /error TS\d+/);
  });

  test("refuses a reference file that holds something else", () => {
    assert.throws(
      () =>
        after((repo) => {
          writeFileSync(join(repo, "tsconfig.reference.json"), "[]");
          commitAll(repo, "not a reference");
        }),
      /tsconfig\.reference\.json is not a reference file/,
    );
  });

  test("prints its report and exits with 1 when run as a gate runs it, and prints nothing when nothing differs", () => {
    const script = resolve(import.meta.dirname, "config-reference.ts");
    const run = (repo: string) => spawnSync(process.execPath, [script, "tsc", "HEAD"], { cwd: repo, encoding: "utf8" });
    let [clean, red] = [run("."), run(".")];
    after((repo) => {
      clean = run(repo);
      tsconfig(repo, { noEmit: false, lib: ["es2024"] });
      red = run(repo);
    });
    assert.deepEqual([clean.status, clean.stdout], [0, ""]);
    assert.equal(red.status, 1);
    assert.match(
      red.stdout,
      /^The config left its reference\..*--write tsc` and waive\.\ntsconfig\.json: noEmit: true -> false\n$/,
    );
  });
});

describe("eslintOptions", () => {
  test("gives each rule its severity as a word, whatever form ESLint prints, with its options after it", () => {
    const printed = {
      rules: { a: [0], b: [1], c: [2], d: ["off"], e: "warn", f: ["error", { allow: ["warn"] }, "always"] },
    };
    assert.deepEqual(eslintOptions(printed), {
      a: "off",
      b: "warn",
      c: "error",
      d: "off",
      e: "warn",
      f: ["error", { allow: ["warn"] }, "always"],
    });
  });

  test("keeps the linter options next to the rules, and nothing of the plugins, the parser and the language", () => {
    const printed = {
      linterOptions: { reportUnusedDisableDirectives: 1 },
      rules: { eqeqeq: [2] },
      plugins: ["@", "x:x@1.0.0"],
      language: "@/js",
      languageOptions: { parser: "p@1.0.0" },
    };
    assert.deepEqual(eslintOptions(printed), {
      eqeqeq: "error",
      "linterOptions.reportUnusedDisableDirectives": 1,
    });
  });
});

describe("configReference, with eslint", () => {
  const sample = resolve(import.meta.dirname, "..", "..", "integration", "typescript");
  const HEAD_LINE =
    "The config left its reference. Restore it, or when the change was asked for, write the reference again with `node /engine/config-reference.ts --write eslint src/a.js src/a.test.js` and waive.";
  const WITNESSES = ["src/a.js", "src/a.test.js"];
  const config = (rules: object, tests: object = {}) =>
    `export default [{ files: ["**/*.js"], rules: ${JSON.stringify(rules)} }, { files: ["**/*.test.js"], rules: ${JSON.stringify(tests)} }];\n`;
  const START = config({ eqeqeq: "error", "no-console": ["warn", { allow: ["warn"] }] }, { "no-console": "off" });

  // A repo with the ESLint of the TypeScript sample, a config that tells the tests from the sources, and the
  // reference the helper wrote of two witnesses, all committed. The turn starts there. ESLint prints a rule with the
  // options it defaults to, and the linter option it sets by itself.
  const after = (act: (repo: string) => void, words = ["eslint", "HEAD", ...WITNESSES]) => {
    const repo = tempRepo();
    try {
      writeFiles(repo, {
        ".gitignore": "node_modules\n",
        "node_modules/.keep": "",
        "package.json": JSON.stringify({ type: "module" }),
        "eslint.config.js": START,
      });
      symlinkSync(join(sample, "node_modules", "eslint"), join(repo, "node_modules", "eslint"));
      configReference(repo, ["--write", "eslint", ...WITNESSES], SCRIPT);
      commitAll(repo, "start");
      act(repo);
      return configReference(repo, words, SCRIPT);
    } finally {
      rmSync(repo, { recursive: true, force: true });
    }
  };
  const eslintConfig = (repo: string, text: string) => writeFileSync(join(repo, "eslint.config.js"), text);

  test("writes a section per witness, one line per rule, for files that need not exist, and passes on it", () => {
    let reference = "";
    const report = after((repo) => {
      reference = readFileSync(join(repo, "eslint.reference.json"), "utf8");
    });
    assert.equal(
      reference,
      [
        "{",
        '  "src/a.js": {',
        '    "eqeqeq": ["error", "always"],',
        '    "linterOptions.reportUnusedDisableDirectives": 1,',
        '    "no-console": ["warn", { "allow": ["warn"] }]',
        "  },",
        '  "src/a.test.js": {',
        '    "eqeqeq": ["error", "always"],',
        '    "linterOptions.reportUnusedDisableDirectives": 1,',
        '    "no-console": ["off", { "allow": ["warn"] }]',
        "  }",
        "}",
        "",
      ].join("\n"),
    );
    assert.equal(report, "");
  });

  test("refuses a rule turned off, lowered, given other options, removed or added, under the witness it changed for", () => {
    assert.equal(
      after((repo) =>
        eslintConfig(repo, config({ "no-console": ["error", { allow: ["error"] }], curly: "warn" }, { eqeqeq: "off" })),
      ),
      [
        HEAD_LINE,
        'src/a.js: curly: absent -> ["warn","all"]',
        'src/a.js: eqeqeq: ["error","always"] -> absent',
        'src/a.js: no-console: ["warn",{"allow":["warn"]}] -> ["error",{"allow":["error"]}]',
        'src/a.test.js: curly: absent -> ["warn","all"]',
        'src/a.test.js: eqeqeq: ["error","always"] -> ["off","always"]',
        'src/a.test.js: no-console: ["off",{"allow":["warn"]}] -> ["error",{"allow":["error"]}]',
      ].join("\n"),
    );
  });

  test("refuses a change made in a file the config imports", () => {
    const report = after((repo) => {
      writeFiles(repo, { "rules.js": 'export default { eqeqeq: "warn" };\n' });
      eslintConfig(repo, `import rules from "./rules.js";\nexport default [{ files: ["**/*.js"], rules }];\n`);
    });
    assert.ok(report.split("\n").includes('src/a.js: eqeqeq: ["error","always"] -> ["warn","always"]'), report);
  });

  test("names a witness only the gate or only the reference holds", () => {
    assert.equal(
      after(() => {}, ["eslint", "HEAD", "src/a.js", "src/b.js"]),
      [
        HEAD_LINE.replace("src/a.js src/a.test.js", "src/a.js src/b.js"),
        "src/a.test.js: present -> absent",
        "src/b.js: absent -> present",
      ].join("\n"),
    );
  });

  test("fails when no witness is named, and when ESLint has no config for one, naming it", () => {
    assert.throws(() => after(() => {}, ["eslint", "HEAD"]), /Name at least one file/);
    assert.throws(
      () => after(() => {}, ["eslint", "HEAD", "src/a.js", "src/a.css"]),
      /^Error: ESLint has no config for src\/a\.css\.$/,
    );
  });

  test("tells a missing ESLint as not installed, and fails with what ESLint said when it cannot read its config", () => {
    assert.throws(
      () => after((repo) => rmSync(join(repo, "node_modules", "eslint"))),
      /^Error: eslint is not installed/,
    );
    assert.throws(() => after((repo) => eslintConfig(repo, "export default nope;\n")), /nope is not defined/);
  });
});
