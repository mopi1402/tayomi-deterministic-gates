import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { isRecord, parseJson, readJsonFile } from "./core/json.ts";
import { headed, packageScript } from "./core/run.ts";
import { filesAs } from "./core/snapshot.ts";

// A function with many branches that no test runs is the one a review finds ten tickets later. This scores each
// function of the files it is given, from the complexity ESLint counts and the coverage of the Vitest tests that reach
// those files, and prints the ones above the limit that the turn made so: the new ones, and the ones it added a branch
// to. An old one the turn did not make worse is the owner's business.

/** The CRAP score of a function, from its complexity and the share of it that tests ran, from 0 to 1. */
export function crap(complexity: number, coverage: number): number {
  return complexity ** 2 * (1 - coverage) ** 3 + complexity;
}

/** Where ESLint reports a function: its head, with lines and columns from 1, the end excluded. */
export interface Head {
  line: number;
  column: number;
  endLine: number;
  endColumn: number;
}

/** A place in a file, as Istanbul counts: lines from 1, columns from 0. */
interface Place {
  line: number;
  column: number;
}

interface Span {
  start: Place;
  end: Place;
}

function refuse(): never {
  throw new Error("Not an Istanbul coverage report.");
}

// Istanbul leaves out the column of a place at the end of its line.
function placeOf(value: unknown): Place {
  if (!isRecord(value) || typeof value.line !== "number") refuse();
  return { line: value.line, column: typeof value.column === "number" ? value.column : Infinity };
}

function spanOf(value: unknown): Span {
  if (!isRecord(value)) refuse();
  return { start: placeOf(value.start), end: placeOf(value.end) };
}

function recordOf(value: unknown): Record<string, unknown> {
  return isRecord(value) ? value : refuse();
}

function before(one: Place, other: Place): boolean {
  return one.line < other.line || (one.line === other.line && one.column <= other.column);
}

function holds(span: Span, place: Place): boolean {
  return before(span.start, place) && before(place, span.end);
}

/**
 * The share of the statements of a function that ran, from 0 to 1, read in what an Istanbul report holds of its file.
 * A statement of a function nested in it belongs to the nested one.
 *
 * Istanbul tells a function by its name and its body, ESLint by its head: the function of a head is the one whose
 * name-to-body stretch the head ends in, the innermost when a default value holds a function of its own. One Istanbul
 * does not know, as the initializer of a class field, is the stretch ESLint reports.
 */
export function coverageOf(file: unknown, head: Head): number {
  if (file === undefined) return 0;
  const { fnMap, statementMap, s } = recordOf(file);
  const functions = Object.values(recordOf(fnMap)).map((fn) => {
    const { decl, loc } = recordOf(fn);
    return { name: spanOf(decl).start, body: spanOf(loc) };
  });
  const reported: Span = {
    start: { line: head.line, column: head.column - 1 },
    end: { line: head.endLine, column: head.endColumn - 1 },
  };
  const own = functions
    .filter(({ name, body }) => before(name, reported.end) && before(reported.end, body.start))
    .reduce<(typeof functions)[number] | undefined>(
      (inner, fn) => (inner && before(fn.name, inner.name) ? inner : fn),
      undefined,
    )?.body;
  const body = own ?? reported;
  const nested = functions.filter((fn) => fn.body !== own && holds(body, fn.body.start));
  const counts = recordOf(s);
  const ran = Object.entries(recordOf(statementMap))
    .filter(([, statement]) => {
      const { start } = spanOf(statement);
      return holds(body, start) && !nested.some((fn) => holds(fn.body, start));
    })
    .map(([id]) => Number(counts[id]) > 0);
  return ran.length ? ran.filter(Boolean).length / ran.length : 1;
}

/** What tells a function of a file from one state of the file to another: what ESLint calls it, and its complexity. */
interface Told {
  name: string;
  complexity: number;
}

/**
 * The functions of a file the turn made what they are: the new ones, and the ones whose complexity grew. Each is paired
 * with the one of the turn start that has the same name, in the order they stand in the file.
 */
export function madeByTurn<T extends Told>(now: T[], before: Told[]): T[] {
  const held = new Map<string, number[]>();
  for (const { name, complexity } of before) held.set(name, [...(held.get(name) ?? []), complexity]);
  return now.filter(({ name, complexity }) => complexity > (held.get(name)?.shift() ?? 0));
}

/** A function as ESLint reports it: what it calls it, its complexity, and where its head stands in its file. */
interface Counted extends Head, Told {
  file: string;
}

const COMPLEXITY = /^(.+) has a complexity of (\d+)\./;

/**
 * Every function ESLint read, with its complexity, as the ESLint of the repo counts it with the config of the repo.
 * The rule is asked with a threshold of 0, so that it reports each function, and a comment cannot turn it off. ESLint
 * reads the files it is given, or the text it is given in place of one file.
 */
function counted(root: string, eslint: string, given: string[], text?: string): Counted[] {
  const ran = spawnSync(
    process.execPath,
    [eslint, "--rule", 'complexity: ["error", 0]', "--format", "json", "--no-inline-config", ...given],
    { cwd: root, encoding: "utf8", maxBuffer: Infinity, input: text },
  );
  const report = parseJson(ran.stdout);
  if (!Array.isArray(report)) throw new Error(`ESLint failed: ${ran.stderr.trim()}`);
  return report.flatMap((result: unknown) => {
    if (!isRecord(result) || typeof result.filePath !== "string" || !Array.isArray(result.messages)) return [];
    const file = relative(root, result.filePath);
    return result.messages.flatMap((message: unknown): Counted[] => {
      if (!isRecord(message) || message.ruleId !== "complexity") return [];
      const { line, column, endLine, endColumn } = message;
      const [, name, complexity] = COMPLEXITY.exec(String(message.message)) ?? [];
      if (name === undefined || typeof line !== "number" || typeof column !== "number") return [];
      if (typeof endLine !== "number" || typeof endColumn !== "number") return [];
      return [{ file, name, complexity: Number(complexity), line, column, endLine, endColumn }];
    });
  });
}

/**
 * What the tests that reach the files ran of them, as an Istanbul report by the path of each file, or nothing when
 * the tests did not pass. Vitest writes it to a temporary folder, and nothing of what it says is printed.
 */
function coverage(root: string, vitest: string, files: string[]): Record<string, unknown> | undefined {
  const output = mkdtempSync(join(tmpdir(), "gates-crap-"));
  try {
    const ran = spawnSync(
      process.execPath,
      [
        vitest,
        "related",
        ...files,
        "--run",
        "--passWithNoTests",
        "--coverage.enabled",
        "--coverage.provider=v8",
        "--coverage.reporter=json",
        `--coverage.reportsDirectory=${output}`,
      ],
      { cwd: root, stdio: "ignore" },
    );
    if (ran.status !== 0) return undefined;
    const report = readJsonFile(join(output, "coverage-final.json"));
    return isRecord(report) ? report : {};
  } finally {
    rmSync(output, { recursive: true, force: true });
  }
}

const PROVIDER = "@vitest/coverage-v8";

function notInstalled(name: string): never {
  throw new Error(`${name} is not installed in node_modules: install the dependencies of the repo.`);
}

function installed(root: string, name: string): string {
  return packageScript(root, name) ?? notInstalled(name);
}

/** The limit of Crap4j, the first tool of the authors of the score. */
const MAX = 30;
const MAX_OPTION = "--max";

/** What a gate of the score is given: the limit, the commit of the turn start, and the files. */
export function asked(args: string[]): { max: number; turn: string; files: string[] } {
  const option = args.indexOf(MAX_OPTION);
  const max = option === -1 ? MAX : Number(args[option + 1]);
  if (Number.isNaN(max)) throw new Error(`${MAX_OPTION} takes a number.`);
  const [turn = "HEAD", ...files] = option === -1 ? args : [...args.slice(0, option), ...args.slice(option + 2)];
  return { max, turn, files };
}

/** A function with its score, and what the score is made of. */
interface Scored extends Told {
  file: string;
  line: number;
  covered: number;
  score: number;
}

/**
 * Prints the functions above the limit that the turn made so, and fails when there is one. Only a file with a
 * function above the limit is read as the turn started, by the given reading of its text: a handful of files.
 */
export function judge(
  root: string,
  turn: string,
  max: number,
  scored: Scored[],
  told: (file: string, text: string) => Told[],
): void {
  const suspects = [...new Set(scored.filter(({ score }) => score > max).map(({ file }) => file))];
  const started = filesAs(root, turn, suspects);
  const refused = suspects
    .flatMap((file, at) => {
      const text = started[at];
      return madeByTurn(
        scored.filter((fn) => fn.file === file),
        text === undefined ? [] : told(file, text),
      );
    })
    .filter(({ score }) => score > max)
    .sort((one, other) => other.score - one.score);
  if (!refused.length) return;
  const lines = refused.map(
    ({ file, line, name, score, complexity, covered }) =>
      `${file}:${line}: ${name}: score ${Math.round(score * 10) / 10}, complexity ${complexity}, coverage ${Math.round(covered * 100)}%`,
  );
  console.log(
    headed("Functions with too many branches for what their tests run: split the function, or test it.", lines),
  );
  process.exitCode = 1;
}

/** Says that the tests did not pass, so that no score can be read, and fails. */
export function noCoverage(): void {
  console.log("The tests did not pass: there is no coverage to read.");
  process.exitCode = 1;
}

function main(root: string, args: string[]): void {
  const { max, turn, files } = asked(args);
  const eslint = installed(root, "eslint");
  const vitest = installed(root, "vitest");
  // The provider has no command of its own: Vitest loads it.
  if (!existsSync(join(root, "node_modules", PROVIDER, "package.json"))) notInstalled(PROVIDER);
  const functions = counted(root, eslint, ["--", ...files.filter((file) => existsSync(join(root, file)))]);
  const report = coverage(root, vitest, files);
  if (report === undefined) return noCoverage();
  // Vitest names a file by its real path.
  const home = realpathSync(root);
  const scored = functions.map((fn) => {
    const covered = coverageOf(report[join(home, fn.file)], fn);
    return { ...fn, covered, score: crap(fn.complexity, covered) };
  });
  judge(root, turn, max, scored, (file, text) => counted(root, eslint, ["--stdin", "--stdin-filename", file], text));
}

if (import.meta.main) main(process.cwd(), process.argv.slice(2));
