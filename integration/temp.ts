import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

// A temporary folder of its own for a run of the integration tests, removed as the run ends. Each test plays turns
// on a repo of its own, and the engine keeps the reports of a repo in the temporary folder of the machine for the
// next session: without this, every run left some seventy files there that the system empties late, or never.

let own = "";

/** Run by Node before the first test file starts: the test files, and the engine they start, inherit the folder. */
export function globalSetup(): void {
  own = mkdtempSync(join(tmpdir(), "gates-integration-"));
  process.env.TMPDIR = own;
}

/** Run by Node once the last test file has ended. */
export function globalTeardown(): void {
  if (own) rmSync(own, { recursive: true, force: true });
}
