import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, test } from "node:test";

const ROOT = join(import.meta.dirname, "..");

function readJson(file: string): unknown {
  return JSON.parse(readFileSync(join(ROOT, file), "utf8"));
}

function versionOf(file: string): unknown {
  if (file.endsWith("Cargo.toml"))
    return /^\[package\]\n(?:[^[].*\n)*?version = "(.*)"$/m.exec(readFileSync(join(ROOT, file), "utf8"))?.[1];
  const manifest = readJson(file);
  if (file.endsWith("marketplace.json")) return (manifest as { plugins: { version: unknown }[] }).plugins[0]?.version;
  return (manifest as { version: unknown }).version;
}

// The hooks every agent reads, and the ones the Claude Code manifest adds.
const HOOKS = ["hooks/hooks.json", "hooks/claude.json"];

// The commands of the hooks files, as "${CLAUDE_PLUGIN_ROOT}/<file>" paths, and the modules, relative to their file.
function hookFiles(): string[] {
  return HOOKS.flatMap((file) => {
    const text = readFileSync(join(ROOT, file), "utf8");
    const commands = [...text.matchAll(/\$\{CLAUDE_PLUGIN_ROOT\}\/([^"\\\s]+)/g)].map((match) => match[1] ?? "");
    const modules = ((readJson(file) as { modules?: string[] }).modules ?? []).map((module) => join("hooks", module));
    return [...commands, ...modules];
  });
}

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
    const release = `http://releases.invalid/v${String(versionOf("package.json"))}/`;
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
        .replace("${{ needs.version.outputs.version }}", String(versionOf("package.json")))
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
    const version = String(versionOf("package.json"));
    const names = [
      "SHA256SUMS",
      `deterministic-gates-${version}-darwin-arm64`,
      `deterministic-gates-${version}-darwin-x64`,
      `deterministic-gates-${version}-linux-arm64`,
      `deterministic-gates-${version}-linux-x64`,
    ];
    assert.deepEqual([...new Set(asked)].sort(), names, "what the launcher asks for");
    assert.deepEqual(releaseAttaches().sort(), names, "what the release workflow attaches");
  });
});

describe("the manifests", () => {
  test("agree on the version: the package, the plugin for each agent, the marketplace, and the Rust engine", () => {
    const files = [
      "package.json",
      ".claude-plugin/plugin.json",
      ".codex-plugin/plugin.json",
      ".claude-plugin/marketplace.json",
      "rust/Cargo.toml",
    ];
    const versions = new Set(files.map(versionOf));
    assert.equal(versions.size, 1, `versions: ${files.map((file) => `${file} ${String(versionOf(file))}`).join(", ")}`);
  });

  test("name files that exist in the hooks", () => {
    const files = hookFiles();
    assert.ok(files.length > 0, "no ${CLAUDE_PLUGIN_ROOT} path in the hooks files");
    for (const file of files) assert.ok(existsSync(join(ROOT, file)), `${file} does not exist`);
  });

  test("start the launcher in every hook, with the words the engine takes", () => {
    const commands = HOOKS.flatMap((file) =>
      [...readFileSync(join(ROOT, file), "utf8").matchAll(/"command": (".*"),?\n/g)].map(
        (match) => JSON.parse(match[1] ?? "") as string,
      ),
    );
    const launcher = 'sh "${CLAUDE_PLUGIN_ROOT}/hooks/launcher.sh" ';
    assert.deepEqual(
      commands.map((command) => (command.startsWith(launcher) ? command.slice(launcher.length) : command)),
      ["hook session-start", "hook turn-start", "hook check", "hook session-end", "display"],
    );
  });

  test("add the Claude Code hooks through the Claude Code manifest alone", () => {
    assert.equal((readJson(".claude-plugin/plugin.json") as { hooks?: unknown }).hooks, "./hooks/claude.json");
    assert.equal((readJson(".codex-plugin/plugin.json") as { hooks?: unknown }).hooks, undefined);
  });

  test("ship what the hooks and the agents read", () => {
    const shipped = (readJson("package.json") as { files: string[] }).files;
    const needed = [
      ".claude-plugin",
      ".codex-plugin",
      "catalog",
      "hooks",
      ...hookFiles().map((file) => file.split("/")[0]),
    ];
    for (const folder of new Set(needed))
      assert.ok(shipped.includes(folder ?? ""), `${folder} is not in the files of package.json`);
  });
});
