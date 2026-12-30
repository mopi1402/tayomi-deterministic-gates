import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { codeOf, coverageOf, functionsOf, lcovOf, saidEnv, withLlvm } from "./new-crap-cargo.ts";

function complexities(text: string): Record<string, number> {
  return Object.fromEntries(functionsOf(text).map(({ name, complexity }) => [name, complexity]));
}

describe("codeOf", () => {
  test("writes a comment as spaces and a string or a char as zeros, and keeps every line where it is", () => {
    assert.equal(codeOf('let a = "if {"; // if'), "let a = 000000;      ");
    assert.equal(
      codeOf("/* if /* if */ if */ let b = '{';\nlet c = 1;"),
      "                     let b = 000;\nlet c = 1;",
    );
    assert.equal(codeOf('let c = r#"a "if" b"#; let d = "\\"";'), "let c = 0000000000000; let d = 0000;");
  });

  test("leaves a lifetime as code, where a char starts with the same quote", () => {
    assert.equal(codeOf("fn f<'a>(x: &'a str) { '\\n'; }"), "fn f<'a>(x: &'a str) { 0000; }");
  });
});

describe("functionsOf", () => {
  test("gives each function its name and the lines it stands on, and leaves out one with no body", () => {
    const text = ["trait Shown {", "    fn show(&self);", "}", "", "fn one() {", "    two();", "}", "fn two() {}"].join(
      "\n",
    );
    assert.deepEqual(functionsOf(text), [
      { name: "one", line: 5, endLine: 7, complexity: 1 },
      { name: "two", line: 8, endLine: 8, complexity: 1 },
    ]);
  });

  test("counts a condition, a loop, a joined condition and an error sent back", () => {
    assert.deepEqual(
      complexities(
        [
          "fn plain() { run() }",
          "fn asked(a: bool) { if a { run() } else if !a { stop() } }",
          "fn looped(list: &[u8]) { for one in list { run() } while more() { run() } }",
          'fn joined(a: &str, b: bool) -> bool { a == "x" && b || !b }',
          "fn sent() -> Result<(), String> { read()?; write()?; Ok(()) }",
        ].join("\n"),
      ),
      { plain: 1, asked: 3, looped: 3, joined: 3, sent: 3 },
    );
  });

  test("counts the arms of a match after the first", () => {
    assert.deepEqual(complexities("fn told(n: u8) -> u8 { match n { 0 => 1, 1 => 2, _ => 3 } }"), { told: 3 });
  });

  test("does not count a closure that takes nothing, a reference to a reference, nor a bound that may not hold", () => {
    assert.deepEqual(
      complexities(
        [
          "fn quiet<T: ?Sized>(x: &&T) -> impl Fn() { let y = &&x; std::thread::spawn(move || run()); || run() }",
          "fn bound<F: for<'a> Fn(&'a str)>(f: F) { f(\"if\") }",
        ].join("\n"),
      ),
      { quiet: 1, bound: 1 },
    );
  });

  test("counts what a nested function holds for the nested one, and a closure for the function it is written in", () => {
    assert.deepEqual(
      complexities("fn outer(a: bool) { fn inner(b: bool) { if b { run() } } let f = |c: bool| if c { run() }; }"),
      { outer: 2, inner: 2 },
    );
  });
});

describe("lcovOf and coverageOf", () => {
  const report = ["SF:/repo/src/a.rs", "DA:1,2", "DA:2,0", "DA:3,1", "DA:4,0", "DA:6,0", "end_of_record"].join("\n");
  const outer = { name: "outer", line: 1, endLine: 4, complexity: 1 };
  const inner = { name: "inner", line: 2, endLine: 2, complexity: 1 };
  const never = { name: "never", line: 6, endLine: 6, complexity: 1 };

  test("reads how many times each line of each file ran", () => {
    assert.deepEqual(
      [...(lcovOf(report).get("/repo/src/a.rs") ?? [])],
      [
        [1, 2],
        [2, 0],
        [3, 1],
        [4, 0],
        [6, 0],
      ],
    );
  });

  test("gives the share of the counted lines of a function that ran, without the lines of a nested one", () => {
    const lines = lcovOf(report).get("/repo/src/a.rs");
    assert.equal(coverageOf(lines, outer, [outer, inner, never]), 2 / 3);
    assert.equal(coverageOf(lines, inner, [outer, inner, never]), 0);
  });

  test("says a function did not run when the report counts none of its lines, or does not know its file", () => {
    const lines = lcovOf(report).get("/repo/src/a.rs");
    assert.equal(coverageOf(lines, { ...never, line: 9, endLine: 9 }, [outer]), 0);
    assert.equal(coverageOf(undefined, outer, [outer]), 0);
  });
});

describe("withLlvm", () => {
  const homebrew = (path: string) => path.startsWith("/opt/homebrew/opt/llvm/bin/");

  test("names the tools of the LLVM of Homebrew, where the environment names none", () => {
    assert.deepEqual(withLlvm({ HOME: "/home" }, homebrew), {
      HOME: "/home",
      LLVM_COV: "/opt/homebrew/opt/llvm/bin/llvm-cov",
      LLVM_PROFDATA: "/opt/homebrew/opt/llvm/bin/llvm-profdata",
    });
  });

  test("leaves the environment as it is when it names one, or when no Homebrew has them", () => {
    assert.deepEqual(withLlvm({ LLVM_COV: "/mine" }, homebrew), { LLVM_COV: "/mine" });
    assert.deepEqual(
      withLlvm({ HOME: "/home" }, () => false),
      { HOME: "/home" },
    );
  });
});

describe("saidEnv", () => {
  test("reads the variables cargo-llvm-cov says a build of one's own needs, quoted or not", () => {
    const said =
      "LLVM_PROFILE_FILE='/repo/target/my tool-%p-%12m.profraw'\nCARGO_LLVM_COV=1\nRUSTC_WRAPPER=/bin/cargo-llvm-cov\n";
    assert.deepEqual(saidEnv(said), {
      LLVM_PROFILE_FILE: "/repo/target/my tool-%p-%12m.profraw",
      CARGO_LLVM_COV: "1",
      RUSTC_WRAPPER: "/bin/cargo-llvm-cov",
    });
  });
});
