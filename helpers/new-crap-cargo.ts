import { existsSync, mkdtempSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { asked, crap, judge, noCoverage } from "./new-crap.ts";
import { cargo, relatedCargoTests, runCargoTests } from "./related-cargo-tests.ts";

// The score of new-crap.ts for a Cargo package: each function of the Rust files it is given, scored from the branches
// counted in its text and from the lines the related Cargo tests ran of it, as cargo-llvm-cov reports them. It prints
// the ones above the limit that the turn made so: the new ones, and the ones it added a branch to.

/** A function of a Rust file: its name, the lines it stands on, from 1, and its complexity. */
export interface RustFunction {
  name: string;
  line: number;
  endLine: number;
  complexity: number;
}

// A char literal, where a lifetime starts with the same quote: an escape, or one character, then the closing quote.
const CHAR = /^'(\\(x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^\\'])'/u;

function spaces(text: string): string {
  return text.replace(/[^\n]/g, " ");
}

// What stands for a string or a char: a word of the same length, so that what follows it still follows a value.
function value(text: string): string {
  return text.replace(/[^\n]/g, "0");
}

/**
 * The text with what is not code written over: a comment as spaces, a string or a char as zeros. Every character of
 * code stays where it stands, and every line ending too.
 */
export function codeOf(text: string): string {
  let code = "";
  let at = 0;
  const skip = (to: number, written = spaces) => {
    code += written(text.slice(at, to));
    at = to;
  };
  while (at < text.length) {
    const rest = text.slice(at);
    const raw = /^b?r(#*)"/.exec(rest);
    if (rest.startsWith("//")) {
      const end = text.indexOf("\n", at);
      skip(end === -1 ? text.length : end);
    } else if (rest.startsWith("/*")) {
      // A block comment may hold others.
      let depth = 0;
      let to = at;
      do {
        if (text.startsWith("/*", to)) (depth++, (to += 2));
        else if (text.startsWith("*/", to)) (depth--, (to += 2));
        else to++;
      } while (depth > 0 && to < text.length);
      skip(to);
    } else if (raw && !/\w/.test(text[at - 1] ?? "")) {
      const end = text.indexOf(`"${raw[1]}`, at + raw[0].length);
      skip(end === -1 ? text.length : end + 1 + (raw[1]?.length ?? 0), value);
    } else if (rest.startsWith('"')) {
      let to = at + 1;
      while (to < text.length && text[to] !== '"') to += text[to] === "\\" ? 2 : 1;
      skip(Math.min(to + 1, text.length), value);
    } else if (CHAR.test(rest)) {
      skip(at + (CHAR.exec(rest)?.[0].length ?? 1), value);
    } else {
      code += text[at];
      at++;
    }
  }
  return code;
}

// Where the body of a function ends, from the place its name ends: nothing for a function with no body, as a trait
// declares one.
function bodyOf(code: string, from: number): { start: number; end: number } | undefined {
  let nested = 0;
  let start = -1;
  for (let at = from; at < code.length && start === -1; at++) {
    const char = code[at];
    if (char === "(" || char === "[") nested++;
    else if (char === ")" || char === "]") nested--;
    else if (char === ";" && nested === 0) return undefined;
    else if (char === "{" && nested === 0) start = at;
  }
  if (start === -1) return undefined;
  let depth = 0;
  for (let at = start; at < code.length; at++) {
    if (code[at] === "{") depth++;
    else if (code[at] === "}" && --depth === 0) return { start, end: at + 1 };
  }
  return { start, end: code.length };
}

// The words after which two bars or two ampersands start an expression, where after any other they join two.
const OPENING = /\b(move|return|in|else|match|if|while|break|yield)$/;

// Whether the operator at a place joins two conditions: `a && b`, not the `&&x` of a reference to a reference, nor
// the `||` of a closure that takes nothing.
function joins(code: string, at: number): boolean {
  const before = code.slice(0, at).trimEnd();
  return /[\w)\]}?]$/.test(before) && !OPENING.test(before);
}

// One for the function, and one for each place its path can split: a condition, a loop, an arm of a match after
// the first, a condition joined to another, and an error sent back to the caller with `?`.
function complexityOf(body: string): number {
  const count = (pattern: RegExp) => [...body.matchAll(pattern)].length;
  const joined = [...body.matchAll(/&&|\|\|/g)].filter((found) => joins(body, found.index)).length;
  const arms = Math.max(0, count(/=>/g) - count(/\bmatch\b/g));
  return 1 + count(/\bif\b/g) + count(/\bwhile\b/g) + count(/\bfor\b(?!\s*<)/g) + arms + joined + count(/\?(?![\w?])/g);
}

/**
 * Every function of a Rust file that has a body, in the order they stand in it. What a function nested in another
 * holds counts for the nested one; a closure counts for the function it is written in.
 */
export function functionsOf(text: string): RustFunction[] {
  const code = codeOf(text);
  const found = [...code.matchAll(/\bfn\s+([A-Za-z_]\w*)/g)].flatMap((head) => {
    const body = bodyOf(code, head.index + head[0].length);
    return body ? [{ name: head[1] ?? "", from: head.index, ...body }] : [];
  });
  const lineAt = (at: number) => code.slice(0, at).split("\n").length;
  return found.map(({ name, from, start, end }) => {
    let body = code.slice(start, end);
    for (const inner of found) {
      if (inner.from > start && inner.end <= end) {
        body =
          body.slice(0, inner.from - start) + spaces(code.slice(inner.from, inner.end)) + body.slice(inner.end - start);
      }
    }
    return { name, line: lineAt(from), endLine: lineAt(end - 1), complexity: complexityOf(body) };
  });
}

/** For each file an lcov report names, how many times each of its lines ran. */
export function lcovOf(report: string): Map<string, Map<number, number>> {
  const files = new Map<string, Map<number, number>>();
  let lines = new Map<number, number>();
  for (const record of report.split("\n")) {
    if (record.startsWith("SF:")) {
      lines = files.get(record.slice(3)) ?? new Map();
      files.set(record.slice(3), lines);
    }
    const [, line, count] = /^DA:(\d+),(\d+)/.exec(record) ?? [];
    if (line !== undefined) lines.set(Number(line), (lines.get(Number(line)) ?? 0) + Number(count));
  }
  return files;
}

/**
 * The share of the lines of a function that ran, from 0 to 1, among the lines the report counts. The lines of a
 * function nested in it belong to the nested one. A function the report counts no line of did not run.
 */
export function coverageOf(lines: Map<number, number> | undefined, fn: RustFunction, all: RustFunction[]): number {
  if (lines === undefined) return 0;
  const nested = all.filter((other) => other !== fn && other.line >= fn.line && other.endLine <= fn.endLine);
  const counted = [...lines].filter(
    ([line]) =>
      line >= fn.line && line <= fn.endLine && !nested.some((other) => line >= other.line && line <= other.endLine),
  );
  return counted.length ? counted.filter(([, count]) => count > 0).length / counted.length : 0;
}

const TOOL = "cargo-llvm-cov";

// cargo-llvm-cov reads the coverage with two tools of LLVM, which rustup installs and a Rust of Homebrew does not:
// its LLVM is a package of its own, kept out of the PATH.
const LLVM_HOMES = ["/opt/homebrew/opt/llvm/bin", "/usr/local/opt/llvm/bin"];

/** The environment with the tools of LLVM named, where it names none and a Homebrew has them. */
export function withLlvm(env: NodeJS.ProcessEnv, exists: (path: string) => boolean): NodeJS.ProcessEnv {
  if (env.LLVM_COV !== undefined || env.LLVM_PROFDATA !== undefined) return env;
  const home = LLVM_HOMES.find((dir) => exists(join(dir, "llvm-cov")) && exists(join(dir, "llvm-profdata")));
  return home === undefined
    ? env
    : { ...env, LLVM_COV: join(home, "llvm-cov"), LLVM_PROFDATA: join(home, "llvm-profdata") };
}

// Why Cargo could not run the tests at all, where a test that fails is not such a reason.
const NO_RUN = /no such command|failed to find llvm-tools-preview/;

/** The variables cargo-llvm-cov says, one per line, each value quoted or not. */
export function saidEnv(said: string): Record<string, string> {
  const variables = [...said.matchAll(/^(\w+)=(?:'(.*)'|(.*))$/gm)];
  return Object.fromEntries(variables.map(([, name, quoted, bare]) => [name, quoted ?? bare ?? ""]));
}

/** Runs cargo-llvm-cov, and gives what it said: it throws when the tool is missing, or the ones it needs. */
async function llvmCov(args: string[], env: NodeJS.ProcessEnv) {
  const ran = await cargo(["llvm-cov", ...args], env);
  if (/no such command/.test(ran.said)) throw new Error(`${TOOL} is not installed: cargo install ${TOOL}`);
  if (NO_RUN.test(ran.said)) throw new Error(ran.said.trim());
  return ran;
}

/**
 * The environment in which a build counts the lines its programs run, as cargo-llvm-cov says it, in a folder of its
 * own beside the one of the other builds: built there, the tests leave the build of the related tests as it is.
 */
async function counting(env: NodeJS.ProcessEnv): Promise<NodeJS.ProcessEnv> {
  const { CARGO_LLVM_COV_TARGET_DIR: builds = "target" } = saidEnv((await llvmCov(["show-env"], env)).printed);
  const apart = { ...env, CARGO_TARGET_DIR: join(builds, "llvm-cov-target") };
  return { ...apart, ...saidEnv((await llvmCov(["show-env"], apart)).printed) };
}

/**
 * What the related tests ran of the package, as an lcov report, or nothing when they did not pass, with what they
 * said. With no related test, nothing ran and Cargo is not started. The tests run as the related tests do, each
 * program by itself and all at the same time, and one report is read of what they all ran.
 */
async function coverage(root: string, files: string[]): Promise<string | undefined> {
  const { targets, units } = relatedCargoTests(root, files);
  if (!targets.length && !units.length) return "";
  const env = await counting(withLlvm(process.env, existsSync));
  const output = mkdtempSync(join(tmpdir(), "gates-crap-"));
  try {
    const report = join(output, "lcov.info");
    // What an earlier run counted is removed first.
    if (!(await llvmCov(["clean", "--profraw-only"], env)).passed) return undefined;
    const ran = await runCargoTests(targets, units, env);
    if (!ran.passed) {
      // A test that fails under coverage alone is named.
      process.stdout.write(ran.said);
      return undefined;
    }
    if (!(await llvmCov(["report", "--lcov", "--output-path", report], env)).passed) return undefined;
    return readFileSync(report, "utf8");
  } finally {
    rmSync(output, { recursive: true, force: true });
  }
}

function read(root: string, file: string): string | undefined {
  try {
    return readFileSync(join(root, file), "utf8");
  } catch {
    return undefined;
  }
}

async function main(root: string, args: string[]): Promise<void> {
  const { max, turn, files } = asked(args);
  const report = await coverage(root, files);
  if (report === undefined) return noCoverage();
  const ran = lcovOf(report);
  // cargo-llvm-cov names a file by its real path.
  const home = realpathSync(root);
  const scored = files.flatMap((file) => {
    const functions = functionsOf(read(root, file) ?? "");
    return functions.map((fn) => {
      const covered = coverageOf(ran.get(join(home, file)), fn, functions);
      return { ...fn, file, covered, score: crap(fn.complexity, covered) };
    });
  });
  judge(root, turn, max, scored, (_file, text) => functionsOf(text));
}

if (import.meta.main) await main(process.cwd(), process.argv.slice(2));
