import assert from "node:assert/strict";
import { rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, beforeEach, describe, test } from "node:test";
import { stripVTControlCharacters } from "node:util";
import { judge } from "../core/send-back.ts";
import { git, outcome, ran } from "../testing.ts";
import { parseHookInput, stopOutput } from "./hook.ts";
import { session } from "./testing.ts";

// A check that runs these tests says there is no turn, through the environment they inherit: they start without it.
delete process.env.GATES_NO_TURN;

describe("parseHookInput", () => {
  test("keeps the fields it knows, with their types, and nothing from text it cannot read", () => {
    const text = '{"session_id":"s","stop_hook_active":true,"cwd":"/r","last_assistant_message":"done","other":1}';
    assert.deepEqual(parseHookInput(text), {
      session_id: "s",
      stop_hook_active: true,
      cwd: "/r",
      last_assistant_message: "done",
    });
    assert.deepEqual(parseHookInput('{"session_id":3}'), {});
    assert.deepEqual(parseHookInput("not json"), {});
  });
});

describe("stopOutput", () => {
  // A first stop of a turn, with no waive line.
  const firstStop = (turn: ReturnType<typeof ran>) => stopOutput(turn, judge(turn, [], ["lint", "dead", "tests"], 5));

  test("only shows the summary when every gate passes", () => {
    const output = firstStop(ran([outcome("lint", true)]));
    assert.equal(output.decision, undefined);
    assert.ok(output.systemMessage);
  });

  test("sends the agent back with the reports of the failed gates, and how to waive one", () => {
    const output = firstStop(ran([outcome("lint", false), outcome("dead", true)]));
    assert.equal(output.decision, "block");
    assert.match(output.reason ?? "", /## lint\nlint report/);
    assert.match(output.reason ?? "", /^\[deterministic-gates:<gate>\]: waive "<reason>"$/m);
    assert.match(output.reason ?? "", /This is send-back 1 of 5\./);
    assert.match(stripVTControlCharacters(output.systemMessage), /the agent is sent back to fix it \(1 of 5\)/);
  });

  test("never sends the agent back for a gate out of time, and shows it apart from the green and the red", () => {
    const late = { ...outcome("tests", false), timedOut: true };
    const output = firstStop(ran([outcome("lint", true), late]));
    assert.equal(output.decision, undefined);
    assert.match(stripVTControlCharacters(output.systemMessage), /1\/2 gates green in .* · 1 out of time/);
    assert.match(stripVTControlCharacters(output.systemMessage), /⏱ tests/);
    const both = firstStop(ran([outcome("lint", false), late]));
    assert.equal(both.decision, "block");
    assert.doesNotMatch(both.reason ?? "", /## tests/);
  });

  test("shows a waived gate in its own colour with the reason under it, and hands back", () => {
    const turn = ran([outcome("lint", false), outcome("dead", true)]);
    const output = stopOutput(turn, judge(turn, [{ gate: "lint", reason: "kept as asked" }], ["lint", "dead"], 5));
    assert.equal(output.decision, undefined);
    const lines = stripVTControlCharacters(output.systemMessage).split("\n");
    assert.match(lines[0] ?? "", /1\/2 gates green in .* · 1 waived$/);
    assert.match(lines[1] ?? "", /^\u26A0\uFE0E lint /);
    assert.equal(lines[2], "  * kept as asked");
    assert.match(output.systemMessage, /\x1b\[1;38;5;208m/);
  });
});

describe("handleHook", () => {
  let agent: ReturnType<typeof session>;

  beforeEach(() => {
    agent = session();
  });

  afterEach(() => {
    agent.cleanup();
  });

  test("does nothing outside git, or in a repo with no gates file, at the prompt as at the stop", async () => {
    const folder = agent.folder();
    assert.equal(await agent.prompt(folder), undefined);
    assert.equal(await agent.stop(folder), undefined);
    git(folder, ["init", "--quiet"]);
    assert.equal(await agent.prompt(folder), undefined);
    assert.equal(await agent.stop(folder), undefined);
    writeFileSync(join(folder, ".gates.json"), JSON.stringify({ gates: [] }));
    assert.ok(await agent.stop(folder));
  });

  /** What the agent is sent back with, in a repo of these gates, whose script said.mjs fails as given. */
  async function sentBack(gates: object, said: string): Promise<string> {
    const repo = agent.repo(JSON.stringify(gates));
    writeFileSync(join(repo, "said.mjs"), said);
    await agent.prompt(repo);
    writeFileSync(join(repo, "a.ts"), "1");
    return (await agent.stop(repo))?.reason ?? "";
  }

  test("sends the agent back with the prompts of the repo, and tells a gate when its own is replaced", async () => {
    const said = 'console.log(`own line: ${process.env.GATES_PROMPT_REPLACED ?? "kept"}`); process.exit(1);';
    const gate = { severity: "error", files: "\\.ts$", run: ["said.mjs"] };
    const gates = [
      { ...gate, name: "added", prompt: "Never edit src/generated." },
      { ...gate, name: "replaced", prompt: { replace: "Waive it, naming the file." } },
    ];
    const reason = await sentBack({ prompts: { sendBack: "Ask before a refactor." }, gates }, said);
    assert.match(reason, /settle a question first\.\n\nAsk before a refactor\./);
    assert.match(reason, /## added\nNever edit src\/generated\.\nown line: kept/);
    assert.match(reason, /## replaced\nWaive it, naming the file\.\nown line: 1/);
  });

  test("never tells the command of a gate that there is no turn: the agent stops at the end of one", async () => {
    const said = 'console.log(`no turn: ${process.env.GATES_NO_TURN ?? "unset"}`); process.exit(1);';
    const gates = [{ name: "said", severity: "error", files: "\\.ts$", run: ["said.mjs"] }];
    assert.match(await sentBack({ gates }, said), /## said\nno turn: unset/);
  });

  test("sends of the reports what the repo keeps: no omitted line, and no more characters than its total", async () => {
    const said =
      'console.log(["noise", ...Array.from({ length: 300 }, (_, at) => `problem ${at}`)].join("\\n")); process.exit(1);';
    const gate = { name: "list", severity: "error", files: "\\.ts$", run: ["said.mjs"], omitLines: "^noise$" };
    const reason = await sentBack({ maxTotalReportChars: 500, gates: [gate] }, said);
    const report = reason.slice(reason.indexOf("## list"));
    assert.ok(report.startsWith("## list\nproblem 0\n"));
    assert.ok(report.length < 560, String(report.length));
  });

  test("sends the agent back for a gate that broke before its turn too, told to repair it", async () => {
    const gate = { name: "types", severity: "error", files: "\\.ts$", run: ["said.mjs"], compare: "turn-start" };
    const reason = await sentBack({ gates: [gate] }, 'console.log("Cannot find module x"); process.exit(1);');
    assert.match(reason, /^## types\nThis gate broke instead of reporting: .*\nCannot find module x$/m);
  });

  test("checks the repo the turn started in, whatever folder the agent stops in, its retry included", async () => {
    const started = agent.repo();
    const elsewhere = agent.repo();
    await agent.prompt(started);
    writeFileSync(join(started, "a.ts"), "1");
    assert.equal((await agent.stop(elsewhere))?.decision, "block");
    assert.match((await agent.stop(elsewhere, true))?.systemMessage ?? "", /sent back to fix it \(2 of 5\)/);
  });

  test("checks the folder the agent stops in, when no turn is in progress", async () => {
    const started = agent.repo();
    const elsewhere = agent.repo();
    await agent.prompt(started);
    await agent.stop(started);
    assert.match((await agent.stop(elsewhere))?.systemMessage ?? "", /no turn start recorded/);
  });

  test("checks the repo the agent stops in, after a prompt from a folder with no gates", async () => {
    const interrupted = agent.repo();
    const plain = agent.folder();
    const stopped = agent.repo();
    await agent.prompt(interrupted);
    await agent.prompt(plain);
    writeFileSync(join(stopped, "b.ts"), "1");
    assert.equal((await agent.stop(stopped))?.decision, "block");
  });

  // A turn interrupted in one repo, a whole turn in another, then a prompt back in the first.
  async function resumedAfterAnotherRepo(): Promise<string> {
    const interrupted = agent.repo();
    const other = agent.repo();
    await agent.prompt(interrupted);
    writeFileSync(join(interrupted, "a.ts"), "1");
    await agent.prompt(other);
    await agent.stop(other);
    await agent.prompt(interrupted);
    return interrupted;
  }

  test("checks an interrupted turn with the next turn of its repo, even after a turn in another repo", async () => {
    const interrupted = await resumedAfterAnotherRepo();
    assert.equal((await agent.stop(interrupted))?.decision, "block");
  });

  test("checks a resumed turn in its repo, whatever folder the agent stops in", async () => {
    await resumedAfterAnotherRepo();
    assert.equal((await agent.stop(agent.folder()))?.decision, "block");
  });

  test("never follows a checked turn into a retry of another one", async () => {
    const checked = agent.repo();
    const plain = agent.folder();
    const stopped = agent.repo();
    await agent.prompt(checked);
    await agent.stop(checked);
    await agent.prompt(plain);
    writeFileSync(join(stopped, "b.ts"), "1");
    // Another plugin's stop hook can block, so a retry may be the first stop the engine sees of a turn.
    assert.match(stripVTControlCharacters((await agent.stop(stopped, true))?.systemMessage ?? ""), /✗ fail/);
  });

  test("checks a turn with the gates it started with, even after the agent deleted the gates file", async () => {
    const repo = agent.repo();
    await agent.prompt(repo);
    rmSync(join(repo, ".gates.json"));
    writeFileSync(join(repo, "a.ts"), "1");
    assert.equal((await agent.stop(repo))?.decision, "block");
  });

  test("tells the owner at the stop too, when the gates of the repo the prompt came from cannot run", async () => {
    const interrupted = agent.repo();
    const unreadable = agent.repo("{");
    await agent.prompt(interrupted);
    await agent.prompt(unreadable);
    assert.match((await agent.stop(unreadable))?.systemMessage ?? "", /could not run/);
  });

  test("tells only the owner why the gates cannot run, instead of crashing", async () => {
    const unreadable = agent.repo("{");
    for (const output of [await agent.prompt(unreadable), await agent.stop(unreadable)]) {
      assert.equal(output?.decision, undefined);
      assert.match(output?.systemMessage ?? "", /could not run: \.gates\.json is not valid JSON/);
    }
  });

  describe("a gate whose tool this machine does not have", () => {
    const gates = JSON.stringify({
      gates: [
        { name: "lint", severity: "error", files: "\\.ts$", run: ["no-such-tool", "{files}"] },
        { name: "fail", severity: "error", files: "\\.ts$", run: ["false"] },
      ],
    });

    test("asks the agent once to install the tool, and tells the owner which gate is off", async () => {
      const repo = agent.repo(gates);
      const asked = await agent.prompt(repo);
      assert.match(asked?.hookSpecificOutput?.additionalContext ?? "", /- lint: no-such-tool is not installed/);
      assert.match(asked?.hookSpecificOutput?.additionalContext ?? "", /stay off until they are installed/);
      assert.match(stripVTControlCharacters(asked?.systemMessage ?? ""), /1 gate is off, a tool is missing/);
      assert.equal(await agent.prompt(repo), undefined);
    });

    test("asks in the words of the repo, when it has a prompt for the missing tools", async () => {
      const repo = agent.repo(
        JSON.stringify({ ...JSON.parse(gates), prompts: { missingTools: { replace: "Run make tools." } } }),
      );
      const asked = (await agent.prompt(repo))?.hookSpecificOutput?.additionalContext ?? "";
      assert.match(asked, /- lint: no-such-tool is not installed.*\nRun make tools\.$/);
    });

    test("asks again once the session starts again or resumes, never after a compaction", async () => {
      const repo = agent.repo(gates);
      await agent.prompt(repo);
      await agent.start(repo, "compact");
      assert.equal(await agent.prompt(repo), undefined);
      await agent.start(repo, "resume");
      assert.ok((await agent.prompt(repo))?.hookSpecificOutput);
    });

    test("asks again when the list of missing tools changes", async () => {
      const repo = agent.repo(gates);
      await agent.prompt(repo);
      const more = JSON.parse(gates) as { gates: object[] };
      more.gates.push({ name: "types", severity: "error", files: "\\.ts$", run: ["no-other-tool"] });
      writeFileSync(join(repo, ".gates.json"), JSON.stringify(more));
      assert.match((await agent.prompt(repo))?.hookSpecificOutput?.additionalContext ?? "", /- types: no-other-tool/);
    });

    test("sends the agent back for the gates that ran, never for the one that could not", async () => {
      const repo = agent.repo(gates);
      await agent.prompt(repo);
      writeFileSync(join(repo, "a.ts"), "1");
      const stopped = await agent.stop(repo);
      assert.equal(stopped?.decision, "block");
      assert.match(stopped?.reason ?? "", /^## fail$/m);
      assert.doesNotMatch(stopped?.reason ?? "", /^## lint$/m);
      assert.match(stripVTControlCharacters(stopped?.systemMessage ?? ""), /lint not run: no-such-tool/);
    });
  });

  describe("a turn that sends the agent back until each red gate is fixed or waived", () => {
    // Fails, saying what the file holds, while the file it is given exists.
    const RED_IF = [
      'import { existsSync, readFileSync } from "node:fs";',
      'const [, , file = ""] = process.argv;',
      "if (existsSync(file)) {",
      "  console.log(`problem in ${file}: ${readFileSync(file, 'utf8')}`);",
      "  process.exit(1);",
      "}",
    ].join("\n");

    // Gate a fails while a.bad exists, gate b while b.bad does.
    async function turn(settings: object = {}): Promise<string> {
      const gates = ["a", "b"].map((name) => ({
        name,
        severity: "error",
        files: "\\.bad$",
        run: ["red-if.mjs", `${name}.bad`],
      }));
      const repo = agent.repo(JSON.stringify({ gates, ...settings }));
      writeFileSync(join(repo, "red-if.mjs"), RED_IF);
      await agent.prompt(repo);
      return repo;
    }

    const waive = (gate: string, reason: string) => `I leave it.\n\n[deterministic-gates:${gate}]: waive "${reason}"`;
    const shown = (output: { systemMessage?: string } | undefined) =>
      stripVTControlCharacters(output?.systemMessage ?? "");

    test("tells the agent how to act once a session, and again once it starts again, a compaction included", async () => {
      const told = /a silenced rule/;
      const repo = await turn();
      writeFileSync(join(repo, "a.bad"), "x");
      assert.match((await agent.stop(repo))?.reason ?? "", told);
      const again = (await agent.stop(repo, true))?.reason ?? "";
      assert.doesNotMatch(again, told);
      assert.match(again, /\[deterministic-gates:<gate>\]: waive "<reason>"/);
      await agent.prompt(repo);
      writeFileSync(join(repo, "a.bad"), "y");
      const nextTurn = (await agent.stop(repo))?.reason ?? "";
      assert.match(nextTurn, /problem in a\.bad: y/);
      assert.doesNotMatch(nextTurn, told);
      await agent.start(repo, "compact");
      await agent.prompt(repo);
      writeFileSync(join(repo, "a.bad"), "z");
      assert.match((await agent.stop(repo))?.reason ?? "", told);
    });

    test("tells the agent how to act in each repo of a session, whose own words may differ", async () => {
      const first = await turn();
      writeFileSync(join(first, "a.bad"), "x");
      assert.match((await agent.stop(first))?.reason ?? "", /a silenced rule/);
      const second = await turn();
      writeFileSync(join(second, "a.bad"), "x");
      assert.match((await agent.stop(second))?.reason ?? "", /a silenced rule/);
    });

    test("sends the agent back again while a gate it did not waive stays red", async () => {
      const repo = await turn();
      writeFileSync(join(repo, "a.bad"), "x");
      assert.equal((await agent.stop(repo))?.decision, "block");
      const again = await agent.stop(repo, true);
      assert.equal(again?.decision, "block");
      assert.match(again?.reason ?? "", /This is send-back 2 of 5\./);
    });

    test("catches a fix that breaks another gate, still from the turn start", async () => {
      const repo = await turn();
      writeFileSync(join(repo, "a.bad"), "x");
      await agent.stop(repo);
      rmSync(join(repo, "a.bad"));
      writeFileSync(join(repo, "b.bad"), "x");
      const again = await agent.stop(repo, true);
      assert.equal(again?.decision, "block");
      assert.match(again?.reason ?? "", /^## b$/m);
      assert.doesNotMatch(again?.reason ?? "", /^## a$/m);
    });

    test("hands back once the agent waives the red gate, and shows the owner why", async () => {
      const repo = await turn();
      writeFileSync(join(repo, "a.bad"), "x");
      await agent.stop(repo);
      const handed = await agent.stop(repo, true, waive("a", "kept as you asked"));
      assert.equal(handed?.decision, undefined);
      assert.match(shown(handed), /1 waived · after 1 send-back$/m);
      assert.match(shown(handed), /^\u26A0\uFE0E a .*\n {2}\* kept as you asked$/m);
    });

    test("takes a waiver given before any send-back", async () => {
      const repo = await turn();
      writeFileSync(join(repo, "a.bad"), "x");
      assert.equal((await agent.stop(repo, false, waive("a", "kept as you asked")))?.decision, undefined);
    });

    test("sends the agent back for another red gate, reminding it of its waiver, which holds while unchanged", async () => {
      const repo = await turn();
      writeFileSync(join(repo, "a.bad"), "x");
      writeFileSync(join(repo, "b.bad"), "x");
      await agent.stop(repo);
      const again = await agent.stop(repo, true, waive("a", "kept as you asked"));
      assert.equal(again?.decision, "block");
      assert.match(again?.reason ?? "", /Waived this turn, not to fix: a\./);
      assert.match(again?.reason ?? "", /^## b$/m);
      assert.doesNotMatch(again?.reason ?? "", /^## a$/m);
      rmSync(join(repo, "b.bad"));
      const handed = await agent.stop(repo, true);
      assert.equal(handed?.decision, undefined);
      assert.match(shown(handed), /\* kept as you asked/);
    });

    test("lets a waiver fall when the report of its gate changes, so the agent judges it again", async () => {
      const repo = await turn();
      writeFileSync(join(repo, "a.bad"), "one");
      await agent.stop(repo);
      writeFileSync(join(repo, "a.bad"), "two");
      const again = await agent.stop(repo, true, waive("a", "kept as you asked"));
      assert.equal(again?.decision, "block");
      assert.match(again?.reason ?? "", /Your waiver of a no longer holds: its report changed\./);
    });

    test("tells the agent when a waive line names no gate of the turn", async () => {
      const repo = await turn();
      writeFileSync(join(repo, "a.bad"), "x");
      await agent.stop(repo);
      const again = await agent.stop(repo, true, waive("aa", "typo"));
      assert.equal(again?.decision, "block");
      assert.match(again?.reason ?? "", /No gate is named aa\. The gates of this turn: a, b\./);
    });

    test("stops sending the agent back at the cap of the repo, and says so", async () => {
      const repo = await turn({ maxSendBacks: 2 });
      writeFileSync(join(repo, "a.bad"), "x");
      assert.equal((await agent.stop(repo))?.decision, "block");
      assert.equal((await agent.stop(repo, true))?.decision, "block");
      const capped = await agent.stop(repo, true);
      assert.equal(capped?.decision, undefined);
      assert.match(shown(capped), /stopped after 2 send-backs$/m);
    });

    test("never sends the agent back when the repo turns send-backs off", async () => {
      const repo = await turn({ maxSendBacks: 0 });
      writeFileSync(join(repo, "a.bad"), "x");
      const stopped = await agent.stop(repo);
      assert.equal(stopped?.decision, undefined);
      assert.match(shown(stopped), /send-backs are off$/m);
    });

    test("counts the send-backs of each turn from zero", async () => {
      const repo = await turn({ maxSendBacks: 1 });
      writeFileSync(join(repo, "a.bad"), "x");
      assert.equal((await agent.stop(repo))?.decision, "block");
      await agent.prompt(repo);
      writeFileSync(join(repo, "b.bad"), "x");
      assert.equal((await agent.stop(repo))?.decision, "block");
    });
  });

  test("tells the owner at the prompt that resumes an interrupted turn, when its gates cannot run any more", async () => {
    const interrupted = agent.repo();
    await agent.prompt(interrupted);
    writeFileSync(join(interrupted, ".gates.json"), "{");
    assert.match((await agent.prompt(interrupted))?.systemMessage ?? "", /could not run/);
  });
});
