import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

// What the tests of the engine build again and again: a repo of their own, its commits, its gates, and a turn. It
// runs git by itself: every test imports this file, so a module of the engine imported here would make every test
// related to it.

export function git(repo: string, args: string[]): string {
  return execFileSync("git", args, { cwd: repo, encoding: "utf8", stdio: "pipe" }).trim();
}

/** A fresh git repo in a temporary folder, for the test to remove. */
export function tempRepo(): string {
  const repo = mkdtempSync(join(tmpdir(), "gates-test-"));
  git(repo, ["init", "--quiet", "--template="]);
  return repo;
}

/** Commits every file, with an identity git may not have on the machine. */
export function commitAll(repo: string, message: string): void {
  git(repo, ["add", "--all"]);
  git(repo, ["-c", "user.name=test", "-c", "user.email=test@test.invalid", "commit", "--quiet", "-m", message]);
}

/** Writes files in a repo, each by its path from the root, with the folders it needs. */
export function writeFiles(repo: string, files: Record<string, string>): void {
  for (const [file, text] of Object.entries(files)) {
    mkdirSync(dirname(join(repo, file)), { recursive: true });
    writeFileSync(join(repo, file), text);
  }
}

function writeGates(repo: string, ...gates: object[]): void {
  writeFileSync(join(repo, ".gates.json"), JSON.stringify({ gates }));
}

/**
 * What `check` prints, started by the command given, in a repo whose one gate names a script of the catalog and whose
 * turn adds what that script refuses: the engine as a machine with no plugin runs it. Asserts nothing but its exit.
 */
export function refusedByACatalogScript(command: string[]): string {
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
    const [file = "", ...args] = [...command, "check", "--since", "HEAD"];
    const checked = spawnSync(file, args, { cwd: repo, encoding: "utf8" });
    if (checked.status !== 1) throw new Error(`check exited with ${String(checked.status)}: ${checked.stderr}`);
    return checked.stdout;
  } finally {
    rmSync(repo, { recursive: true, force: true });
  }
}
