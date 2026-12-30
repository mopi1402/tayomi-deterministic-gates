# The CRAP score, and the `no-new-crap` gate

A function with many branches that no test runs is the one a review finds ten tickets later. The CRAP score puts one number on that risk, and the `no-new-crap` gate refuses a turn that makes it worse.

This page says what the score counts, what the gate refuses, how it gets its numbers in each language, and where its time goes.

## The score

One score per function, from two numbers:

```
score = complexity² × (1 − coverage)³ + complexity
```

- **complexity**: how many paths go through the function. 1 for a function with no branch, plus 1 for each branch.
- **coverage**: the share of the function that the tests ran, from 0 to 1.

A function the tests run whole scores its complexity, and no more. A function no test runs scores its complexity squared, plus its complexity. The gate refuses a score above 30.

| complexity | coverage 0% | coverage 50% | coverage 80% | coverage 100% |
| ---------- | ----------- | ------------ | ------------ | ------------- |
| 3          | 12          | 4.1          | 3.1          | 3             |
| 5          | 30          | 8.1          | 5.2          | 5             |
| 6          | **42**      | 10.5         | 6.3          | 6             |
| 10         | **110**     | 22.5         | 10.8         | 10            |
| 20         | **420**     | **70**       | 23.2         | 20            |
| 35         | **1260**    | **188.1**    | **44.8**     | **35**        |

Three things to read in this table:

- Under a complexity of 6, nothing is refused, tested or not.
- From 6 to 30, tests decide: the more branches, the more of them the tests have to run.
- Above 30, no test is enough: the function has to be split.

## What the gate refuses

The gate is named `no-new-crap`, not `no-crap`: an old function with a bad score is the owner's business, not the turn's. A function is refused only when both hold:

- its score is above the limit;
- the turn made it what it is: the function is new, or the turn added a branch to it.

```mermaid
flowchart TD
    fn[A function of a changed file] --> scored{Score above 30?}
    scored -- no --> pass[Passes]
    scored -- yes --> was{Was it in the file as the turn started, by its name?}
    was -- no --> refused[Refused: the turn wrote it]
    was -- yes --> grew{Is its complexity higher than as the turn started?}
    grew -- yes --> refused
    grew -- no --> pass2[Passes: the turn did not make it worse]
```

A function is told from one state of its file to the other by its name. Two functions of the same name in one file are paired in the order they stand in.

Moving a function to a new file makes it new there: the gate then scores it as written by the turn. That is how splitting a long file brings out the functions of it that no test ran.

## A red gate

```
## no-new-crap
Functions with too many branches for what their tests run: split the function, or test it.
src/engine.rs:38: launcher_of_another_plugin: score 42, complexity 6, coverage 0%
```

Two ways out, and the score says which:

- **coverage is low**: write the test that runs the function. Here, complexity 6 at 0% scores 42, and the same function run whole scores 6.
- **complexity is high**: split the function. Above 30, this is the only way.

When the tests of the changed files do not pass, the gate has no coverage to read, says so, and fails with what the failing test said.

## Where the two numbers come from

The score is the same in every language. What counts a branch and what counts as run comes from the tools of each.

```mermaid
flowchart LR
    files[The changed files the gate is given] --> complexity[Complexity of each function]
    files --> tests[The tests that reach these files]
    tests --> coverage[Coverage of each function]
    complexity --> score[Score of each function]
    coverage --> score
    start[The same files as the turn started] --> before[Complexity of each function, then]
    score --> judge{Above the limit, and made by the turn?}
    before --> judge
    judge -- yes --> red[Printed, and the gate fails]
    judge -- no --> green[Nothing printed]
```

|            | TypeScript (`helpers/new-crap.ts`)                                              | Rust (`helpers/new-crap-cargo.ts`)                                                        |
| ---------- | ------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| Complexity | the `complexity` rule of the ESLint of the repo, asked for every function       | counted in the text of the file, see below                                                |
| Tests run  | the Vitest tests that reach the changed files (`vitest related`)                | the Cargo test targets related to the changed files, and the unit tests those files hold  |
| Coverage   | the share of the statements of the function that ran, from the report of Vitest | the share of the lines of the function that ran, from the lcov report of `cargo-llvm-cov` |
| Needs      | `eslint`, `vitest` and `@vitest/coverage-v8`                                    | `cargo-llvm-cov`, and the tools of LLVM                                                   |

In both, a function nested in another is scored apart: its branches and its lines are its own, not the outer function's.

### What counts as a branch in Rust

The helper reads the text of the file, with the comments and the strings blanked. A function starts at 1, and each of these adds 1:

- `if`, `while`, `for` (not the `for` of a `for<'a>` bound);
- each arm of a `match` after the first;
- `&&` and `||` between two conditions;
- the `?` operator, which returns early.

A closure counts for the function it is written in.

### Which Rust tests run

Running every test of the package at each turn would be the slowest way to learn the coverage of three functions. The helper runs the tests related to the changed files, by the rule of the `related-tests` gate: a test target under `tests/` is related to `src/parse.rs` when its own file names `my_crate::parse`, or when it is named `parse` or `parse_…`. A file under `src/parse/` belongs to `parse`.

A function reached only by tests that are not related scores a coverage of 0.

## Where the time goes

`no-new-crap` runs tests, so it takes the time of those tests, plus a little. It is the slowest gate of a Rust repo, with `related-tests`, and for the same reason.

```mermaid
flowchart LR
    env[Ask cargo-llvm-cov for its build settings] --> clean[Remove what an earlier run counted]
    clean --> build[Build the related tests, once, instrumented]
    build --> run[Run each test program by itself, all at the same time]
    run --> report[Merge what they counted into one lcov report]
    report --> score[Count the branches, score, compare with the turn start]
```

What counts, from most to least:

1. **The slowest test file, not the sum of them.** Each test target is a program, and they all run at the same time. The step lasts as long as the longest one.
2. **The build**, when the code changed since the last run. The instrumented build is kept in a folder of its own (`target/llvm-cov-target`), so it is not built again when nothing changed, and it leaves the build of the other gates alone.
3. **The report**: a second or two.
4. **Counting the branches and scoring**: milliseconds.

### A worked example

On the repo of the engine itself, with every source file changed, so every test related:

| What                                               | Time   |
| -------------------------------------------------- | ------ |
| The 26 test files, one after the other (377 tests) | 60 s   |
| The longest of them, `check_head` (31 tests)       | 11.5 s |
| `related-rust-tests` alone: all at the same time   | 11.6 s |
| `no-new-crap` alone: the same, instrumented        | 12.4 s |
| The check of the turn: both gates at the same time | 20 s   |

```mermaid
gantt
    title Each gate run alone, with every Rust file changed (seconds)
    dateFormat X
    axisFormat %S
    section related-rust-tests
    build (nothing to build)   :0, 1
    check_head                 :1, 12
    check_projects             :1, 10
    watch_sessions             :1, 8
    23 other test files        :1, 7
    section no-new-crap
    settings and clean         :0, 1
    build (nothing to build)   :1, 2
    check_head                 :2, 12
    check_projects             :2, 11
    watch_sessions             :2, 9
    23 other test files        :2, 8
    merge and score            :12, 13
```

So 60 s of tests become 12 s because they run side by side: a gate lasts as long as its longest test file. Two gates of 12 s do not make a check of 12 s, though. The machine runs the tests twice, once plain and once instrumented, and the two runs share its cores: together they take 20 s, less than one after the other, more than one alone.

Three ways to make it faster, in the order they pay:

- **Split the longest test file.** The gate waits for it alone.
- **Take the real thing out of the tests**: a test that starts a process, calls git or sleeps costs hundreds of milliseconds, where a test on a fake costs none.
- **Keep one module per file**: a change then relates fewer test files, and a turn that touches one module runs only its tests.

## Settings

The limit is 30. Another one is given before the turn in the command of the gate:

```json
"run": ["{engine}/helpers/new-crap-cargo.ts", "--max", "20", "{turn}", "{files}"]
```

A gate out of time is neither green nor red: the summary shows it apart, and the agent is not sent back. See `timeoutSeconds` and `maxTimeoutSeconds` in [configuration](configuration.md), and what each gate needs installed in [requirements](requirements.md).
