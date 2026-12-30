import { spawn } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { onPath, packageEnv } from "./core/cargo-env.ts";
import { listFiles } from "./core/snapshot.ts";

// The Cargo tests that a change can break, where `cargo test` alone runs them all: the test targets under tests/ that
// use the module of a changed file or are named after it, and the unit tests a changed file holds. A target counts
// for the modules its own file names, not for the ones a module shared between targets names: that one is the
// support of every test, and would relate each of them to all it touches.

/** Fails on a changed file no test reaches, which the related tests alone pass in silence. */
const REQUIRE_TESTS = "--require-tests";

export interface Related {
  /** The test targets to run, by name, in order. */
  targets: string[];
  /** The unit tests to run, each as the path of a module that every one of its tests starts with. */
  units: string[];
  /** The changed files of the library or the program that neither a target nor a unit test reaches. */
  untested: string[];
}

function read(root: string, file: string): string {
  try {
    return readFileSync(join(root, file), "utf8");
  } catch {
    return "";
  }
}

// The name the code of the tests uses for the library: the one of [lib] where it has one, or the one of the package,
// with the hyphens Rust reads as underscores.
function crateOf(manifest: string): string {
  const named = (section: string) => new RegExp(`^\\[${section}\\][^[]*?^name\\s*=\\s*"([^"]+)"`, "ms").exec(manifest);
  return (named("lib") ?? named("package"))?.[1]?.replaceAll("-", "_") ?? "";
}

// A test target by its name: a file of tests/, or a folder of it with a main.rs.
function targetsOf(files: string[]): Map<string, string> {
  const targets = new Map<string, string>();
  for (const file of files) {
    const name = /^tests\/([^/]+)\.rs$/.exec(file)?.[1] ?? /^tests\/([^/]+)\/main\.rs$/.exec(file)?.[1];
    if (name !== undefined) targets.set(name, file);
  }
  return targets;
}

// The top module of a file of the library, and the path of its own module: nothing for the roots.
function moduleOf(file: string): { top: string; path: string } | undefined {
  const parts = /^src\/(.+)\.rs$/.exec(file)?.[1]?.split("/");
  if (!parts || ["lib", "main"].includes(parts.join("/"))) return undefined;
  if (parts.at(-1) === "mod") parts.pop();
  const [top] = parts;
  return top === undefined ? undefined : { top, path: parts.join("::") };
}

// Whether the text of a target uses a module of the library: in a use of its own, or in a list of them.
function uses(text: string, crate: string, module: string): boolean {
  return new RegExp(`\\b${crate}::(${module}\\b|\\{[^;]*\\b${module}\\b)`).test(text);
}

// Whether a target is named after a module: by its name alone, or before an underscore where the target is not
// a module itself, as report_cache is beside report.
function namedAfter(target: string, module: string, modules: Set<string>): boolean {
  return target === module || (target.startsWith(`${module}_`) && !modules.has(target));
}

function reaches(target: string, text: string, crate: string, file: string, modules: Set<string>): boolean {
  if (file === "src/lib.rs") return true;
  if (file === "src/main.rs") return text.includes("CARGO_BIN_EXE_");
  const module = moduleOf(file);
  if (module !== undefined) {
    return namedAfter(target, module.top, modules) || uses(text, crate, module.top);
  }
  // A module shared between targets: tests/common/mod.rs, or tests/common.rs beside a target folder.
  const shared = /^tests\/([^/]+)\//.exec(file)?.[1];
  return shared !== undefined && shared !== target && new RegExp(`^\\s*mod\\s+${shared}\\s*;`, "m").test(text);
}

/** What to run for the changed files, in the package of the given folder. */
export function relatedCargoTests(root: string, changed: string[]): Related {
  const crate = crateOf(read(root, "Cargo.toml"));
  // Git still lists a file the change deleted: it is no target any more, and holds no module.
  const files = listFiles(root).filter((file) => existsSync(join(root, file)));
  const targets = targetsOf(files);
  const modules = new Set(files.flatMap((file) => moduleOf(file)?.top ?? []));
  const texts = new Map([...targets].map(([name, file]) => [name, read(root, file)]));
  const related = new Set<string>();
  const units = new Set<string>();
  const untested: string[] = [];
  for (const file of changed) {
    const reached = [...targets].filter(
      ([name, own]) => own === file || reaches(name, texts.get(name) ?? "", crate, file, modules),
    );
    for (const [name] of reached) related.add(name);
    const module = moduleOf(file);
    const tested = module !== undefined && /#\[(cfg\(test\)|test)\]/.test(read(root, file));
    if (tested) units.add(`${module.path}::`);
    if (file.startsWith("src/") && !reached.length && !tested) untested.push(file);
  }
  return { targets: [...related].sort(), units: [...units].sort(), untested };
}

/** What a program said, and whether it passed: all it said, what it printed alone, and its errors alone. */
interface Ran {
  passed: boolean;
  said: string;
  printed: string;
  errors: string;
}

/** Runs a program in the folder of the process, and gives what it said once it is over. */
function run(program: string, args: string[], env: NodeJS.ProcessEnv): Promise<Ran> {
  return new Promise((done) => {
    const child = spawn(program, args, { stdio: ["ignore", "pipe", "pipe"], env });
    let said = "";
    let printed = "";
    let errors = "";
    child.stdout.on("data", (chunk) => {
      said += chunk;
      printed += chunk;
    });
    child.stderr.on("data", (chunk) => {
      said += chunk;
      errors += chunk;
    });
    child.on("error", (error) => done({ passed: false, said: `${error.message}\n`, printed, errors }));
    child.on("close", (status) => done({ passed: status === 0, said, printed, errors }));
  });
}

/** Runs Cargo in the folder of the process, and gives what it said once it is over. */
export function cargo(args: string[], env = process.env): Promise<Ran> {
  return run("cargo", args, env);
}

/** A test program Cargo built, with the name its failures are told under and the arguments it runs with. */
export interface Test {
  name: string;
  program: string;
  args: string[];
}

/**
 * The test programs a build left, read in the messages Cargo printed as JSON: each as Cargo built it, the one of the unit tests
 * running the tests of the given module paths alone. A line that is no message is not read.
 */
export function testsBuilt(printed: string, units: string[]): Test[] {
  const tests: Test[] = [];
  for (const line of printed.split("\n")) {
    if (!line.startsWith("{")) continue;
    const { reason, target, profile, executable } = JSON.parse(line);
    if (reason !== "compiler-artifact" || !profile?.test || typeof executable !== "string") continue;
    if (target.kind.includes("test"))
      tests.push({ name: `tests/${target.name}`, program: executable, args: ["--quiet"] });
    if (target.kind.includes("lib"))
      tests.push({ name: "the unit tests", program: executable, args: ["--quiet", ...units] });
  }
  return tests;
}

/**
 * Builds the test targets and the unit tests with one Cargo, then runs each test program by itself, all at the same
 * time: Cargo runs the targets of one command one after the other, and a target is a program that shares nothing with
 * the next. No second Cargo runs meanwhile: each one leaves the program of the package anew as it starts, and a test
 * that starts that program at that instant does not find it. Code that does not compile is said once, by its errors
 * alone: what Cargo printed is the messages it wrote for this script. What a program said is given only when its tests
 * did not pass.
 */
export async function runCargoTests(targets: string[], units: string[], env = process.env): Promise<Ran> {
  const all = [...targets.flatMap((target) => ["--test", target]), ...(units.length ? ["--lib"] : [])];
  if (!all.length) return { passed: true, said: "", printed: "", errors: "" };
  const built = await cargo(["test", "--quiet", "--no-run", "--message-format=json-render-diagnostics", ...all], env);
  if (!built.passed) return { ...built, said: built.errors };
  // Cargo gives a test the folder of its package, which the tests read their fixtures from, and what it knows of it.
  const told = await cargo(["metadata", "--no-deps", "--format-version", "1"], env);
  const around = { ...env, ...packageEnv(told.printed, process.cwd(), onPath("cargo", env.PATH)) };
  const tests = testsBuilt(built.printed, units);
  const ran = await Promise.all(tests.map(({ program, args }) => run(program, args, around)));
  const failed = ran.flatMap(({ passed, said }, at) => (passed ? [] : [`${tests[at]?.name}:\n${said}`]));
  return { passed: !failed.length, said: failed.join(""), printed: "", errors: "" };
}

async function main(args: string[]): Promise<void> {
  const requireTests = args.includes(REQUIRE_TESTS);
  const { targets, units, untested } = relatedCargoTests(
    process.cwd(),
    args.filter((arg) => arg !== REQUIRE_TESTS),
  );
  if (requireTests) {
    for (const file of untested) console.log(`No test reaches ${file}: write one that uses its module.`);
    if (untested.length) process.exitCode = 1;
  }
  const { passed, said } = await runCargoTests(targets, units);
  process.stdout.write(said);
  if (!passed) process.exitCode = 1;
}

if (import.meta.main) await main(process.argv.slice(2));
