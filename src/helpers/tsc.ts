import { spawn, spawnSync } from "node:child_process";
import { statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { isRecord, parseJson } from "../core/json.ts";
import { type Command, commandOf } from "../core/run.ts";

// tsc, with the options it is given. A tsconfig that only references others, as the tsconfig.json of an Angular
// project, checks no file, and tsc says nothing of it: the gate would be green without checking anything, so it is
// refused, with the tsconfigs it references.

/** The tsconfig tsc reads: the one of -p or --project, a folder meaning its tsconfig.json, or the one of the root. */
export function configOf(root: string, args: string[]): string {
  const at = args.findIndex((arg) => arg === "-p" || arg === "--project");
  const given = at === -1 ? undefined : args[at + 1];
  if (given === undefined) return join(root, "tsconfig.json");
  const path = resolve(root, given);
  return statSync(path, { throwIfNoEntry: false })?.isDirectory() ? join(path, "tsconfig.json") : path;
}

function listed(names: string[]): string {
  return names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${names.at(-1)}` : (names[0] ?? "");
}

/**
 * What tsc says it reads from a tsconfig, or nothing when it cannot say. It is asked of tsc itself, never of the API
 * of TypeScript, which 7.0 does not have.
 */
function shownConfig(root: string, file: string): Record<string, unknown> | undefined {
  const tsc = commandOf(root, "typescript");
  const shown = spawnSync(tsc.file, [...tsc.args, "--showConfig", "-p", file], { cwd: root, encoding: "utf8" });
  const config = shown.status === 0 ? parseJson(shown.stdout) : undefined;
  return isRecord(config) ? config : undefined;
}

/** The tsconfig a reference of another names, from the folder of that other: a folder means its tsconfig.json. */
function referenced(from: string, reference: unknown): string[] {
  const path = isRecord(reference) ? reference.path : undefined;
  if (typeof path !== "string") return [];
  const file = resolve(from, path);
  return [file.endsWith(".json") ? file : join(file, "tsconfig.json")];
}

/** Why tsc, with these options, would check no file, or nothing when it checks some, or will say itself what is wrong. */
export function nothingChecked(root: string, args: string[]): string | undefined {
  const file = configOf(root, args);
  const config = shownConfig(root, file);
  if (config === undefined) return undefined;
  const references = Array.isArray(config.references) ? config.references : [];
  const files = Array.isArray(config.files) ? config.files : [];
  if (files.length || !references.length) return undefined;
  const names = references.flatMap((reference) => referenced(dirname(file), reference)).map((to) => relative(root, to));
  return `${relative(root, file)} checks no file: it only references ${listed(names)}. Add -p and the one to check to the gate's run.`;
}

/** The tsc of the repo, once it is known to check files with these options: otherwise, it says why not and exits. */
export function checkingTsc(root: string, args: string[]): Command {
  const tsc = commandOf(root, "typescript");
  const refused = tsc.missing || nothingChecked(root, args);
  if (refused) {
    console.log(refused);
    process.exit(1);
  }
  return tsc;
}

function main(root: string, args: string[]): void {
  const tsc = checkingTsc(root, args);
  const child = spawn(tsc.file, [...tsc.args, ...args], { stdio: "inherit" });
  child.on("close", (code) => process.exit(code ?? 1));
}

if (import.meta.main) main(process.cwd(), process.argv.slice(2));
