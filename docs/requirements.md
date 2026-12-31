# Requirements

What a machine needs depends on where the gates run: in an agent, through the plugin, or outside one, in a CI or a git hook. The gates themselves ask for the same tools everywhere.

## Everywhere

- git, and a repo with a `.gates.json` at its root. Outside git, or with no gates file, nothing runs.
- The tool of each gate of that file. A catalog gives, for each gate, the tools it requires and how to install them: see `catalog/`.

A gate whose tool is not installed does not run, and the other gates still do. In an agent, the agent is asked to install the tool as the next prompt arrives.

## In an agent, through the plugin

Claude Code and Codex run the same plugin. Its hooks start the engine, a program built per platform.

| System                  | Processor  |
| ----------------------- | ---------- |
| macOS                   | arm64, x64 |
| Linux, any distribution | arm64, x64 |

There is no build for Windows.

The four builds are in the plugin, so installing the plugin is all there is to do: nothing is downloaded when a session starts, and the gates run with no network.

Codex also asks you to trust the hooks of the plugin: in a session, open `/hooks`.

### When the engine cannot be had

No hook blocks the agent, and the gates never pass for green: you read one line where the summary of the gates would be, `● gates  could not run:`, then the reason.

| You read                                                                 | What to do                          |
| ------------------------------------------------------------------------ | ----------------------------------- |
| there is no engine for this platform, with its name                      | Nothing: the platform has no build. |
| the engine for this platform is not in the plugin, or cannot be started. | Install the plugin again.           |
| the version of the plugin could not be read in its package.json.         | Install the plugin again.           |

## Node

The engine itself needs no Node, and runs the `no-new-suppressions` and `no-new-long-files` gates itself: a Go or a Python repo needs no Node at all. Node 24.2 or later is needed by the other gates that run a script of the engine, the ones whose `run` starts with `{engine}/helpers/`:

| Catalog    | Gates that need Node 24.2                                                                                                                                |
| ---------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| TypeScript | `typecheck`, `related-node-tests`, `no-new-clones`, `no-new-crap`, `no-new-strict-errors`, `no-new-bulk-suppressions`, `lint-config`, `typecheck-config` |
| Angular    | `no-new-strict-errors`                                                                                                                                   |
| Go         | none                                                                                                                                                     |
| Rust       | `related-tests`, `no-new-crap`                                                                                                                           |
| Python     | none                                                                                                                                                     |
| Any repo   | none                                                                                                                                                     |

The Node used is the one the repo pins as a package, or else the one on the `PATH`. On a Node before 24.2, such a gate does not run and is told as a missing tool is, with the version found. It is never green.

A gate that runs a tool written for Node, such as `eslint` or `vitest`, needs the Node that tool asks for, whatever the version.

## In a CI or a git hook

Outside an agent there is no plugin: each release holds the engine as one archive for each platform, `linux-x64`, `linux-arm64`, `darwin-arm64` and `darwin-x64`. An archive unpacks as one folder, `deterministic-gates/`, with the engine and the scripts the gates of the catalog name.

```
curl -fsSL https://github.com/mopi1402/tayomi-deterministic-gates/releases/latest/download/deterministic-gates-linux-x64.tar.gz | tar xz
./deterministic-gates/deterministic-gates check --since "$(git merge-base origin/main HEAD)"
```

In an image, unpack it once as the image is built, and the job downloads nothing:

```dockerfile
RUN curl -fsSL https://github.com/mopi1402/tayomi-deterministic-gates/releases/download/v1.0.0/deterministic-gates-linux-x64.tar.gz | tar xz -C /opt
```

- No Node for the engine, and no library of the system: the Linux builds run on any image, Alpine too. A gate that names a script of the catalog under `{engine}/` needs Node 24.2 or later, as in a session.
- A version of your choice: replace `latest/download` with `download/v1.0.0`. The release holds `SHA256SUMS`, the checksums of its archives.
- The tool of each gate, installed on the runner as on a developer's machine.
- The commit given to `--since`, present in the clone. A CI that clones only the last commits, as GitLab does, needs `GIT_DEPTH: 0` on the job, or a `git fetch` of the base before.

A repo that has a `package.json` can take the engine as a dev dependency instead: the package holds the four builds and no script that runs at install.

```
npm install --save-dev @tayomi/deterministic-gates
npx --no deterministic-gates check --since "$(git merge-base origin/main HEAD)"
```

The version is then the one the lockfile of the repo pins.

## Examples

Each example names the catalogs to copy gates from, and what the machine needs for all their gates. A gate you do not copy asks for nothing.

### A Go backend, in Claude Code or Codex

Catalogs: `catalog/go.json` and `catalog/repo.json`.

| Needed                   | For                              |
| ------------------------ | -------------------------------- |
| Go, which brings `gofmt` | `build`, `vet`, `format`, `test` |
| `golangci-lint`          | `lint`                           |
| `gitleaks`               | `secrets`                        |

Code that `go generate` produces, such as a mock, must exist before `vet` and `test` run.

### A Rust program, in Claude Code or Codex

Catalogs: `catalog/rust.json` and `catalog/repo.json`.

| Needed                                  | For                            |
| --------------------------------------- | ------------------------------ |
| Rust, with `clippy` and `rustfmt`       | `clippy`, `format`             |
| Node 24.2 or later                      | `related-tests`, `no-new-crap` |
| `cargo-llvm-cov`, and the tools of LLVM | `no-new-crap`                  |
| `gitleaks`                              | `secrets`                      |

`rustup component add llvm-tools-preview` installs the tools of LLVM. A Rust of Homebrew has none: `brew install llvm` brings them, and the gate finds them there.

### A TypeScript front, in Claude Code or Codex

Catalogs: `catalog/typescript.json` and `catalog/repo.json`.

| Needed                                                                                                                                          | For                                        |
| ----------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ |
| Node 24.2 or later                                                                                                                              | the eight gates listed under [Node](#node) |
| the packages of the repo, installed: `eslint`, `typescript`, `prettier`, `vitest`, `@vitest/coverage-v8`, `jscpd`, `knip`, `dependency-cruiser` | the gates that name them                   |
| `gitleaks`                                                                                                                                      | `secrets`                                  |

Each tool comes from the `node_modules` of the repo, so run the install of the package manager before the first turn.

### An Angular app, in Claude Code or Codex

Catalogs: `catalog/angular.json` and `catalog/repo.json`.

| Needed                                                                                                                                             | For                                                       |
| -------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------- |
| Node 24.2 or later                                                                                                                                 | `no-new-strict-errors`                                    |
| the packages of the repo, installed: `@angular/cli`, `@angular/build`, `@angular/compiler-cli`, `typescript`, `vitest`, `eslint`, `angular-eslint` | `tests`, `build`, `template-lint`, `no-new-strict-errors` |
| `gitleaks`                                                                                                                                         | `secrets`                                                 |

### Python scripts, in Claude Code or Codex

Catalogs: `catalog/python.json` and `catalog/repo.json`.

| Needed     | For              |
| ---------- | ---------------- |
| `ruff`     | `lint`, `format` |
| `gitleaks` | `secrets`        |

### A Go backend and an Angular front in one repo

Copy the gates of both catalogs into the one `.gates.json`: the machine needs what the two examples above need. A gate runs only when the turn changed a file it matches, so a turn in the Go code never waits for the Angular gates. See [a repo of several projects](configuration.md#a-repo-of-several-projects).

### The same repo, checked in a CI

The job runs `check --since` on what the branch brings.

| Needed on the runner                           | For                                  |
| ---------------------------------------------- | ------------------------------------ |
| the archive of the release, or the npm package | the command itself                   |
| Node 24.2 or later                             | the gates listed under [Node](#node) |
| every tool the gates of `.gates.json` name     | the gates                            |
| the whole history, or the base commit fetched  | `--since`                            |
