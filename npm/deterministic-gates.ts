#!/usr/bin/env node
// What the command of the npm package starts: the engine built for this machine, among the four the package holds.
// Nothing is downloaded and nothing is built here.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";

/** Ends as the engine does when it cannot run: with 2, so a CI never takes gates that did not run for green. */
function withoutEngine(why: string): never {
  console.error(`deterministic-gates could not run: ${why}`);
  process.exit(2);
}

const machine = `${process.platform}-${process.arch}`;
const engine = join(import.meta.dirname, "..", "engine", `deterministic-gates-${machine}`);
if (!existsSync(engine)) withoutEngine(`there is no engine for this platform (${machine}).`);

const ran = spawnSync(engine, process.argv.slice(2), { stdio: "inherit" });
if (ran.error) withoutEngine(ran.error.message);
process.exit(ran.status ?? 1);
