import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { packageEnv } from "./cargo-env.ts";

const metadata = (packages: object[]) => JSON.stringify({ packages });

describe("packageEnv", () => {
  test("gives a test program the variables Cargo gives it: its package, its version in parts, and Cargo itself", () => {
    const tool = {
      name: "my-tool",
      version: "1.2.3-beta.1+build.7",
      authors: ["Ada", "Grace"],
      description: "A tool",
      homepage: null,
      repository: "https://example.invalid/my-tool",
      license: "MIT",
      license_file: null,
      rust_version: "1.90",
      readme: "README.md",
      manifest_path: "/work/my-tool/Cargo.toml",
    };
    assert.deepEqual(packageEnv(metadata([tool]), "/work/my-tool", "/bin/cargo"), {
      CARGO: "/bin/cargo",
      CARGO_MANIFEST_DIR: "/work/my-tool",
      CARGO_MANIFEST_PATH: "/work/my-tool/Cargo.toml",
      CARGO_PKG_NAME: "my-tool",
      CARGO_PKG_VERSION: "1.2.3-beta.1+build.7",
      CARGO_PKG_VERSION_MAJOR: "1",
      CARGO_PKG_VERSION_MINOR: "2",
      CARGO_PKG_VERSION_PATCH: "3",
      CARGO_PKG_VERSION_PRE: "beta.1",
      CARGO_PKG_AUTHORS: "Ada:Grace",
      CARGO_PKG_DESCRIPTION: "A tool",
      CARGO_PKG_HOMEPAGE: "",
      CARGO_PKG_REPOSITORY: "https://example.invalid/my-tool",
      CARGO_PKG_LICENSE: "MIT",
      CARGO_PKG_LICENSE_FILE: "",
      CARGO_PKG_RUST_VERSION: "1.90",
      CARGO_PKG_README: "README.md",
    });
  });

  test("takes the package of the folder among the ones of a workspace", () => {
    const packages = [
      { name: "other", version: "0.1.0", manifest_path: "/work/other/Cargo.toml" },
      { name: "mine", version: "2.0.0", manifest_path: "/work/mine/Cargo.toml" },
    ];
    const env = packageEnv(metadata(packages), "/work/mine", undefined);
    assert.equal(env.CARGO_PKG_NAME, "mine");
    assert.equal(env.CARGO_PKG_VERSION_PRE, "");
    assert.equal("CARGO" in env, false);
  });

  test("gives the folder alone when Cargo said nothing that reads as its packages", () => {
    assert.deepEqual(packageEnv("error: no manifest", "/work/mine", undefined), {
      CARGO_MANIFEST_DIR: "/work/mine",
    });
  });
});
