import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

interface GitOptions {
  env?: NodeJS.ProcessEnv;
  input?: string;
}

/**
 * Runs git in the repo, and gives what it printed, without the line break that ends it, however long. Nothing else is
 * trimmed: the name of a file may start with a space.
 */
function git(root: string, args: string[], { env = process.env, input }: GitOptions = {}): string {
  const printed = execFileSync("git", args, {
    cwd: root,
    encoding: "utf8",
    env,
    input,
    // No input to send, no pipe to close: git reads an input that has already ended, where it once waited for ever
    // on a pipe Node had left open on a busy machine.
    stdio: [input ? "pipe" : "ignore", "pipe", "pipe"],
    maxBuffer: Infinity,
  });
  return printed.replace(/\n$/, "");
}

// One NUL after each path, which git otherwise quotes and escapes when it holds an accent.
function paths(printed: string): string[] {
  return printed.split("\0").filter(Boolean);
}

/** Every file of the repo, tracked or not, the ignored ones left out. */
export function listFiles(root: string): string[] {
  return paths(git(root, ["ls-files", "-z", "--cached", "--others", "--exclude-standard"]));
}

// A commit that no branch points to, with a fixed identity so it works where git has none configured.
function commitOf(root: string, tree: string, message: string): string {
  const identity = {
    ...process.env,
    GIT_AUTHOR_NAME: "gates",
    GIT_AUTHOR_EMAIL: "turn@gates.invalid",
    GIT_COMMITTER_NAME: "gates",
    GIT_COMMITTER_EMAIL: "turn@gates.invalid",
  };
  return git(root, ["commit-tree", tree, "-m", message], { env: identity });
}

/**
 * The tree of the working tree, untracked files included and ignored files left out, from the files given or every
 * file of the repo. It changes neither the index nor the files. A file gone since it was listed is left out: another
 * hook may write in the tree as the agent stops, and `git add` dies on a file it listed and cannot stat.
 */
function workingTree(root: string, files = listFiles(root)): string {
  const dir = mkdtempSync(join(tmpdir(), "gates-index-"));
  const env = { ...process.env, GIT_INDEX_FILE: join(dir, "index") };
  try {
    // Seeded from the real index, git hashes only the files changed since it was written: hashing every file of a
    // large repo takes seconds, twice per turn. The copy keeps the date of the real index, since git trusts a file's
    // size and date only when the index is older than the file: a newer date would hide a same-size rewrite.
    const realIndex = resolve(root, git(root, ["rev-parse", "--git-path", "index"]));
    if (existsSync(realIndex)) cpSync(realIndex, env.GIT_INDEX_FILE, { preserveTimestamps: true });
    git(root, ["update-index", "--add", "--remove", "-z", "--stdin"], {
      env,
      input: files.map((file) => `${file}\0`).join(""),
    });
    return git(root, ["write-tree"], { env });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** Records the working tree as a commit that no branch points to, for the tools given the turn, with its tree. */
export function snapshot(root: string): { commit: string; tree: string } {
  const tree = workingTree(root);
  return { commit: commitOf(root, tree, "gates turn"), tree };
}

/**
 * A commit with no file: compared with it, every file of the repo is new. A commit rather than the bare empty tree,
 * since the tools given the turn, such as jscpd, resolve a commit and not a tree.
 */
export function emptyCommit(root: string): string {
  return commitOf(root, git(root, ["hash-object", "-t", "tree", "--stdin"], { input: "" }), "gates empty");
}

// A file as a commit holds it, read alone: for the name the batch below cannot take.
function fileAt(root: string, commit: string, file: string): string | undefined {
  try {
    // However long: past the default megabyte, git would read as a commit that does not have the file.
    return execFileSync("git", ["show", `${commit}:${file}`], {
      cwd: root,
      encoding: "utf8",
      stdio: "pipe",
      maxBuffer: Infinity,
    });
  } catch {
    return undefined;
  }
}

const LINE_BREAK = 0x0a;

/**
 * Files as a commit holds them, in the order given, each nothing when the commit does not have it or holds a folder
 * there. Read by one git, whatever their number: one git per file takes a minute on the files of a large repo. Git
 * answers each name with a line, `<hash> blob <size>` then that many bytes and a line break, or one line that says
 * the file is missing. It takes one name per line, so a name that holds a line break is read alone.
 */
export function filesAs(root: string, commit: string, files: string[]): (string | undefined)[] {
  const batched = files.filter((file) => !file.includes("\n"));
  const read = new Map<string, string | undefined>();
  if (batched.length) {
    const printed = execFileSync("git", ["cat-file", "--batch"], {
      cwd: root,
      input: batched.map((file) => `${commit}:${file}\n`).join(""),
      stdio: "pipe",
      maxBuffer: Infinity,
    });
    let at = 0;
    for (const file of batched) {
      const end = printed.indexOf(LINE_BREAK, at);
      const [, type, size] = /^[0-9a-f]+ (\w+) (\d+)$/.exec(printed.toString("utf8", at, end)) ?? [];
      at = end + 1;
      if (size === undefined) continue;
      if (type === "blob") read.set(file, printed.toString("utf8", at, at + Number(size)));
      at += Number(size) + 1;
    }
  }
  return files.map((file) => (file.includes("\n") ? fileAt(root, commit, file) : read.get(file)));
}

/** Lines a change wrote in a file: where they start, and how many. None of them, where it only cut lines out after that one. */
export interface WrittenLines {
  at: number;
  lines: number;
}

/**
 * The lines of a file the working tree wrote since a commit that has the file. The file is compared with the one of
 * the commit, not through the index, which does not know a file nobody added; and with the diff of git itself, plain,
 * whatever colours or program the owner set for it.
 */
export function writtenSince(root: string, commit: string, file: string): WrittenLines[] {
  const plain = ["--no-color", "--no-ext-diff", "--no-textconv", "--unified=0", "--inter-hunk-context=0"];
  // The name as it is: git would otherwise read the brackets of a file such as [slug].ts as a pattern.
  const diff = git(root, ["--literal-pathspecs", "diff", ...plain, `${commit}:${file}`, "--", file]);
  const hunks = diff.matchAll(/^@@ -\S+ \+(\d+)(?:,(\d+))? @@/gm);
  return [...hunks].map(([, at, lines = "1"]) => ({ at: Number(at), lines: Number(lines) }));
}

/** The files a commit has that the working tree no longer does. A file moved is one removed: git pairs none here. */
export function removedSince(root: string, commit: string): string[] {
  return paths(git(root, ["diff", "-z", "--name-only", "--no-renames", "--diff-filter=D", commit]));
}

// Fewer names at once than a command line holds.
const NAMES_AT_ONCE = 500;

/** The ones of these files a commit has. */
export function filesAt(root: string, commit: string, files: string[]): string[] {
  const found: string[] = [];
  for (let at = 0; at < files.length; at += NAMES_AT_ONCE) {
    const names = files.slice(at, at + NAMES_AT_ONCE);
    found.push(
      ...paths(git(root, ["--literal-pathspecs", "ls-tree", "-r", "--name-only", "-z", commit, "--", ...names])),
    );
  }
  return found;
}
