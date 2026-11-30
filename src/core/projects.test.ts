import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, describe, test } from "node:test";
import { projectsOf } from "./projects.ts";

let root = "";

/** Writes empty files, with the folders above them. */
function files(...paths: string[]): void {
  for (const path of paths) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), "");
  }
}

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), "gates-projects-"));
});

afterEach(() => {
  rmSync(root, { recursive: true, force: true });
});

describe("the projects of the changed files", () => {
  test("are the nearest folders above them that hold the marker, each with its files relative to it", () => {
    files("api/go.mod", "api/main.go", "api/pkg/sum.go", "jobs/go.mod", "jobs/main.go");
    assert.deepEqual(projectsOf(root, "go.mod", ["jobs/main.go", "api/pkg/sum.go", "api/main.go"]), [
      { dir: "api", files: ["pkg/sum.go", "main.go"] },
      { dir: "jobs", files: ["main.go"] },
    ]);
  });

  test("tell a module nested in another from the one around it", () => {
    files("cli/go.mod", "cli/main.go", "cli/test/go.mod", "cli/test/run.go");
    assert.deepEqual(projectsOf(root, "go.mod", ["cli/main.go", "cli/test/run.go"]), [
      { dir: "cli", files: ["main.go"] },
      { dir: "cli/test", files: ["run.go"] },
    ]);
  });

  test("leave out a file with no marker above it", () => {
    files("api/go.mod", "api/main.go", "docs/tool.go", "root.go");
    assert.deepEqual(projectsOf(root, "go.mod", ["docs/tool.go", "root.go", "api/main.go"]), [
      { dir: "api", files: ["main.go"] },
    ]);
  });

  test("hold a deleted file, even when its folder went with it", () => {
    files("api/go.mod");
    assert.deepEqual(projectsOf(root, "go.mod", ["api/gone.go", "api/old/pkg/gone.go"]), [
      { dir: "api", files: ["gone.go", "old/pkg/gone.go"] },
    ]);
  });

  test("hold nothing of a module deleted with its marker", () => {
    files("api/go.mod");
    assert.deepEqual(projectsOf(root, "go.mod", ["gone/go.mod", "gone/main.go"]), []);
  });

  test("hold the marker itself, in its own folder", () => {
    files("api/go.mod");
    assert.deepEqual(projectsOf(root, "go.mod", ["api/go.mod"]), [{ dir: "api", files: ["go.mod"] }]);
  });

  test("name the root of the repo by a dot", () => {
    files("go.mod", "main.go", "pkg/sum.go");
    assert.deepEqual(projectsOf(root, "go.mod", ["main.go", "pkg/sum.go"]), [
      { dir: ".", files: ["main.go", "pkg/sum.go"] },
    ]);
  });

  test("never look for the marker above the root", () => {
    files("go.mod", "repo/main.go");
    assert.deepEqual(projectsOf(join(root, "repo"), "go.mod", ["main.go"]), []);
  });
});
