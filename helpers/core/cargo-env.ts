import { existsSync } from "node:fs";
import { delimiter, join } from "node:path";

// The variables Cargo gives a test program it runs. The gates run each test program themselves, without Cargo: a
// test that reads one of them, such as the version of its package or the Cargo to start, finds it as under `cargo test`.

/** A package as `cargo metadata` tells it: the fields a test program is given. */
interface Package {
  name?: string;
  version?: string;
  authors?: string[];
  description?: string | null;
  homepage?: string | null;
  repository?: string | null;
  license?: string | null;
  license_file?: string | null;
  rust_version?: string | null;
  readme?: string | null;
  manifest_path?: string;
}

/** The packages Cargo told, or none when what it said does not read as them. */
function packagesOf(metadata: string): Package[] {
  try {
    const { packages } = JSON.parse(metadata);
    return Array.isArray(packages) ? packages : [];
  } catch {
    return [];
  }
}

/** The program a name stands for on the PATH, as the system would find it. */
export function onPath(name: string, path = ""): string | undefined {
  return path
    .split(delimiter)
    .filter(Boolean)
    .map((dir) => join(dir, name))
    .find((file) => existsSync(file));
}

/**
 * The variables of the package of a folder, read in what `cargo metadata` printed: the package whose manifest is
 * there, or else the first. A field the package does not have is an empty variable, as Cargo sets it.
 */
export function packageEnv(metadata: string, dir: string, cargo: string | undefined): Record<string, string> {
  const here = { CARGO_MANIFEST_DIR: dir, ...(cargo ? { CARGO: cargo } : {}) };
  const packages = packagesOf(metadata);
  const manifest = join(dir, "Cargo.toml");
  const found = packages.find(({ manifest_path }) => manifest_path === manifest) ?? packages[0];
  if (!found) return here;
  const version = found.version ?? "";
  const [, major = "", minor = "", patch = "", pre = ""] = /^(\d+)\.(\d+)\.(\d+)(?:-([^+]*))?/.exec(version) ?? [];
  return {
    ...here,
    CARGO_MANIFEST_PATH: found.manifest_path ?? manifest,
    CARGO_PKG_NAME: found.name ?? "",
    CARGO_PKG_VERSION: version,
    CARGO_PKG_VERSION_MAJOR: major,
    CARGO_PKG_VERSION_MINOR: minor,
    CARGO_PKG_VERSION_PATCH: patch,
    CARGO_PKG_VERSION_PRE: pre,
    CARGO_PKG_AUTHORS: (found.authors ?? []).join(":"),
    CARGO_PKG_DESCRIPTION: found.description ?? "",
    CARGO_PKG_HOMEPAGE: found.homepage ?? "",
    CARGO_PKG_REPOSITORY: found.repository ?? "",
    CARGO_PKG_LICENSE: found.license ?? "",
    CARGO_PKG_LICENSE_FILE: found.license_file ?? "",
    CARGO_PKG_RUST_VERSION: found.rust_version ?? "",
    CARGO_PKG_README: found.readme ?? "",
  };
}
