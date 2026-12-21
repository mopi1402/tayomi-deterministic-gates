import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { describe } from "node:test";
import { stripVTControlCharacters } from "node:util";
import { handleHook } from "./hook.ts";
import {
  assertFailsACleanTurn,
  assertSentBackFor,
  CLI,
  compared,
  events,
  gate,
  pastFirstCycle,
  session,
  stopOnUnreadFile,
  watched,
  watchOfAnotherVersion,
  watchTest,
} from "./testing.ts";

describe("a gate that keeps a watch", { concurrency: true }, () => {
  watchTest(
    "sends the agent back with the failing lines of the last cycle of the watch the prompt started",
    async (agent) => {
      const repo = watched(agent);
      await agent.prompt(repo);
      writeFileSync(join(repo, "a.ts"), "broken");
      const stopped = await agent.stop(repo);
      assertSentBackFor(stopped, "a.ts");
    },
  );

  watchTest("starts the watch at the stop when no hook started it, and judges the turn on it", async (agent) => {
    const repo = watched(agent);
    writeFileSync(join(repo, "a.ts"), "broken");
    const stopped = await agent.stop(repo);
    assertSentBackFor(stopped, "a.ts");
  });

  watchTest("passes a turn that fixes the failure, judged on the last cycle alone", async (agent) => {
    const repo = watched(agent);
    await agent.prompt(repo);
    writeFileSync(join(repo, "a.ts"), "broken");
    await agent.stop(repo);
    await agent.prompt(repo);
    writeFileSync(join(repo, "a.ts"), "fixed");
    const stopped = await agent.stop(repo);
    assert.equal(stopped?.decision, undefined);
    assert.match(stripVTControlCharacters(stopped?.systemMessage ?? ""), /1\/1 gates green/);
  });

  watchTest("sends the agent back with only the lines a compared watch added since the turn started", async (agent) => {
    const repo = watched(agent, compared());
    writeFileSync(join(repo, "old.ts"), "broken");
    await agent.prompt(repo);
    writeFileSync(join(repo, "a.ts"), "broken");
    const stopped = await agent.stop(repo);
    assertSentBackFor(stopped, "a.ts");
    assert.doesNotMatch(stopped?.reason ?? "", /old\.ts/);
  });

  watchTest("passes a turn whose compared watch prints only the failures the turn started with", async (agent) => {
    const repo = watched(agent, compared());
    writeFileSync(join(repo, "old.ts"), "broken");
    await agent.prompt(repo);
    writeFileSync(join(repo, "a.ts"), "fine");
    const stopped = await agent.stop(repo);
    assert.equal(stopped?.decision, undefined);
    const shown = stripVTControlCharacters(stopped?.systemMessage ?? "");
    assert.match(shown, /1\/1 gates green/);
    assert.doesNotMatch(shown, /not compared/);
  });

  watchTest("says a compared watch with no report from the turn start judged nothing", async (agent) => {
    const repo = watched(agent, compared());
    writeFileSync(join(repo, "a.ts"), "broken");
    const stopped = await agent.stop(repo);
    assert.equal(stopped?.decision, undefined);
    assert.match(
      stripVTControlCharacters(stopped?.systemMessage ?? ""),
      /tests not judged: no report from the turn start to compare its cycle with/,
    );
  });

  watchTest(
    "sends the agent back with the lines a failed build prints after the line that ends its cycle",
    async (agent) => {
      const repo = watched(agent);
      await agent.prompt(repo);
      writeFileSync(join(repo, "a.ts"), "syntax");
      const stopped = await agent.stop(repo);
      assert.equal(stopped?.decision, "block");
      assert.match(stopped?.reason ?? "", /^build failed\nerror: a\.ts$/m);
    },
  );

  watchTest("skips the gate without waiting on the watch when the turn changes no file it looks at", async (agent) => {
    const repo = watched(agent);
    await agent.prompt(repo);
    writeFileSync(join(repo, "notes.md"), "words");
    const asked = statSync(join(repo, "watch.sync")).mtimeMs;
    const stopped = await agent.stop(repo);
    // The engine asks a watch for a cycle by touching its sync file: left as it was, the watch was not asked.
    assert.equal(statSync(join(repo, "watch.sync")).mtimeMs, asked);
    assert.match(stripVTControlCharacters(stopped?.systemMessage ?? ""), /no gate looks at the 1 changed file/);
  });

  watchTest("leaves out a gate whose watch is wrong, says why, and still runs the others", async (agent) => {
    for (const [entry, why] of [
      [gate(["watch.mjs", "{files}"]), /tests not run, its entry is wrong: a watch outlives the turn/],
      [gate(["watch.mjs", "--since={turn}"]), /tests not run, its entry is wrong: a watch outlives the turn/],
      [gate(undefined, { failed: "(" }), /tests not run, its entry is wrong: watch\.failed is a regular expression/],
      [gate(undefined, { cycleEnd: undefined }), /watch\.cycleEnd is a regular expression/],
      [gate(undefined, { debounce: 1 }), /unknown field watch\.debounce/],
      [gate(undefined, { sync: undefined }), /watch\.sync is a file of the repo the watch opens a cycle for/],
      [gate(undefined, { sync: "../watch.sync" }), /watch\.sync is a file of the repo/],
      [gate(undefined, { frozen: "(" }), /watch\.frozen is a regular expression/],
      [{ ...gate(), compare: "turn-start" }, /a compared watch fails on the lines its cycle added: no watch\.failed/],
    ] as const) {
      const repo = agent.repo(
        JSON.stringify({ gates: [entry, { name: "fail", severity: "error", files: "\\.ts$", run: ["false"] }] }),
      );
      await agent.prompt(repo);
      writeFileSync(join(repo, "a.ts"), "broken");
      const stopped = await agent.stop(repo);
      assert.match(stopped?.reason ?? "", /^## fail$/m);
      assert.match(stripVTControlCharacters(stopped?.systemMessage ?? ""), why);
    }
  });

  watchTest(
    "judges a change made while the watch built for the first time, after it read the files, before it looked for changes",
    async (agent) => {
      const repo = watched(agent, gate(["watch.mjs", "events.log", "300", "1500"]));
      writeFileSync(join(repo, "a.ts"), "fine");
      await agent.prompt(repo);
      await events(repo, 1);
      writeFileSync(join(repo, "a.ts"), "broken");
      assertSentBackFor(await agent.stop(repo), "a.ts");
    },
  );

  watchTest(
    "judges a change the watch missed, when a change of another file opens the cycle its own touch did not",
    async (agent) => {
      // The watch says its first cycle has ended 600 ms before it looks for changes: a touch made in between is lost.
      const repo = watched(agent, gate(["watch.mjs", "events.log", "100", "1500", "", "600"]));
      writeFileSync(join(repo, "a.ts"), "fine");
      writeFileSync(join(repo, "other.ts"), "fine");
      await agent.prompt(repo);
      await events(repo, 1);
      writeFileSync(join(repo, "a.ts"), "broken");
      // Another gate, or another session, keeps changing a file meanwhile: the watch opens a cycle for it, which is
      // no answer to a touch the watch did not see.
      const other = setInterval(() => utimesSync(join(repo, "other.ts"), new Date(), new Date()), 50);
      setTimeout(() => clearInterval(other), 3000);
      try {
        assertSentBackFor(await agent.stop(repo), "a.ts");
      } finally {
        clearInterval(other);
      }
    },
  );

  watchTest(
    "starts the watch again for a file created since it started, when it lists such files only as it starts",
    async (agent) => {
      const repo = watched(agent, gate(["watch.mjs", "events.log", "300", "0", "known"], { frozen: "\\.ts$" }));
      await pastFirstCycle(agent, repo);
      writeFileSync(join(repo, "b.ts"), "broken");
      const stopped = await agent.stop(repo);
      assertSentBackFor(stopped, "b.ts");
      // Started once more, and once only, to read the file it did not know: the next stop finds a watch that knows it.
      assertSentBackFor(await agent.stop(repo), "b.ts");
      assert.deepEqual(await events(repo, 3), ["started", "stopped", "started"]);
    },
  );

  watchTest(
    "starts the watch again for a file deleted since it started, when it lists such files only as it starts",
    async (agent) => {
      const repo = watched(agent, gate(["watch.mjs", "events.log", "300", "0", "known"], { frozen: "\\.ts$" }));
      writeFileSync(join(repo, "b.ts"), "fine");
      await pastFirstCycle(agent, repo);
      rmSync(join(repo, "b.ts"));
      const stopped = await agent.stop(repo);
      assert.equal(stopped?.decision, undefined, stopped?.reason);
      assert.deepEqual(await events(repo, 3), ["started", "stopped", "started"]);
    },
  );

  watchTest("keeps the watch for a file created since it started, when it finds such files itself", async (agent) => {
    const repo = watched(agent, gate(["watch.mjs", "events.log"]));
    await pastFirstCycle(agent, repo);
    writeFileSync(join(repo, "b.ts"), "broken");
    assertSentBackFor(await agent.stop(repo), "b.ts");
    assert.deepEqual(await events(repo, 1), ["started"]);
  });

  watchTest(
    "waits for a watch that is slow to see a change, and judges the turn on the cycle it asked for",
    async (agent) => {
      const repo = watched(agent, gate(["watch.mjs", "", "1000"]));
      await agent.prompt(repo);
      writeFileSync(join(repo, "a.ts"), "broken");
      assertSentBackFor(await agent.stop(repo), "a.ts");
    },
  );

  watchTest("judges a change to a file the watch never reads on the cycle the watch answers with", async (agent) => {
    const stopped = await stopOnUnreadFile(agent, watched(agent));
    // The watch answers the engine as for any other turn, so the gate is judged, not out of time.
    assert.equal(stopped?.decision, undefined);
    assert.match(stripVTControlCharacters(stopped?.systemMessage ?? ""), /1\/1 gates green/);
  });

  watchTest(
    "shows out of time, never green, a watch that opens no cycle when asked, whatever its last cycle says",
    async (agent) => {
      // A sync file the watch does not look at: it never answers, so no cycle is known to hold the turn.
      const repo = watched(agent, { ...gate(undefined, { sync: "other.sync" }), timeoutSeconds: 3 });
      writeFileSync(join(repo, "other.sync"), "");
      const stopped = await stopOnUnreadFile(agent, repo);
      assert.equal(stopped?.decision, undefined);
      assert.match(stripVTControlCharacters(stopped?.systemMessage ?? ""), /0\/1 gates green in .* · 1 out of time/);
    },
  );

  watchTest("judges, at the next stop the watch answers, the files of a turn it was out of time for", async (agent) => {
    // A first cycle much longer than the time of the gate: the stop of the first turn is out of time, even when a
    // busy machine makes the prompt before it slow.
    const repo = watched(agent, { ...gate(["watch.mjs", "", "300", "5500"]), timeoutSeconds: 2 });
    writeFileSync(join(repo, "a.ts"), "fine");
    await agent.prompt(repo);
    // Broken once the watch has read it, and before it looks for changes: it never sees this change by itself.
    await new Promise((resolve) => setTimeout(resolve, 1000));
    writeFileSync(join(repo, "a.ts"), "broken");
    const late = await agent.stop(repo);
    assert.match(stripVTControlCharacters(late?.systemMessage ?? ""), /1 out of time/);
    await new Promise((resolve) => setTimeout(resolve, 3000));
    // The next turn changes another file: the one the watch still owes a cycle for is asked for again with it.
    await agent.prompt(repo);
    writeFileSync(join(repo, "b.ts"), "fine");
    assertSentBackFor(await agent.stop(repo), "a.ts");
  });

  watchTest("fails a watch whose sync file does not exist, and says so", async (agent) => {
    const repo = watched(agent, gate(undefined, { sync: "missing.sync" }));
    await assertFailsACleanTurn(agent, repo, /its watch\.sync, missing\.sync, does not exist/);
  });

  watchTest("judges each of two sessions that stop at the same instant on the watch they share", async (agent) => {
    const repo = watched(agent);
    const other = session();
    try {
      await agent.prompt(repo);
      await other.prompt(repo);
      writeFileSync(join(repo, "a.ts"), "broken");
      const stops = await Promise.all([agent.stop(repo), other.stop(repo)]);
      for (const stopped of stops) assertSentBackFor(stopped, "a.ts");
    } finally {
      other.cleanup();
    }
  });

  watchTest(
    "sends the agent back with the last lines of a watch that exited, and starts it again at the next prompt",
    async (agent) => {
      const repo = watched(agent);
      await agent.prompt(repo);
      writeFileSync(join(repo, "a.ts"), "crash");
      const stopped = await agent.stop(repo);
      assert.equal(stopped?.decision, "block");
      assert.match(
        stopped?.reason ?? "",
        /^## tests\nThis gate broke instead of reporting: .*\nThe watch stopped\. Its last lines:\n(.+\n)*crashing on a\.ts$/m,
      );
      writeFileSync(join(repo, "a.ts"), "fixed");
      await agent.prompt(repo);
      writeFileSync(join(repo, "b.ts"), "broken");
      assert.match((await agent.stop(repo))?.reason ?? "", /^## tests\nFAIL b\.ts$/m);
    },
  );

  watchTest("starts the watch as soon as the session starts", async (agent) => {
    const repo = watched(agent, gate(["watch.mjs", "events.log"]));
    assert.equal(await agent.start(repo, "startup"), undefined);
    assert.deepEqual(await events(repo, 1), ["started"]);
  });

  watchTest(
    "stops the watch another version of the engine started for the gate, once its last session uses the one of this version",
    async (agent) => {
      const repo = watched(agent);
      const older = watchOfAnotherVersion(repo, [agent.id]);
      try {
        await agent.prompt(repo);
        assert.equal(await older.stoppedWithin(3000), true);
      } finally {
        older.remove();
      }
    },
  );

  watchTest(
    "keeps the watch of another version that another session still uses, and the one of another repo",
    async (agent) => {
      const repo = watched(agent);
      const shared = watchOfAnotherVersion(repo, [agent.id, "neighbour"]);
      const elsewhere = watchOfAnotherVersion(agent.repo(), [agent.id]);
      try {
        await agent.prompt(repo);
        assert.equal(await shared.stoppedWithin(1000), false);
        assert.equal(await elsewhere.stoppedWithin(0), false);
      } finally {
        shared.remove();
        elsewhere.remove();
      }
    },
  );

  watchTest("shares one watch between two sessions of the same repo", async (agent) => {
    const repo = watched(agent, gate(["watch.mjs", "events.log"]));
    const other = session();
    try {
      await agent.start(repo, "startup");
      await agent.prompt(repo);
      await other.start(repo, "startup");
      await other.prompt(repo);
      assert.deepEqual(await events(repo, 1), ["started"]);
    } finally {
      other.cleanup();
    }
  });

  watchTest(
    "stops the watch when the last session of its repo ends, and keeps it while another one uses it",
    async (agent) => {
      const repo = watched(agent, gate(["watch.mjs", "events.log"]));
      const other = session();
      try {
        await agent.start(repo, "startup");
        await other.prompt(repo);
        assert.equal(await agent.end(repo), undefined);
        assert.deepEqual(await events(repo, 2), ["started"]);
        await other.end(repo);
        assert.deepEqual(await events(repo, 2), ["started", "stopped"]);
      } finally {
        other.cleanup();
      }
    },
  );

  watchTest("asks to install a watch program this machine does not have, and leaves the gate off", async (agent) => {
    const repo = watched(agent, gate(["no-such-watcher"]));
    const asked = await agent.prompt(repo);
    assert.match(asked?.hookSpecificOutput?.additionalContext ?? "", /- tests: no-such-watcher is not installed/);
    writeFileSync(join(repo, "a.ts"), "broken");
    const stopped = await agent.stop(repo);
    assert.equal(stopped?.decision, undefined);
    assert.match(
      stripVTControlCharacters(stopped?.systemMessage ?? ""),
      /tests not run: no-such-watcher is not installed/,
    );
  });

  watchTest("starts one watch when two sessions start at the same instant, each in its own process", async (agent) => {
    const repo = watched(agent, gate(["watch.mjs", "events.log"]));
    const sessions = [`test-${randomUUID()}`, `test-${randomUUID()}`];
    const hook = (id: string) =>
      new Promise((resolve) => {
        const child = spawn(process.execPath, [CLI, "hook", "session-start"], {
          stdio: ["pipe", "ignore", "ignore"],
        });
        child.on("exit", resolve);
        child.stdin.end(
          JSON.stringify({ session_id: id, cwd: repo, hook_event_name: "SessionStart", source: "startup" }),
        );
      });
    const end = (id: string) => handleHook("session-end", JSON.stringify({ session_id: id, cwd: repo }));
    try {
      await Promise.all(sessions.map(hook));
      assert.deepEqual(await events(repo, 2), ["started"]);
    } finally {
      for (const id of sessions) await end(id);
    }
    // The watch stops with the last session, writing in the repo: it is removed only once the watch is done.
    assert.deepEqual(await events(repo, 2), ["started", "stopped"]);
  });

  watchTest(
    "keeps every session of a watch that starts again, and stops it only when the last of them ends",
    async (agent) => {
      const repo = watched(agent, gate(["watch.mjs", "events.log"]));
      const other = session();
      try {
        await agent.prompt(repo);
        await other.prompt(repo);
        writeFileSync(join(repo, "a.ts"), "crash");
        await agent.stop(repo);
        writeFileSync(join(repo, "a.ts"), "fixed");
        await agent.prompt(repo);
        assert.deepEqual(await events(repo, 2), ["started", "started"]);
        await agent.end(repo);
        assert.deepEqual(await events(repo, 3), ["started", "started"]);
        await other.end(repo);
        assert.deepEqual(await events(repo, 3), ["started", "started", "stopped"]);
      } finally {
        other.cleanup();
      }
    },
  );

  watchTest(
    "shows out of time, without sending the agent back, a watch whose cycle is still open when time runs out",
    async (agent) => {
      const repo = watched(agent, { ...gate(undefined, { cycleEnd: "^never$" }), timeoutSeconds: 2 });
      await agent.prompt(repo);
      writeFileSync(join(repo, "a.ts"), "broken");
      const stopped = await agent.stop(repo);
      assert.equal(stopped?.decision, undefined);
      assert.match(stripVTControlCharacters(stopped?.systemMessage ?? ""), /0\/1 gates green in .* · 1 out of time/);
    },
  );
});
