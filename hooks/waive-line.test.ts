import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { hideWaives } from "./waive-line.ts";

const WAIVE = '[deterministic-gates:lint]: waive "the rule contradicts the task"';

describe("hideWaives", () => {
  test("takes out every waive line with its line ending, and leaves the rest as it is", () => {
    const text = ["I leave a gate red.", "", WAIVE, "[deterministic-gates:tests]: waive (a question first)", "End."];
    assert.equal(hideWaives(text.join("\n")), "I leave a gate red.\n\nEnd.");
  });

  test("leaves another tag, prose quoting the syntax, and a line with no reason", () => {
    const text = [
      '[view:lint]: waive "not ours"',
      `Write ${WAIVE} to waive it.`,
      "[deterministic-gates:lint]: waive",
    ].join("\n");
    assert.equal(hideWaives(text), text);
  });
});
