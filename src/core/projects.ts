import { existsSync } from "node:fs";
import { join } from "node:path";

/** A folder of the repo that holds the marker of a gate, with the changed files it is the nearest such folder of. */
export interface Project {
  /** Relative to the root of the repo, a dot for the root itself. */
  dir: string;
  /** Relative to the folder of the project. */
  files: string[];
}

const ROOT = ".";

/**
 * Groups the repo-relative files a gate looks at by project: the nearest folder above each, up to the root of the
 * repo and never past it, that holds the marker now. A file with no marker above it is of no project, which is what
 * leaves out the folders a gate has nothing to do in. A deleted file is looked up from the folder it was in.
 */
export function projectsOf(root: string, marker: string, files: string[]): Project[] {
  const holds = new Map<string, boolean>();
  const holdsMarker = (dir: string) => {
    if (!holds.has(dir)) holds.set(dir, existsSync(join(root, dir, marker)));
    return holds.get(dir) === true;
  };
  const projects = new Map<string, string[]>();
  for (const file of files) {
    const folders = file.split("/").slice(0, -1);
    // From the folder of the file up to the root, which no folder names.
    const above = folders.map((_, depth) => folders.slice(0, folders.length - depth).join("/"));
    const dir = [...above, ROOT].find(holdsMarker);
    if (dir === undefined) continue;
    const inProject = dir === ROOT ? file : file.slice(dir.length + 1);
    projects.set(dir, [...(projects.get(dir) ?? []), inProject]);
  }
  return [...projects]
    .map(([dir, inProject]) => ({ dir, files: inProject }))
    .sort((a, b) => (a.dir < b.dir ? -1 : a.dir > b.dir ? 1 : 0));
}
