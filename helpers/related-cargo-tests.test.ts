import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { chmodSync, rmSync } from "node:fs";
import { join } from "node:path";
import { afterEach, beforeEach, describe, test } from "node:test";
import { relatedCargoTests, runCargoTests, testsBuilt } from "./related-cargo-tests.ts";
import { tempRepo, writeFiles } from "./testing.ts";

let repo = "";

function write(files: Record<string, string>) {
  writeFiles(repo, { "Cargo.toml": '[package]\nname = "my-tool"\n', ...files });
}

// The targets and the unit tests to run, without the files no test reaches.
function related(changed: string[]) {
  const { targets, units } = relatedCargoTests(repo, changed);
  return { targets, units };
}

beforeEach(() => {
  repo = tempRepo();
});

afterEach(() => {
  rmSync(repo, { recursive: true, force: true });
});

describe("relatedCargoTests", () => {
  test("finds the test targets that use the module of a changed file, in one use or in a list of them", () => {
    write({
      "src/parse.rs": "",
      "src/print.rs": "",
      "tests/reads.rs": "use my_tool::parse::read;",
      "tests/both.rs": "use my_tool::{print::show, parse::{read, Tree}};",
      "tests/shows.rs": "use my_tool::print::show;",
      "tests/parser.rs": "use my_tool::parser::other;",
    });
    assert.deepEqual(related(["src/parse.rs"]), { targets: ["both", "reads"], units: [] });
  });

  test("counts a target named after the module, alone or before an underscore, whatever it uses", () => {
    write({
      "src/watch.rs": "",
      "tests/watch.rs": "",
      "tests/watch_delays.rs": "",
      "tests/watcher.rs": "",
    });
    assert.deepEqual(related(["src/watch.rs"]), { targets: ["watch", "watch_delays"], units: [] });
  });

  test("leaves out a target whose file the change deleted, which git still lists", () => {
    write({ "src/watch.rs": "", "tests/watch.rs": "", "tests/watch_delays.rs": "" });
    execFileSync("git", ["add", "."], { cwd: repo });
    rmSync(join(repo, "tests/watch_delays.rs"));
    assert.deepEqual(related(["src/watch.rs", "tests/watch_delays.rs"]), { targets: ["watch"], units: [] });
  });

  test("does not count a target for the module its name starts with when it is a module itself", () => {
    write({
      "src/report.rs": "",
      "src/report_cache.rs": "",
      "tests/report.rs": "",
      "tests/report_cache.rs": "",
    });
    assert.deepEqual(related(["src/report.rs"]), { targets: ["report"], units: [] });
  });

  test("counts a changed test target itself, and the targets that declare a changed shared module", () => {
    write({
      "tests/common/mod.rs": "use my_tool::parse::read;",
      "tests/one.rs": "mod common;",
      "tests/two.rs": "",
      "tests/three/main.rs": "mod common;",
    });
    assert.deepEqual(related(["tests/two.rs"]), { targets: ["two"], units: [] });
    assert.deepEqual(related(["tests/common/mod.rs"]), { targets: ["one", "three"], units: [] });
  });

  test("does not relate a target to the modules its shared module uses", () => {
    write({
      "src/parse.rs": "",
      "tests/common/mod.rs": "use my_tool::parse::read;",
      "tests/one.rs": "mod common;",
    });
    assert.deepEqual(related(["src/parse.rs"]), { targets: [], units: [] });
  });

  test("takes a file of a module folder as its top module, and the root of the library as every target", () => {
    write({
      "src/lib.rs": "",
      "src/parse/mod.rs": "",
      "src/parse/tree.rs": "",
      "tests/reads.rs": "use my_tool::parse::read;",
      "tests/other.rs": "",
    });
    assert.deepEqual(relatedCargoTests(repo, ["src/parse/tree.rs"]).targets, ["reads"]);
    assert.deepEqual(relatedCargoTests(repo, ["src/lib.rs"]).targets, ["other", "reads"]);
  });

  test("relates the program itself to the targets that start it", () => {
    write({
      "src/main.rs": "",
      "tests/cli.rs": 'let program = env!("CARGO_BIN_EXE_my-tool");',
      "tests/other.rs": "",
    });
    assert.deepEqual(relatedCargoTests(repo, ["src/main.rs"]).targets, ["cli"]);
  });

  test("names the unit tests a changed file holds by the path of its module", () => {
    write({
      "src/parse/tree.rs": "#[cfg(test)]\nmod tests {}",
      "src/parse/mod.rs": "#[cfg(test)]\nmod tests {}",
      "src/print.rs": "fn show() {}",
    });
    assert.deepEqual(related(["src/parse/tree.rs", "src/parse/mod.rs", "src/print.rs"]), {
      targets: [],
      units: ["parse::", "parse::tree::"],
    });
  });

  test("reads the name the library gives itself, where it has one", () => {
    writeFiles(repo, {
      "Cargo.toml": '[package]\nname = "my-tool"\n\n[lib]\nname = "tool"\n',
      "src/parse.rs": "",
      "tests/reads.rs": "use tool::parse::read;",
    });
    assert.deepEqual(relatedCargoTests(repo, ["src/parse.rs"]).targets, ["reads"]);
  });

  test("says which changed files no test reaches", () => {
    write({
      "src/parse.rs": "",
      "src/print.rs": "",
      "tests/reads.rs": "use my_tool::parse::read;",
    });
    assert.deepEqual(relatedCargoTests(repo, ["src/parse.rs", "src/print.rs", "build.rs"]).untested, ["src/print.rs"]);
  });
});

describe("testsBuilt", () => {
  const artifact = (kind: string, name: string, test: boolean, executable: string | null) =>
    JSON.stringify({ reason: "compiler-artifact", target: { kind: [kind], name }, profile: { test }, executable });

  test("reads in what Cargo printed the program of each test target, and the one of the unit tests with their paths", () => {
    const printed = [
      artifact("lib", "my_tool", false, null),
      artifact("bin", "my-tool", false, "/target/debug/my-tool"),
      artifact("lib", "my_tool", true, "/target/debug/deps/my_tool-1"),
      artifact("test", "reads", true, "/target/debug/deps/reads-2"),
      "   Compiling my-tool v1.0.0",
      JSON.stringify({ reason: "build-finished", success: true }),
    ].join("\n");
    assert.deepEqual(testsBuilt(printed, ["parse::"]), [
      { name: "the unit tests", program: "/target/debug/deps/my_tool-1", args: ["--quiet", "parse::"] },
      { name: "tests/reads", program: "/target/debug/deps/reads-2", args: ["--quiet"] },
    ]);
  });
});

describe("runCargoTests", () => {
  /** A `cargo` in front of the PATH that prints the files given, for a build and for `metadata`. */
  function fakeCargo(files: Record<string, string>, script: string): NodeJS.ProcessEnv {
    writeFiles(repo, { ...files, cargo: `#!/bin/sh\ncd '${repo}'\n${script}\n` });
    chmodSync(join(repo, "cargo"), 0o755);
    return { ...process.env, PATH: `${repo}:${process.env.PATH}` };
  }

  test("says the errors alone of test code that does not compile, never the messages Cargo printed for itself", async () => {
    const build = [
      'echo \'{"reason":"compiler-artifact"}\'',
      "echo 'error[E0425]: cannot find value' >&2",
      "sleep 0.2",
      'echo \'{"reason":"build-finished","success":false}\'',
      "exit 101",
    ];
    const ran = await runCargoTests(["reads"], [], fakeCargo({}, build.join("\n")));
    assert.deepEqual([ran.passed, ran.said], [false, "error[E0425]: cannot find value\n"]);
  });

  test("runs a test program with the variables of its package, as Cargo does", async () => {
    const artifact = {
      reason: "compiler-artifact",
      target: { kind: ["test"], name: "reads" },
      profile: { test: true },
      executable: join(repo, "reads"),
    };
    const packages = [{ name: "my-tool", version: "1.2.3", manifest_path: join(process.cwd(), "Cargo.toml") }];
    const files = {
      "build.json": `${JSON.stringify(artifact)}\n`,
      "metadata.json": JSON.stringify({ packages }),
      reads: '#!/bin/sh\necho "$CARGO_PKG_NAME $CARGO_PKG_VERSION $CARGO"\nexit 1\n',
    };
    const env = fakeCargo(files, 'if [ "$1" = "metadata" ]; then cat metadata.json; else cat build.json; fi');
    chmodSync(join(repo, "reads"), 0o755);
    const ran = await runCargoTests(["reads"], [], env);
    assert.deepEqual([ran.passed, ran.said], [false, `tests/reads:\nmy-tool 1.2.3 ${join(repo, "cargo")}\n`]);
  });
});
