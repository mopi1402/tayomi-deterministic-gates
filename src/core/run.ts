import { execFile, execFileSync, type ExecFileException } from "node:child_process";
import { accessSync, constants, existsSync } from "node:fs";
import { availableParallelism } from "node:os";
import { delimiter, isAbsolute, join, resolve, sep } from "node:path";
import { stripVTControlCharacters } from "node:util";
import { DIRS, ENGINE_PREFIX, FILES, type Gate, isCompared, TURN } from "./config.ts";
import { isRecord, messageOf, readJsonFile } from "./json.ts";
import type { Project } from "./projects.ts";

export interface Outcome {
  name: string;
  ok: boolean;
  ms: number;
  output: string;
  report: string | undefined;
  /** Stopped for lack of time: neither green nor red, since nobody knows what it would have said. */
  timedOut?: boolean;
  /**
   * The gate did not report: its command is missing or broke, its watch stopped. It still fails the turn, since
   * nothing tells a gate the turn broke from one that broke before it, but the agent is told to repair it.
   */
  broken?: boolean;
  /** For a gate that runs in each project: the folders of the ones it failed in, the root of the repo left out. */
  projects?: string[];
  /** For a gate that runs in each project: what each of the ones it failed in said, which its output holds too. */
  blocks?: Block[];
  /** For such a gate that failed: the folders of the projects it ran out of time for, so did not judge. */
  unjudged?: string[];
}

/** What a gate said in one project, by the folder of the project: a dot for the root of the repo. */
export interface Block {
  dir: string;
  output: string;
}

/** A gate that judged the turn and found a problem, or that broke: the only kinds that send the agent back. */
export function failed(outcome: Outcome): boolean {
  return !outcome.ok && !outcome.timedOut;
}

const ENGINE = resolve(import.meta.dirname, "..", "..");
const manifest = readJsonFile(join(ENGINE, "package.json"));
/** The version of this engine: what its helpers print, so what a report holds, may change from one to the next. */
export const ENGINE_VERSION = isRecord(manifest) ? String(manifest.version) : "";
/** Where a tool is looked up: the folder its command runs in, a project under `each`, then the root of the repo. */
function homes(root: string, dir: string): string[] {
  return dir === root ? [root] : [dir, root];
}

/**
 * What a tool of a repo runs with: no colour, which some tools print anyway, and the commands of its node_modules
 * first on the PATH, as npx and the package managers run them, so that a tool finds the Node the repo pins. A tool
 * that runs in a project has the commands of that project before the ones of the root.
 */
export function toolEnv(root: string, dir = root): NodeJS.ProcessEnv {
  const bins = homes(root, dir).map((home) => join(home, "node_modules", ".bin"));
  const path = [...bins, ...(process.env.PATH ? [process.env.PATH] : [])];
  return { ...process.env, NO_COLOR: "1", FORCE_COLOR: "0", PATH: path.join(delimiter) };
}

/** The Node a script of the repo or of its packages runs on: the one the repo pins in its node_modules, as npx finds it, or the one of the engine. */
function repoNode(root: string, dir = root): string {
  const pinned = homes(root, dir).map((home) => join(home, "node_modules", ".bin", "node"));
  return pinned.find((node) => executable(node)) ?? process.execPath;
}
/** Set for a gate whose prompt the repo replaces: its command leaves out the line it would tell the agent itself. */
const PROMPT_REPLACED = "GATES_PROMPT_REPLACED";

/**
 * Set for every gate of a whole check, since a commit or not: no turn ends there, so nobody is kept from approving
 * their own change, and no waiver is read. A command that guards against the turn reads it to stand down.
 */
export const NO_TURN = "GATES_NO_TURN";

/** The report of an engine helper: its own line for the agent, unless the repo says another instead, then its list. */
export function headed(own: string, lines: string[], env = process.env): string {
  return [...(env[PROMPT_REPLACED] ? [] : [own]), ...lines].join("\n");
}

const MAX_OUTPUT_MB = 16;

/** A script of this engine: its .ts source, or the .js it is built to when the engine runs from its npm package. */
function engineScript(name: string): string {
  const file = resolve(ENGINE, name);
  return file.endsWith(".ts") && !existsSync(file) ? `${file.slice(0, -".ts".length)}.js` : file;
}

/** How a gate's command starts: the program to execute, the arguments before the gate's own, and why it may be missing. */
export interface Command {
  file: string;
  args: string[];
  missing: string;
}

// A script of the repo runs on the interpreter of its extension.
const INTERPRETERS: [RegExp, (root: string, dir: string) => string][] = [
  [/\.(ts|js|mjs)$/, repoNode],
  [/\.py$/, () => "python3"],
];

/** The script of a package of the node_modules of a folder, or nothing when the folder does not have the package. */
export function packageScript(home: string, name: string): string | undefined {
  const dir = resolve(home, "node_modules", name);
  const manifest = readJsonFile(resolve(dir, "package.json"));
  if (manifest === undefined) return undefined;
  const bin = isRecord(manifest) ? manifest.bin : undefined;
  const commands = isRecord(bin) ? bin : {};
  const script = typeof bin === "string" ? bin : (commands[name] ?? Object.values(commands)[0]);
  if (typeof script !== "string") throw new Error(`${name} has no command.`);
  return resolve(dir, script);
}

/**
 * Resolves the first word of a gate's command, in this order: a script of this engine under {engine}/, a script of the
 * repo by its extension, a package of the repo's node_modules, then a program: by its path in the repo, or by its name
 * on the PATH. For a command that runs in a project, a package and a program are looked up in the node_modules of the
 * project first, then in the ones of the root.
 */
export function commandOf(root: string, name: string, dir = root): Command {
  if (name.startsWith(ENGINE_PREFIX)) {
    return { file: process.execPath, args: [engineScript(name.slice(ENGINE_PREFIX.length))], missing: "" };
  }
  const interpreter = INTERPRETERS.find(([extension]) => extension.test(name))?.[1](root, dir);
  if (interpreter !== undefined) {
    return {
      file: interpreter,
      args: [resolve(root, name)],
      missing: `${interpreter} is not installed, and ${name} needs it.`,
    };
  }
  for (const home of homes(root, dir)) {
    const script = packageScript(home, name);
    if (script !== undefined) return { file: repoNode(root, dir), args: [script], missing: "" };
  }
  if (name.includes("/")) return { file: resolve(root, name), args: [], missing: `${name} does not exist.` };
  return {
    file: name,
    args: [],
    missing: `${name} is not installed: it is neither a package of node_modules nor a program on the PATH.`,
  };
}

// A program by its path, or by its name on the PATH, that the system would execute.
function executable(file: string, path = process.env.PATH ?? ""): boolean {
  const candidates = isAbsolute(file) ? [file] : path.split(delimiter).map((dir) => join(dir, file));
  return candidates.some((candidate) => {
    try {
      accessSync(candidate, constants.X_OK);
      return true;
    } catch {
      return false;
    }
  });
}

function missingProgram(root: string, name: string, dir = root): string | undefined {
  let command: Command;
  try {
    command = commandOf(root, name, dir);
  } catch {
    return undefined;
  }
  return command.missing && !executable(command.file, toolEnv(root, dir).PATH) ? command.missing : undefined;
}

/**
 * Why the program of a gate, or of its watch, cannot run on this machine, or nothing when they can: looked up as the
 * gate would start it, without starting it. A command the engine cannot resolve is left to the run, which reports it.
 * A gate that runs in each project misses its program only when the root and every project do: the folders of the
 * projects are asked for when the root does not have it, never before.
 */
export function missingTool(root: string, gate: Gate, projects: () => string[] = () => []): string | undefined {
  const [name = ""] = gate.run;
  const why = missingProgram(root, name);
  if (why !== undefined) {
    const found = projects().some((dir) => missingProgram(root, name, join(root, dir)) === undefined);
    return found ? undefined : why;
  }
  return gate.watch && missingProgram(root, gate.watch.run[0] ?? "");
}

export function argumentsOf(gate: Gate, files: string[], turn: string, dirs: string[] = []): string[] {
  return gate.run.slice(1).flatMap((argument) => {
    if (argument === FILES) return files;
    if (argument === DIRS) return dirs;
    return [argument.replaceAll(TURN, turn)];
  });
}

/** Whether the gate is given the changed files, where another reads the whole project. */
export function givenFiles(gate: Gate): boolean {
  return gate.run.includes(FILES);
}

/** Whether the gate is given the folders of the changed files. */
export function givenDirs(gate: Gate): boolean {
  return gate.run.includes(DIRS);
}

export function filesOf(gate: Gate, changed: string[]): string[] {
  const pattern = new RegExp(gate.files);
  return changed.filter((file) => pattern.test(file));
}

/**
 * The lines of output a turn added, less the ignored ones. With a key, a line is told by the part the key matches. A
 * line of a new key is still an old one, each line of the turn start whose key went standing for one line only: first
 * when it says the same as such a line, that problem reported elsewhere, unless the group of the key named file names
 * a file the turn changed, where the agent may have written it; then when the first group of the key, its place, is
 * the one of such a line, that problem changed where it is.
 */
export function newLines(
  before: string,
  after: string,
  ignore?: string,
  key?: string,
  changed: string[] = [],
): string[] {
  const ignored = ignore === undefined ? undefined : new RegExp(ignore);
  const keyed = key === undefined ? undefined : new RegExp(key);
  const lines = (text: string) =>
    text
      .split("\n")
      .map((line) => line.trim())
      .filter(Boolean);
  const keyOf = (line: string) => keyed?.exec(line)?.[0] ?? line;
  const placeOf = (line: string) => keyed?.exec(line)?.[1];
  const written = (line: string) => changed.includes(keyed?.exec(line)?.groups?.file ?? "");
  const restOf = (line: string) => line.replace(keyOf(line), "").trim();
  const old = lines(before);
  const now = lines(after);
  const oldKeys = new Set(old.map(keyOf));
  const nowKeys = new Set(now.map(keyOf));
  const gone = old.filter((line) => !nowKeys.has(keyOf(line)));
  const stillOld = (same: (was: string) => boolean) => {
    const at = gone.findIndex(same);
    if (at !== -1) gone.splice(at, 1);
    return at !== -1;
  };
  return now
    .filter((line) => !oldKeys.has(keyOf(line)) && !ignored?.test(line))
    .filter((line) => !restOf(line) || written(line) || !stillOld((was) => restOf(was) === restOf(line)))
    .filter((line) => placeOf(line) === undefined || !stillOld((was) => placeOf(was) === placeOf(line)));
}

interface Executed {
  ok: boolean;
  output: string;
  ms: number;
  timedOut: boolean;
  /** The command was never started: it is missing, or the engine cannot resolve it. */
  cannotStart: boolean;
  /** The code the command exited with, when it ran to its end. */
  exitCode?: number;
}

/** Starts the command of a gate in the folder given, the root or a project, found from that folder then the root. */
async function execute(root: string, gate: Gate, args: string[], cwd = root): Promise<Executed> {
  const started = performance.now();
  const [name = ""] = gate.run;
  // A gate that cannot start fails alone: the other gates of the turn still report.
  let command: Command;
  try {
    command = commandOf(root, name, cwd);
  } catch (error) {
    return {
      ok: false,
      output: messageOf(error),
      ms: performance.now() - started,
      timedOut: false,
      cannotStart: true,
    };
  }
  return new Promise((resolve) => {
    const child = execFile(
      command.file,
      [...command.args, ...args],
      {
        cwd,
        maxBuffer: MAX_OUTPUT_MB * 1024 * 1024,
        env: { ...toolEnv(root, cwd), ...(gate.prompt?.replace ? { [PROMPT_REPLACED]: "1" } : {}) },
      },
      (error, stdout, stderr) => {
        clearTimeout(timer);
        resolve({
          ok: !error,
          output: outputOf(root, gate, command, error, `${stdout}${stderr}`, cwd),
          ms: performance.now() - started,
          timedOut: error?.killed === true && error.code !== "ERR_CHILD_PROCESS_STDIO_MAXBUFFER",
          cannotStart: error?.code === "ENOENT",
          ...(typeof error?.code === "number" ? { exitCode: error.code } : {}),
        });
      },
    );
    // Out of time, the command is stopped with every process it started: a helper waits on a tool of its own, which
    // went on running without it. In whole milliseconds, as a timer wants them: what is left of a shared time is not.
    const timer = setTimeout(
      () => {
        for (const pid of child.pid === undefined ? [] : startedBy(child.pid)) stop(pid);
        child.kill();
      },
      Math.ceil(gate.timeoutSeconds * 1000),
    );
  });
}

/** Every process the one given started, directly or not, where the machine has ps to list them. */
function startedBy(pid: number): number[] {
  let listed = "";
  try {
    listed = execFileSync("ps", ["-A", "-o", "pid=,ppid="], { encoding: "utf8" });
  } catch {
    return [];
  }
  const children = new Map<number, number[]>();
  for (const line of listed.split("\n")) {
    const [child = 0, parent = 0] = line.trim().split(/\s+/).map(Number);
    if (child && parent) children.set(parent, [...(children.get(parent) ?? []), child]);
  }
  const found: number[] = [];
  for (const todo = [pid]; todo.length;) {
    const started = children.get(todo.pop() ?? 0) ?? [];
    found.push(...started);
    todo.push(...started);
  }
  return found;
}

function stop(pid: number): void {
  try {
    process.kill(pid, "SIGTERM");
  } catch {
    // Already gone.
  }
}

function outputOf(
  root: string,
  gate: Gate,
  command: Command,
  error: ExecFileException | null,
  printed: string,
  cwd: string,
): string {
  if (error?.code === "ERR_CHILD_PROCESS_STDIO_MAXBUFFER")
    return `Printed more than ${MAX_OUTPUT_MB} MB: too much for the end of a turn. Make it quieter, or move it to CI.`;
  if (error?.killed === true) return outOfTime(gate);
  if (error?.code === "ENOENT") return command.missing;
  const said = cleaned(root, printed, cwd);
  if (said || !error) return said;
  return `exit code ${String(error.code)}, no output`;
}

/**
 * What a tool printed, for the agent: some tools colour despite NO_COLOR, and absolute paths only cost it tokens. A
 * tool that ran in a project loses the path of that folder first, so its files read as the relative paths it prints.
 */
export function cleaned(root: string, printed: string, cwd = root): string {
  return [cwd, root]
    .reduce((text, dir) => text.split(`${dir}${sep}`).join(""), stripVTControlCharacters(printed))
    .trim();
}

/**
 * Runs a compared gate on the whole project, as the turn starts, in the time the gate has or less: nothing when it
 * runs out of it, since its lines would all be new at the stop.
 */
export async function wholeProject(
  root: string,
  gate: Gate,
  ms = gate.timeoutSeconds * 1000,
): Promise<{ ok: boolean; output?: string }> {
  const timeoutSeconds = Math.min(gate.timeoutSeconds, ms / 1000);
  const { ok, output, timedOut } = await execute(root, { ...gate, timeoutSeconds }, gate.run.slice(1));
  return timedOut ? { ok: false } : { ok, output };
}

/** The file a line of a compared gate names, by the group of its key named file. */
function fileOf(gate: Gate, line: string): string | undefined {
  return gate.lineKey === undefined ? undefined : new RegExp(gate.lineKey).exec(line)?.groups?.file;
}

/** Whether the lines of a compared gate name their file, so that they can be told from the ones of other files. */
export function namesFiles(gate: Gate): boolean {
  return /\(\?<file>/.test(gate.lineKey ?? "");
}

/**
 * Runs a gate on the turn. A compared gate fails on the lines of output the turn added, and is broken on any exit
 * code but 0: the same crash at the start and at the end of a turn prints no new line. Another gate is broken on the
 * exit codes it names as such. A gate out of time is neither.
 */
export async function check(
  root: string,
  gate: Gate,
  files: string[],
  turn: string,
  baseline: string | undefined,
  elsewhere = false,
  dirs: string[] = [],
): Promise<Outcome> {
  const outcome = await ranIn(root, gate, files, turn, dirs);
  if (!outcome.ok || !isCompared(gate)) return outcome;
  return { ...outcome, ...addedLines(gate, outcome.output, baseline, files, elsewhere) };
}

/** What the command of a gate says of the files given, run once in a folder: by its exit code alone. */
async function ranIn(
  root: string,
  gate: Gate,
  files: string[],
  turn: string,
  dirs: string[] = [],
  cwd = root,
): Promise<Outcome> {
  const executed = await execute(root, gate, argumentsOf(gate, files, turn, dirs), cwd);
  const { ok, output, ms, timedOut, cannotStart, exitCode = 0 } = executed;
  const ran = { name: gate.name, ms, report: ok ? output : undefined };
  if (timedOut) return { ...ran, ok, output, timedOut };
  // A compared gate exits with 0 when it finds problems: any other code is its command that broke.
  const broke = cannotStart || isCompared(gate) || gate.brokenExitCodes?.includes(exitCode);
  return { ...ran, ok, output, ...(!ok && broke ? { broken: true } : {}) };
}

const ROOT = ".";

/** What a project said, under its folder: a tool prints its paths from where it runs. The root needs no telling. */
export function underFolder({ dir, output }: Block): string {
  return dir === ROOT ? output : `in ${dir}, paths relative to it:\n${output}`;
}

/** What a failed gate says last of the projects it ran out of time for. */
export function notJudged(dirs: string[]): string {
  return `out of time, so not judged: ${dirs.join(", ")}`;
}

function outOfTime(gate: Gate): string {
  return `Out of time after ${gate.timeoutSeconds} s, so not judged. Make it faster, or move it to CI.`;
}

// Runs a task on each item, at most so many at once, and gives what they returned in the order of the items.
async function pooled<Item, Result>(items: Item[], limit: number, run: (item: Item) => Promise<Result>) {
  const results: Result[] = [];
  let next = 0;
  const worker = async () => {
    for (let at = next++; at < items.length; at = next++) results[at] = await run(items[at] as Item);
  };
  await Promise.all(Array.from({ length: Math.min(limit, items.length) }, worker));
  return results;
}

/**
 * Runs a gate once in each project given, from the folder of the project, and gives one outcome for them all: the
 * gate stays one gate, with one name to report under and to waive. It is red when a project failed, with the report
 * of each failed project under its folder, broken when one broke, and out of time when none failed and one ran out
 * of it. As many projects run at once as the machine has cores: a build takes them all by itself. With a shared
 * time, as at the stop, the time of the gate is for all its projects, and one whose turn comes too late is not
 * started; otherwise each has it whole.
 */
export async function checkEach(
  root: string,
  gate: Gate,
  projects: Project[],
  turn: string,
  sharedTime = false,
): Promise<Outcome> {
  const started = performance.now();
  const ran = await pooled(projects, availableParallelism(), async ({ dir, files, dirs }) => {
    const left = sharedTime ? gate.timeoutSeconds - (performance.now() - started) / 1000 : gate.timeoutSeconds;
    if (left <= 0) return { dir, name: gate.name, ok: false, ms: 0, output: "", report: undefined, timedOut: true };
    return { dir, ...(await ranIn(root, { ...gate, timeoutSeconds: left }, files, turn, dirs, join(root, dir))) };
  });
  const merged = { name: gate.name, ms: performance.now() - started, report: undefined };
  const named = (outcomes: { dir: string }[]) => outcomes.map(({ dir }) => dir).filter((dir) => dir !== ROOT);
  const red = ran.filter(failed);
  const late = ran.filter(({ timedOut }) => timedOut);
  if (red.length) {
    const blocks = red.map(({ dir, output }) => ({ dir, output }));
    // The root is named here, where nothing else would say a project was left.
    const unjudged = late.map(({ dir }) => dir);
    return {
      ...merged,
      ok: false,
      output: [...blocks.map(underFolder), ...(unjudged.length ? [notJudged(unjudged)] : [])].join("\n\n"),
      blocks,
      ...(red.some(({ broken }) => broken) ? { broken: true } : {}),
      ...(named(red).length ? { projects: named(red) } : {}),
      ...(unjudged.length ? { unjudged } : {}),
    };
  }
  if (late.length)
    return {
      ...merged,
      ok: false,
      output: outOfTime(gate),
      timedOut: true,
      ...(named(late).length ? { projects: named(late) } : {}),
    };
  return {
    ...merged,
    ok: true,
    output: ran
      .map(({ output }) => output)
      .filter(Boolean)
      .join("\n"),
  };
}

/**
 * Judges the output of a compared gate that ran clean: it fails on the lines the turn added to the report of the turn
 * start. Without that report, nothing counts but the exit code. With a report of code HEAD has left since, elsewhere,
 * only the lines that name a file the turn changed count: the others came with the code HEAD moved to.
 */
export function addedLines(
  gate: Gate,
  output: string,
  baseline: string | undefined,
  changed: string[],
  elsewhere = false,
): { ok: boolean; output: string } {
  if (baseline === undefined) return { ok: true, output: "" };
  const added = newLines(baseline, output, gate.ignoreLines, gate.lineKey, changed).filter(
    (line) => !elsewhere || changed.includes(fileOf(gate, line) ?? ""),
  );
  return { ok: added.length === 0, output: added.join("\n") };
}
