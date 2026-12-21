import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { describe } from "node:test";
import {
  assertFailsACleanTurn,
  assertSentBackFor,
  events,
  gate,
  idleAfter,
  startedAWhileAgo,
  watched,
  watchTest,
} from "./testing.ts";

// The wait between two touches is shortened through the environment, which every stop meanwhile reads: one at a time.
describe("a gate that keeps a watch, with a short wait between two touches", () => {
  watchTest("fails a watch that never opens a cycle for its sync file, and says to give it another", async (agent) => {
    process.env.GATES_WATCH_RESYNC_MS = "30";
    try {
      // A sync file the watch does not look at, as a tsconfig Angular 21 does not rebuild for.
      const repo = watched(agent, gate(undefined, { sync: "other.sync" }));
      writeFileSync(join(repo, "other.sync"), "");
      await assertFailsACleanTurn(agent, repo, /opens no cycle when the date of its watch\.sync, other\.sync, changes/);
    } finally {
      delete process.env.GATES_WATCH_RESYNC_MS;
    }
  });
});

// The idle delay is shortened through the environment, which every watch started meanwhile reads: one at a time.
describe("a gate that keeps a watch, with a short idle delay", () => {
  watchTest(
    "stops the watch once its repo has had no prompt nor stop for the idle delay, and starts it at the next prompt",
    async (agent) => {
      await idleAfter(2000, async () => {
        const repo = await startedAWhileAgo(agent);
        await agent.prompt(repo);
        await new Promise((resolve) => setTimeout(resolve, 800));
        // Longer than the delay since the session started, shorter since the prompt.
        assert.deepEqual(await events(repo, 1), ["started"]);
        assert.deepEqual(await events(repo, 2), ["started", "stopped"]);
        await agent.prompt(repo);
        assert.deepEqual(await events(repo, 3), ["started", "stopped", "started"]);
      });
    },
  );

  watchTest(
    "counts a stop that skips the gate as activity, which keeps the watch from stopping for idleness",
    async (agent) => {
      await idleAfter(2000, async () => {
        const repo = await startedAWhileAgo(agent);
        writeFileSync(join(repo, "notes.md"), "words");
        await agent.stop(repo);
        await new Promise((resolve) => setTimeout(resolve, 800));
        // Longer than the delay since the session started, shorter since the stop.
        assert.deepEqual(await events(repo, 1), ["started"]);
      });
    },
  );

  watchTest(
    "starts again at the stop a watch stopped for idleness during a long turn, and judges the turn on it",
    async (agent) => {
      await idleAfter(1000, async () => {
        const repo = watched(agent, gate(["watch.mjs", "events.log"]));
        await agent.prompt(repo);
        assert.deepEqual(await events(repo, 2), ["started", "stopped"]);
        writeFileSync(join(repo, "a.ts"), "broken");
        assertSentBackFor(await agent.stop(repo), "a.ts");
      });
    },
  );
});
