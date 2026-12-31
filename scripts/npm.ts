import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

// Makes, in the folder given, the package a release publishes on npm, for a repo that takes the engine as one of its
// dev dependencies: the four builds of the engine, the scripts the gates of the catalog name under {engine}/, and a
// command that starts the build of the machine. The scripts are there stripped of their types, as JavaScript: Node
// strips none under node_modules. The package holds no script that runs at install.

const ROOT = join(import.meta.dirname, "..");
const BUILDS = ["darwin-arm64", "darwin-x64", "linux-arm64", "linux-x64"];

/** The scripts of the engine and the command of the package, as JavaScript, in a folder of their own. */
function compiled(): string {
  const out = mkdtempSync(join(tmpdir(), "gates-npm-"));
  const tsc = join(ROOT, "node_modules/typescript/bin/tsc");
  execFileSync(process.execPath, [tsc, "-p", join(ROOT, "tsconfig.npm.json"), "--outDir", out], { stdio: "inherit" });
  return out;
}

/** Makes the package in the folder given. */
export function packageIn(out: string): void {
  const { name, version, description, license, author, repository } = JSON.parse(
    readFileSync(join(ROOT, "package.json"), "utf8"),
  ) as Record<string, unknown>;
  const scripts = compiled();
  try {
    for (const folder of ["bin", "engine"]) mkdirSync(join(out, folder), { recursive: true });
    // The engine reads its version there, and Node reads there that the scripts are modules.
    const bin = { "deterministic-gates": "bin/deterministic-gates.js" };
    const manifest = { name, version, description, license, author, repository, type: "module", bin };
    writeFileSync(join(out, "package.json"), `${JSON.stringify(manifest, null, 2)}\n`);
    copyFileSync(join(scripts, "npm/deterministic-gates.js"), join(out, "bin/deterministic-gates.js"));
    chmodSync(join(out, "bin/deterministic-gates.js"), 0o755);
    for (const build of BUILDS) {
      const engine = `engine/deterministic-gates-${build}`;
      copyFileSync(join(ROOT, engine), join(out, engine));
      chmodSync(join(out, engine), 0o755);
    }
    cpSync(join(scripts, "helpers"), join(out, "helpers"), { recursive: true });
    for (const file of ["README.md", "LICENSE"]) copyFileSync(join(ROOT, file), join(out, file));
  } finally {
    rmSync(scripts, { recursive: true, force: true });
  }
}

if (import.meta.main) {
  const [out] = process.argv.slice(2);
  if (out === undefined) {
    console.error("Usage: npm.ts <folder>");
    process.exit(2);
  }
  packageIn(out);
}
