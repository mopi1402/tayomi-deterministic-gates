# The engine is a Rust program, not a Node one

The engine that answers every hook is a Rust program, built per platform and shipped in the plugin. It was a Node program, so the plugin only worked on a machine that had Node. Someone who writes Python or Go and will not install Node saw the gates fail at every turn. The gates are meant for any repo, so the engine cannot ask for the runtime of one language.

## Why

- **No Node to install.** The engine ran at every turn, and with no Node on the machine every turn ended in an error. We had told ourselves that a repo with a Node front end has Node anyway. That left out everyone who does not work with Node at all.
- **Nothing to install next to it.** One file, with no `node_modules` folder beside it.
- **A smaller supply chain.** Once built, the program pulls nothing at install time. It has 4 direct dependencies, 27 crates with the ones they bring.
- **Small.** The build for macOS on arm64 weighs 1.1 MB.

## The price

- **One build per platform.** macOS and Linux, each on arm64 and x64, built by a workflow each time the Rust code changes, and committed in the plugin. A platform with no build has no gates, and is told so: a hook never blocks and never passes for green.
- **A repo that grows.** The four builds weigh about 2 MB in git each time they are built again.
- **A major version.** The answers do not change, but a program built per platform is a new way to break. So the change is 1.0.0, shown first as a beta on a branch of its own.

## The helpers: in Rust only where a repo has no Node

A helper is ported to Rust when a catalog for a repo with no Node calls it. A helper that serves a tool of Node stays in TypeScript: a repo that runs `tsc`, `ng` or Vitest has Node already, so porting that helper would remove nothing.

- **In the Rust program:** the helper that finds new suppressions. The Go and the Python catalogs call it, and no other helper.
- **In TypeScript, run with Node 24.2 or later:** the helpers of the TypeScript and the Angular catalogs.

So a Go or a Python repo needs no Node at all.

The price is for a TypeScript or an Angular repo on a Node before 24.2: its helpers run on the Node the repo pins, they need `import.meta.main`, which came with 24.2, and so each gate that runs a helper is not run there. It is told as a missing tool is told, and is never green. With the Node engine, the same repo had no gate at all.

## Options set aside

- **Keep both engines.** Two engines that answer for the same hook is twice the work and two ways to differ. The Node engine stays in the repo while the beta is validated, and no hook of the beta calls it.
- **Compile the TypeScript sources to a binary.** The Go port of the TypeScript compiler builds TypeScript faster, it does not turn a Node program into a program that runs alone.
- **Download the build at the first session.** The plugin stays about 4 MB smaller, but the first session needs the network, `curl` and a checksum tool, and a file from outside the plugin runs on the machine. The first beta did so. The move to Rust was made so that a user needs nothing installed, so the builds are committed in the plugin, with the list of their checksums.

## How it is known to behave the same

The tests of the Node engine were ported to Rust, the integration suite passes on the Rust program with the real tools of every catalog, and a script plays the same scenarios on both engines and compares what they print. Measured on 2026-12-26: 15 scenarios of 16 print the same, the last one differs by the wording of the error of a `.gates.json` that is not valid JSON.
