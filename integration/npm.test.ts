import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { describe, test } from "node:test";
import { refusedByACatalogScript } from "../helpers/testing.ts";
import { packageIn } from "../scripts/npm.ts";
import { BUILD, built, folder } from "./hook-command.ts";

// The package a release publishes on npm, installed as a package manager leaves it: under node_modules, with, for
// this machine, the engine built from the sources of this folder.

/** The package under the node_modules of a project: its command, and its engine for this machine. */
function installed(): { command: string; engine: string } {
  const home = join(folder(), "node_modules/@tayomi/deterministic-gates");
  packageIn(home);
  copyFileSync(built(), join(home, "engine", BUILD));
  return { command: join(home, "bin/deterministic-gates.js"), engine: join(home, "engine", BUILD) };
}

describe("the npm package", () => {
  test("checks a repo with a gate that names a script of the catalog, with no plugin on the machine", () => {
    const { command } = installed();
    assert.match(refusedByACatalogScript([process.execPath, command]), /a\.ts: no-console 1 -> 3/);
  });

  test("says there is no engine for the platform, and exits as gates that could not run, without its build", () => {
    const { command, engine } = installed();
    rmSync(engine);
    const started = spawnSync(process.execPath, [command, "check"], { encoding: "utf8" });
    assert.match(started.stderr, /could not run: there is no engine for this platform \(\w+-\w+\)\./);
    assert.equal(started.status, 2);
  });
});
