import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, test } from "node:test";

const ROOT = join(import.meta.dirname, "..");

function readJson(file: string): unknown {
  return JSON.parse(readFileSync(join(ROOT, file), "utf8"));
}

function versionOf(file: string): unknown {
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

describe("the manifests", () => {
  test("agree on the version: the package, the plugin for each agent, and the marketplace", () => {
    const files = [
      "package.json",
      ".claude-plugin/plugin.json",
      ".codex-plugin/plugin.json",
      ".claude-plugin/marketplace.json",
    ];
    const versions = new Set(files.map(versionOf));
    assert.equal(versions.size, 1, `versions: ${files.map((file) => `${file} ${String(versionOf(file))}`).join(", ")}`);
  });

  test("name files that exist in the hooks", () => {
    const files = hookFiles();
    assert.ok(files.length > 0, "no ${CLAUDE_PLUGIN_ROOT} path in the hooks files");
    for (const file of files) assert.ok(existsSync(join(ROOT, file)), `${file} does not exist`);
  });

  test("start the link to the engine in every hook, then the launcher, with the words the engine takes", () => {
    const commands = HOOKS.flatMap((file) =>
      [...readFileSync(join(ROOT, file), "utf8").matchAll(/"command": (".*"),?\n/g)].map(
        (match) => JSON.parse(match[1] ?? "") as string,
      ),
    );
    const words = ["hook session-start", "hook turn-start", "hook check", "hook session-end", "display"];
    const link = 'export GATES_PLUGIN_ROOT="${CLAUDE_PLUGIN_ROOT}"; e="${CLAUDE_PLUGIN_DATA:-$PLUGIN_DATA}/current"';
    const launcher = 'exec sh "${CLAUDE_PLUGIN_ROOT}/hooks/launcher.sh"';
    assert.deepEqual(
      commands,
      words.map((taken) => `${link}; [ -x "$e" ] && exec "$e" ${taken}; ${launcher} ${taken}`),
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
