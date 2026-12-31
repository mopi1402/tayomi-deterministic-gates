import assert from "node:assert/strict";
import { accessSync, constants, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, describe, test } from "node:test";
import { packageIn } from "./npm.ts";

const made = mkdtempSync(join(tmpdir(), "gates-npm-test-"));
packageIn(made);
after(() => rmSync(made, { recursive: true, force: true }));

function manifestOf(folder: string): Record<string, unknown> {
  return JSON.parse(readFileSync(join(folder, "package.json"), "utf8")) as Record<string, unknown>;
}

describe("the package a release publishes on npm", () => {
  test("has the name and the version of the plugin, a command, and no script that runs at install", () => {
    const { name, version } = manifestOf(join(import.meta.dirname, ".."));
    const manifest = manifestOf(made);
    assert.deepEqual([manifest.name, manifest.version, manifest.type], [name, version, "module"]);
    assert.deepEqual(manifest.bin, { "deterministic-gates": "bin/deterministic-gates.js" });
    accessSync(join(made, "bin/deterministic-gates.js"), constants.X_OK);
    for (const field of ["scripts", "dependencies", "optionalDependencies"]) assert.equal(manifest[field], undefined);
  });

  test("holds the engine built for each platform, executable", () => {
    const builds = ["darwin-arm64", "darwin-x64", "linux-arm64", "linux-x64"].map(
      (build) => `deterministic-gates-${build}`,
    );
    assert.deepEqual(readdirSync(join(made, "engine")).sort(), builds);
    for (const build of builds) accessSync(join(made, "engine", build), constants.X_OK);
  });

  test("holds the scripts of the catalog as JavaScript, and none of their tests", () => {
    const scripts = readdirSync(join(made, "helpers"), { recursive: true, encoding: "utf8" });
    assert.ok(scripts.includes("new-clones.js") && scripts.includes(join("core", "run.js")), scripts.join(", "));
    // Node strips no type under node_modules, and a test is no part of the engine.
    assert.deepEqual(
      scripts.filter((script) => /\.ts$|\.test\.|^testing\./.test(script)),
      [],
    );
  });
});
