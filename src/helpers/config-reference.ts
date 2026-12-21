import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { isRecord, messageOf, parseJson } from "../core/json.ts";
import { commandOf, headed, NO_TURN } from "../core/run.ts";
import { filesAs } from "../core/snapshot.ts";
import { configOf } from "./tsc.ts";

// The gates of a repo measure with the config of its tools, and an agent that weakens one makes them blind with no
// gate turning red. This compares the config a tool ends up with, once every extends and preset is applied, with a
// reference the repo commits, and prints what differs.

/** What a tool is set to, under the name of what was asked of it: the options of a tsconfig, the rules ESLint has for a file. */
export type Sections = Record<string, Record<string, unknown>>;

/** A value with its keys sorted at every depth, and each of its texts as the given function writes it. */
function sorted(value: unknown, text: (value: string) => string = (same) => same): unknown {
  if (typeof value === "string") return text(value);
  if (Array.isArray(value)) return value.map((item) => sorted(item, text));
  if (!isRecord(value)) return value;
  return Object.fromEntries(
    Object.keys(value)
      .sort()
      .map((key) => [key, sorted(value[key], text)]),
  );
}

/** A value with its keys sorted at every depth, and without the root of the repo, which differs on each machine. */
export function normalized(root: string, value: unknown): unknown {
  return sorted(value, (text) => text.split(`${root}${sep}`).join(""));
}

const ABSENT = "absent";

function printed(value: unknown): string {
  return value === undefined ? ABSENT : JSON.stringify(sorted(value));
}

/** One line per option the two do not hold alike, and one per section a single side holds. */
export function differences(reference: Sections, now: Sections): string[] {
  const names = (...records: Record<string, unknown>[]) => [...new Set(records.flatMap(Object.keys))].sort();
  return names(reference, now).flatMap((section) => {
    const [was, is] = [reference[section], now[section]];
    if (was === undefined || is === undefined)
      return [`${section}: ${was ? "present" : ABSENT} -> ${is ? "present" : ABSENT}`];
    return names(was, is).flatMap((key) => {
      const [before, after] = [printed(was[key]), printed(is[key])];
      return before === after ? [] : [`${section}: ${key}: ${before} -> ${after}`];
    });
  });
}

/** A value on one line, spaced as Prettier writes a short one, so that the format gate of a repo leaves the file. */
function onOneLine(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(onOneLine).join(", ")}]`;
  if (!isRecord(value)) return JSON.stringify(value);
  const entries = Object.entries(value).map(([key, entry]) => `${JSON.stringify(key)}: ${onOneLine(entry)}`);
  return entries.length ? `{ ${entries.join(", ")} }` : "{}";
}

/** The reference file: one line per option, so that a change of one reads as one line in a review. */
function written(sections: Sections): string {
  const blocks = Object.entries(sections).map(([section, options]) => {
    const lines = Object.entries(options).map(([key, value]) => `    ${JSON.stringify(key)}: ${onOneLine(value)}`);
    return `  ${JSON.stringify(section)}: {\n${lines.join(",\n")}\n  }`;
  });
  return `{\n${blocks.join(",\n")}\n}\n`;
}

function isSections(value: unknown): value is Sections {
  return isRecord(value) && Object.values(value).every(isRecord);
}

/** What a tool of the repo prints of its config, as JSON. A tool that fails says why, and that is what is thrown. */
function asked(root: string, tool: string, args: string[]): unknown {
  const command = commandOf(root, tool);
  if (command.missing) throw new Error(command.missing);
  const ran = spawnSync(command.file, [...command.args, ...args], { cwd: root, encoding: "utf8" });
  if (ran.status !== 0) throw new Error(`${ran.stdout}${ran.stderr}`.trim() || `${tool} failed to print its config.`);
  return parseJson(ran.stdout);
}

/** The compiler options tsc ends up with for the tsconfig the gate names, under the name of that tsconfig. */
function tscConfig(root: string, args: string[]): Sections {
  const file = configOf(root, args);
  const shown = asked(root, "typescript", ["--showConfig", "-p", file]);
  const options = isRecord(shown) && isRecord(shown.compilerOptions) ? shown.compilerOptions : {};
  return { [relative(root, file)]: options };
}

const SEVERITIES = ["off", "warn", "error"];

/** The severity of a rule as a word, which ESLint prints as a number and a config may write either way. */
function severity(level: unknown): unknown {
  return typeof level === "number" ? (SEVERITIES[level] ?? level) : level;
}

/**
 * What a config ESLint printed sets: each rule by its name, as its severity alone or followed by its options, and
 * each linter option. The plugins, the parser and the language are left: they carry versions, which change with an
 * install and not with a choice.
 */
export function eslintOptions(printed: unknown): Record<string, unknown> {
  const config = isRecord(printed) ? printed : {};
  const rules = Object.entries(isRecord(config.rules) ? config.rules : {}).map(([rule, entry]) => {
    const [level, ...options] = Array.isArray(entry) ? entry : [entry];
    return [rule, options.length ? [severity(level), ...options] : severity(level)];
  });
  const linter = Object.entries(isRecord(config.linterOptions) ? config.linterOptions : {}).map(([option, value]) => [
    `linterOptions.${option}`,
    value,
  ]);
  return Object.fromEntries([...rules, ...linter]);
}

/** The config ESLint ends up with for each witness the gate names: it answers for a path, whether a file is there or not. */
function eslintConfig(root: string, witnesses: string[]): Sections {
  if (!witnesses.length) throw new Error("Name at least one file whose ESLint config is judged, such as src/index.ts.");
  return Object.fromEntries(
    witnesses.map((witness) => {
      const printed = asked(root, "eslint", ["--print-config", witness]);
      // ESLint prints undefined, and succeeds, for a file no config matches.
      if (!isRecord(printed)) throw new Error(`ESLint has no config for ${witness}.`);
      return [witness, eslintOptions(printed)];
    }),
  );
}

interface Tool {
  /** Where its reference is when the gate names none. */
  reference: string;
  config: (root: string, args: string[]) => Sections;
}

const TOOLS: Record<string, Tool> = {
  tsc: { reference: "tsconfig.reference.json", config: tscConfig },
  eslint: { reference: "eslint.reference.json", config: eslintConfig },
};

/**
 * The reference a turn is judged with: the file as the turn started with it, so that an agent that changes the config
 * and writes the reference again in the same turn approves nothing. A turn that started with none has nothing to
 * protect, and a check judges no turn, whatever commit it is given: the file of the working tree is then the one.
 */
function referenceText(root: string, turn: string, reference: string): string | undefined {
  const started = process.env[NO_TURN] ? undefined : filesAs(root, turn, [reference])[0];
  if (started !== undefined) return started;
  try {
    return readFileSync(join(root, reference), "utf8");
  } catch {
    return undefined;
  }
}

const USAGE =
  "Usage: config-reference.ts [--write] tsc <turn> [-p <tsconfig>] [--reference <file>], or config-reference.ts [--write] eslint <turn> <file>... [--reference <file>]. No <turn> with --write.";

/** The value of an option among the words, and the words without it. */
function taken(words: string[], option: string): { value?: string; rest: string[] } {
  const at = words.indexOf(option);
  const value = at === -1 ? undefined : words[at + 1];
  return value === undefined
    ? { rest: words }
    : { value, rest: words.filter((_, index) => index !== at && index !== at + 1) };
}

/**
 * Compares the config a tool of the repo ends up with to its reference, and gives the report of what differs, or
 * nothing when nothing does. With --write first, it writes the reference from the config instead, and judges nothing.
 * The script is this helper, as the report names it in the command that writes a reference.
 */
export function configReference(root: string, words: string[], script: string): string {
  const write = words[0] === "--write";
  // A turn is given to judge with, and none to write.
  const [name, ...own] = words.slice(write ? 1 : 0);
  const tool = TOOLS[name ?? ""];
  if (tool === undefined) throw new Error(USAGE);
  const given = write ? own : own.slice(1);
  const { value: reference = tool.reference, rest } = taken(given, "--reference");
  const now = normalized(root, tool.config(root, rest)) as Sections;
  if (write) {
    mkdirSync(dirname(join(root, reference)), { recursive: true });
    writeFileSync(join(root, reference), written(now));
    return "";
  }
  const command = `node ${[script, "--write", name, ...given].join(" ")}`;
  const text = referenceText(root, own[0] ?? "", reference);
  if (text === undefined)
    return `No reference to compare the config with: ${reference} does not exist. Write it with \`${command}\`.`;
  const held = parseJson(text);
  if (!isSections(held)) throw new Error(`${reference} is not a reference file. Write it again with \`${command}\`.`);
  const found = differences(held, now);
  if (!found.length) return "";
  const heading = `The config left its reference. Restore it, or when the change was asked for, write the reference again with \`${command}\` and waive.`;
  return headed(heading, found);
}

if (import.meta.main) {
  try {
    const report = configReference(process.cwd(), process.argv.slice(2), process.argv[1] ?? "");
    if (report) {
      console.log(report);
      process.exitCode = 1;
    }
  } catch (error) {
    // What is wrong, without the stack of this script around it.
    console.log(messageOf(error));
    process.exitCode = 1;
  }
}
