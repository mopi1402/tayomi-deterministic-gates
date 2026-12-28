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

The engine is not in the plugin. The first time a session starts or a prompt arrives, the plugin downloads the build for the machine from the release of its version on GitHub. That first download needs:

- a network that reaches `github.com`,
- `curl`,
- `sha256sum` or `shasum`, to check the build against the checksums of the release.

The build is kept in the data folder the agent gives the plugin, so the next sessions download nothing. A new version of the plugin downloads its own build once.

Codex also asks you to trust the hooks of the plugin: in a session, open `/hooks`.

### When the engine cannot be had

No hook blocks the agent, and the gates never pass for green: you read one line where the summary of the gates would be, `● gates  could not run:`, then the reason.

| You read                                                                     | What to do                                |
| ---------------------------------------------------------------------------- | ----------------------------------------- |
| the engine could not be downloaded. The next prompt tries again.             | Check the network, then send a prompt.    |
| there is no engine for this platform, with its name                          | Nothing: the platform has no build.       |
| the downloaded engine is not the expected file, and was deleted.             | Send a prompt: the download starts again. |
| curl is needed to download the engine, and is not installed.                 | Install `curl`.                           |
| sha256sum or shasum is needed to check the engine, and neither is installed. | Install one of the two.                   |

## Node

The engine itself needs no Node. Node 24.2 or later is needed by the gates that run a script of the engine, the ones whose `run` starts with `{engine}/src/helpers/`:

| Catalog    | Gates that need Node 24.2                                                                                                                                                       |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| TypeScript | `typecheck`, `related-node-tests`, `no-new-clones`, `no-new-crap`, `no-new-strict-errors`, `no-new-suppressions`, `no-new-bulk-suppressions`, `lint-config`, `typecheck-config` |
| Angular    | `no-new-strict-errors`                                                                                                                                                          |
| Go         | `no-new-suppressions`                                                                                                                                                           |
| Python     | `no-new-suppressions`                                                                                                                                                           |
| Any repo   | none                                                                                                                                                                            |

The Node used is the one the repo pins as a package, or else the one on the `PATH`. On a Node before 24.2, such a gate does not run and is told as a missing tool is, with the version found. It is never green.

A gate that runs a tool written for Node, such as `eslint` or `vitest`, needs the Node that tool asks for, whatever the version.

## In a CI or a git hook

Outside an agent there is no plugin: the `check` command comes from the npm package.

```
npx @tayomi/deterministic-gates check --since "$(git merge-base origin/main HEAD)"
```

- Node 24.2 or later, whatever the gates: the npm package holds the stable version, whose engine runs on Node. The beta is not on npm.
- The tool of each gate, installed on the runner as on a developer's machine.
- The commit given to `--since`, present in the clone. A CI that clones only the last commits, as GitLab does, needs `GIT_DEPTH: 0` on the job, or a `git fetch` of the base before.

## Examples

Each example names the catalogs to copy gates from, and what the machine needs for all their gates. A gate you do not copy asks for nothing.

### A Go backend, in Claude Code or Codex

Catalogs: `catalog/go.json` and `catalog/repo.json`.

| Needed                          | For                              |
| ------------------------------- | -------------------------------- |
| `curl`, `shasum` or `sha256sum` | the first download of the engine |
| Go, which brings `gofmt`        | `build`, `vet`, `format`, `test` |
| `golangci-lint`                 | `lint`                           |
| Node 24.2 or later              | `no-new-suppressions`            |
| `gitleaks`                      | `secrets`                        |

Code that `go generate` produces, such as a mock, must exist before `vet` and `test` run.

### A TypeScript front, in Claude Code or Codex

Catalogs: `catalog/typescript.json` and `catalog/repo.json`.

| Needed                                                                                                                                          | For                                       |
| ----------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| `curl`, `shasum` or `sha256sum`                                                                                                                 | the first download of the engine          |
| Node 24.2 or later                                                                                                                              | the nine gates listed under [Node](#node) |
| the packages of the repo, installed: `eslint`, `typescript`, `prettier`, `vitest`, `@vitest/coverage-v8`, `jscpd`, `knip`, `dependency-cruiser` | the gates that name them                  |
| `gitleaks`                                                                                                                                      | `secrets`                                 |

Each tool comes from the `node_modules` of the repo, so run the install of the package manager before the first turn.

### An Angular app, in Claude Code or Codex

Catalogs: `catalog/angular.json` and `catalog/repo.json`.

| Needed                                                                                                                                             | For                                                       |
| -------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------- |
| `curl`, `shasum` or `sha256sum`                                                                                                                    | the first download of the engine                          |
| Node 24.2 or later                                                                                                                                 | `no-new-strict-errors`                                    |
| the packages of the repo, installed: `@angular/cli`, `@angular/build`, `@angular/compiler-cli`, `typescript`, `vitest`, `eslint`, `angular-eslint` | `tests`, `build`, `template-lint`, `no-new-strict-errors` |
| `gitleaks`                                                                                                                                         | `secrets`                                                 |

### Python scripts, in Claude Code or Codex

Catalogs: `catalog/python.json` and `catalog/repo.json`.

| Needed                          | For                              |
| ------------------------------- | -------------------------------- |
| `curl`, `shasum` or `sha256sum` | the first download of the engine |
| `ruff`                          | `lint`, `format`                 |
| Node 24.2 or later              | `no-new-suppressions`            |
| `gitleaks`                      | `secrets`                        |

### A Go backend and an Angular front in one repo

Copy the gates of both catalogs into the one `.gates.json`: the machine needs what the two examples above need. A gate runs only when the turn changed a file it matches, so a turn in the Go code never waits for the Angular gates. See [a repo of several projects](configuration.md#a-repo-of-several-projects).

### The same repo, checked in a CI

The job runs `check --since` on what the branch brings.

| Needed on the runner                          | For                |
| --------------------------------------------- | ------------------ |
| Node 24.2 or later                            | the command itself |
| every tool the gates of `.gates.json` name    | the gates          |
| the whole history, or the base commit fetched | `--since`          |

Neither `curl` nor a checksum tool is needed: nothing is downloaded but the npm package.
