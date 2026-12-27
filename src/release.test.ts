import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, test } from "node:test";

const ROOT = join(import.meta.dirname, "..");

// The version of the plugin, which a release is tagged with.
const { version: VERSION } = JSON.parse(readFileSync(join(ROOT, "package.json"), "utf8")) as { version: string };

// The files the launcher asks a release for on each machine: a prompt is played with an empty data folder, a
// `uname` that answers for the machine, and a `curl` that writes down the address it is given.
function launcherAsks(machines: [system: string, processor: string][]): string[] {
  const folder = mkdtempSync(join(tmpdir(), "gates-names-"));
  try {
    const asked = join(folder, "asked");
    writeFileSync(join(folder, "uname"), '#!/bin/sh\ncase $1 in -s) echo "$SYSTEM" ;; -m) echo "$PROCESSOR" ;; esac\n');
    writeFileSync(
      join(folder, "curl"),
      `#!/bin/sh\nfor word; do [ "$previous" = -o ] && : >"$word"; previous=$word; done\necho "$previous" >>"${asked}"\n`,
    );
    chmodSync(join(folder, "uname"), 0o755);
    chmodSync(join(folder, "curl"), 0o755);
    for (const [system, processor] of machines)
      execFileSync("sh", [join(ROOT, "hooks/launcher.sh"), "hook", "turn-start"], {
        env: {
          PATH: `${folder}:/usr/bin:/bin`,
          SYSTEM: system,
          PROCESSOR: processor,
          CLAUDE_PLUGIN_DATA: join(folder, "data"),
          GATES_RELEASES_URL: "http://releases.invalid",
        },
        input: "{}",
        stdio: ["pipe", "ignore", "ignore"],
      });
    const release = `http://releases.invalid/v${VERSION}/`;
    return readFileSync(asked, "utf8")
      .split("\n")
      .filter((address) => address !== "")
      .map((address) => (address.startsWith(release) ? address.slice(release.length) : address));
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

// The files the release workflow attaches: the name of a build, filled for each platform it builds, and the list
// of checksums it writes.
function releaseAttaches(): string[] {
  const workflow = readFileSync(join(ROOT, ".github/workflows/release.yml"), "utf8");
  const name = /^ +BUILD: (.*)$/m.exec(workflow)?.[1] ?? "";
  const builds = [...workflow.matchAll(/^ +- \{ system: (\w+), processor: (\w+),.*\}$/gm)].map(
    ([, system, processor]) =>
      name
        .replace("${{ needs.version.outputs.version }}", VERSION)
        .replace("${{ matrix.system }}", system ?? "")
        .replace("${{ matrix.processor }}", processor ?? ""),
  );
  const list = /^ +sha256sum .* > (\S+)$/m.exec(workflow)?.[1] ?? "";
  return [...builds, list];
}

describe("a release", () => {
  test("gets the builds and the list of checksums under the names the launcher asks for", () => {
    const asked = launcherAsks([
      ["Darwin", "arm64"],
      ["Darwin", "x86_64"],
      ["Linux", "x86_64"],
      ["Linux", "aarch64"],
    ]);
    const names = [
      "SHA256SUMS",
      `deterministic-gates-${VERSION}-darwin-arm64`,
      `deterministic-gates-${VERSION}-darwin-x64`,
      `deterministic-gates-${VERSION}-linux-arm64`,
      `deterministic-gates-${VERSION}-linux-x64`,
    ];
    assert.deepEqual([...new Set(asked)].sort(), names, "what the launcher asks for");
    assert.deepEqual(releaseAttaches().sort(), names, "what the release workflow attaches");
  });
});
