import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, test } from "node:test";
import { commitAll, tempRepo, writeFiles, writeGates } from "../helpers/testing.ts";

const ROOT = join(import.meta.dirname, "..");

const MACHINES = ["Darwin arm64", "Darwin x86_64", "Linux x86_64", "Linux aarch64"];

// The builds the Engine workflow commits: the name of a build, filled for each platform it builds.
function committed(): string[] {
  const workflow = readFileSync(join(ROOT, ".github/workflows/engine.yml"), "utf8");
  const name = /^ +BUILD: (.*)$/m.exec(workflow)?.[1] ?? "";
  return [...workflow.matchAll(/^ +- \{ system: (\w+), processor: (\w+),.*\}$/gm)].map(([, system, processor]) =>
    name.replace("${{ matrix.system }}", system ?? "").replace("${{ matrix.processor }}", processor ?? ""),
  );
}

// The build the launcher starts on each machine, in a plugin that holds those builds: each build is a script that
// says its own name, and a `uname` answers for the machine.
function started(builds: string[]): string[] {
  const plugin = mkdtempSync(join(tmpdir(), "gates-names-"));
  try {
    for (const folder of ["hooks", "engine", "bin"]) mkdirSync(join(plugin, folder));
    copyFileSync(join(ROOT, "hooks/launcher.sh"), join(plugin, "hooks/launcher.sh"));
    writeFileSync(join(plugin, "bin/uname"), '#!/bin/sh\necho "$MACHINE"\n');
    chmodSync(join(plugin, "bin/uname"), 0o755);
    for (const build of builds) {
      writeFileSync(join(plugin, "engine", build), `#!/bin/sh\necho ${build}\n`);
      chmodSync(join(plugin, "engine", build), 0o755);
    }
    return MACHINES.map((machine) =>
      execFileSync("sh", [join(plugin, "hooks/launcher.sh"), "hook", "turn-start"], {
        env: { PATH: `${join(plugin, "bin")}:/usr/bin:/bin`, MACHINE: machine },
        input: "{}",
        encoding: "utf8",
      }).trim(),
    );
  } finally {
    rmSync(plugin, { recursive: true, force: true });
  }
}

describe("the builds of the engine", () => {
  test("are committed under the names the launcher starts, one for each machine", () => {
    const builds = committed();
    assert.deepEqual([...builds].sort(), [
      "deterministic-gates-darwin-arm64",
      "deterministic-gates-darwin-x64",
      "deterministic-gates-linux-arm64",
      "deterministic-gates-linux-x64",
    ]);
    assert.deepEqual(started(builds).sort(), [...builds].sort());
  });
});

// The archive a release holds for this machine, unpacked in a folder of its own: the engine of a CI, with no plugin.
function unpacked(work: string): string {
  execFileSync("sh", [join(ROOT, ".github/archives.sh"), join(work, "archives")]);
  const machine = execFileSync("uname", ["-sm"], { encoding: "utf8" }).trim();
  const build = started(committed())[MACHINES.indexOf(machine)] ?? "";
  execFileSync("tar", ["-xzf", join(work, "archives", `${build}.tar.gz`), "-C", work]);
  return join(work, "deterministic-gates/deterministic-gates");
}

describe("the archive of a release", () => {
  test("checks a repo with a gate that names a script of the catalog, with no plugin on the machine", () => {
    const work = mkdtempSync(join(tmpdir(), "gates-archive-"));
    const repo = tempRepo();
    try {
      writeGates(repo, {
        name: "no-new-bulk-suppressions",
        severity: "error",
        files: "eslint-suppressions\\.json$",
        run: ["{engine}/helpers/bulk-suppressions.ts", "{turn}", "{files}"],
      });
      writeFiles(repo, { "eslint-suppressions.json": '{"a.ts":{"no-console":{"count":1}}}' });
      commitAll(repo, "one suppression");
      writeFiles(repo, { "eslint-suppressions.json": '{"a.ts":{"no-console":{"count":3}}}' });
      const checked = spawnSync(unpacked(work), ["check", "--since", "HEAD"], { cwd: repo, encoding: "utf8" });
      assert.match(checked.stdout, /a\.ts: no-console 1 -> 3/);
      assert.equal(checked.status, 1);
    } finally {
      for (const folder of [work, repo]) rmSync(folder, { recursive: true, force: true });
    }
  });
});
