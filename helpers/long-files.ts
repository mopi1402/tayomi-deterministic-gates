import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { report } from "./core/run.ts";
import { filesAs, removedSince } from "./core/snapshot.ts";

// The length of the files of the turn, compared with the tree the turn started from. A long file is a sign, not a
// proof: it often holds several jobs, and nothing else here can tell. Only the turn is judged: a file it created too
// long, and one it made longer while too long. An old long file the turn edits without adding to it is left.

/** The limit without --max: the one ESLint users most often give max-lines. */
const DEFAULT_MAX = 300;

/** The lines of a text, empty ones and comments included: a count anyone can check with an editor. */
export function lineCount(text: string): number {
  if (!text) return 0;
  return text.split("\n").length - (text.endsWith("\n") ? 1 : 0);
}

/** The limit and the files, from the arguments after the turn: `--max <n>` stands anywhere among the files. */
export function optionsOf(args: string[]): { max: number; files: string[] } {
  const at = args.indexOf("--max");
  if (at < 0) return { max: DEFAULT_MAX, files: args };
  const max = Number(args[at + 1]);
  if (!Number.isInteger(max) || max < 1) throw new Error("--max takes a number of lines.");
  return { max, files: [...args.slice(0, at), ...args.slice(at + 2)] };
}

/**
 * The files the turn left above the limit and longer than before, one per line. A file the turn created is compared
 * with the longest file it removed: a long file moved, or split into shorter ones, is no longer than the one it came
 * from.
 */
export function longFiles(root: string, turn: string, files: string[], max: number): string[] {
  const lengthsAt = (names: string[]) =>
    filesAs(root, turn, names).map((text) => (text === undefined ? undefined : lineCount(text)));
  const longestRemoved = Math.max(0, ...lengthsAt(removedSince(root, turn)).map((length) => length ?? 0));
  const before = lengthsAt(files);
  return files.flatMap((file, at) => {
    if (!existsSync(join(root, file))) return [];
    const now = lineCount(readFileSync(join(root, file), "utf8"));
    const was = before[at];
    if (now <= max || now <= (was ?? longestRemoved)) return [];
    return [`${file}: ${now} lines, ${was === undefined ? "" : `${was} before, `}${max} allowed`];
  });
}

if (import.meta.main) {
  const [turn = "HEAD", ...args] = process.argv.slice(2);
  report("Files the turn made too long: a long file holds several jobs, give each a file of its own.", () => {
    const { max, files } = optionsOf(args);
    return longFiles(process.cwd(), turn, files, max);
  });
}
