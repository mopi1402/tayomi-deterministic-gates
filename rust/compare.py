# Plays the same scenarios on the Node engine and on the Rust one, each in a repo and a temporary folder of its own,
# and compares what they print.
import json, os, re, shutil, subprocess, sys, tempfile, uuid

ENGINE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ENGINES = {
    "node": ["node", f"{ENGINE}/src/cli.ts"],
    "rust": [f"{ENGINE}/rust/target/release/deterministic-gates"],
}
DISPLAY = {"node": ["node", f"{ENGINE}/src/hook/display.ts"], "rust": ENGINES["rust"] + ["display"]}


class World:
    def __init__(self, engine):
        self.engine = engine
        self.tmp = os.path.realpath(tempfile.mkdtemp(prefix=f"gd-{engine}-tmp-"))
        self.repo = os.path.realpath(tempfile.mkdtemp(prefix="gd-repo-"))
        self.session = f"s-{uuid.uuid4()}"
        self.log = []
        self.git("init", "--quiet", "--template=")

    def env(self):
        return {**os.environ, "TMPDIR": self.tmp, "GATES_WATCH_RESYNC_MS": "200"}

    def git(self, *args):
        ident = ["-c", "user.name=t", "-c", "user.email=t@t.invalid"]
        return subprocess.run(["git", *ident, *args], cwd=self.repo, capture_output=True, text=True).stdout.strip()

    def write(self, path, text):
        full = os.path.join(self.repo, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w") as file:
            file.write(text)

    def gates(self, *gates, **more):
        self.write(".gates.json", json.dumps({"gates": list(gates), **more}))

    def commit(self, message="c"):
        self.git("add", "--all")
        self.git("commit", "--quiet", "-m", message)

    def said(self, label, ran):
        out = ran.stdout
        try:
            parsed = json.loads(out)
            if isinstance(parsed, dict) and "systemMessage" in parsed:
                keys = list(parsed)
                out = f"keys {keys}\n" + "\n".join(f"[{key}]\n{self.ordered(value) if isinstance(value, str) else json.dumps(value, indent=1)}" for key, value in parsed.items())
        except Exception:
            out = self.ordered(out)
        text = f"## {label}\nexit {ran.returncode}\n--- out\n{out}\n--- err\n{ran.stderr}"
        self.log.append(self.normal(text))

    # The summary lists gates slowest first, which no two runs agree on: said here in the order of their names.
    def ordered(self, text):
        lines = text.split("\n")
        marked = lambda line: line.startswith(("\x1b[1;31m\u2717", "\x1b[1;32m\u2713"))
        done, at = [], 0
        while at < len(lines):
            if marked(lines[at]) and lines[at].startswith("\x1b[1;32m"):
                done.append("  ".join(sorted(lines[at].split("  "))))
                at += 1
            elif marked(lines[at]):
                end = at
                while end < len(lines) and marked(lines[end]) and lines[end].startswith("\x1b[1;31m"):
                    end += 1
                done.extend(sorted(lines[at:end]))
                at = end
            else:
                done.append(lines[at])
                at += 1
        return "\n".join(done)

    def normal(self, text):
        text = text.replace(self.repo, "<repo>").replace(self.tmp, "<tmp>").replace(self.session, "<session>")
        text = re.sub(r"[0-9a-f]{40}", "<hash>", text)
        text = re.sub(r"\d+ ms", "N ms", text)
        text = re.sub(r"\d+\.\d s\b", "N s", text)
        text = re.sub(r'"durationMs": \d+', '"durationMs": N', text)
        return text

    def run(self, label, args, stdin="", cwd=None, cmd=None):
        ran = subprocess.run(
            (cmd or ENGINES[self.engine]) + args, input=stdin, cwd=cwd or self.repo, capture_output=True, text=True,
            env=self.env(), timeout=120,
        )
        self.said(label, ran)
        return ran

    def hook(self, event, label=None, cwd=None, **fields):
        payload = {"session_id": self.session, "cwd": cwd or self.repo, **fields}
        return self.run(label or event, ["hook", event], json.dumps(payload))

    def prompt(self, **fields):
        return self.hook("turn-start", **fields)

    def stop(self, said="", retry=False, label=None):
        return self.hook("check", label, stop_hook_active=retry, last_assistant_message=said)

    def state(self, label):
        path = os.path.join(self.tmp, f"gates-session-{self.session}.json")
        try:
            state = json.load(open(path))
        except Exception as error:
            self.log.append(f"## {label}\nno state: {type(error).__name__}")
            return
        for turn in state.get("turns", {}).values():
            if "at" in turn:
                turn["at"] = "<at>"
        self.log.append(self.normal(f"## {label}\n{json.dumps(state, indent=1, sort_keys=True)}"))

    def clean(self):
        self.hook("session-end", label="cleanup")
        self.log.pop()
        shutil.rmtree(self.repo, ignore_errors=True)
        shutil.rmtree(self.tmp, ignore_errors=True)


SCENARIOS = {}


def scenario(run):
    SCENARIOS[run.__name__] = run
    return run


FAIL = {"name": "fail", "severity": "error", "files": "\\.ts$", "run": ["false"]}
PASS = {"name": "pass", "severity": "error", "files": "\\.ts$", "run": ["true"]}


@scenario
def usage(w):
    w.run("no words", [])
    w.run("unknown", ["nope"])
    w.run("hook unknown", ["hook", "nope"])
    w.run("check bad option", ["check", "--format", "xml"])
    w.run("check twice", ["check", "--format", "json", "--format", "json"])
    w.run("since no value", ["check", "--since"])


@scenario
def outside(w):
    other = os.path.realpath(tempfile.mkdtemp(prefix="gd-none-"))
    w.run("check outside git", ["check"], cwd=other)
    w.run("check no gates", ["check"])
    w.hook("turn-start", cwd=other)
    w.hook("check", cwd=other)
    w.run("no session", ["hook", "check"], json.dumps({"cwd": w.repo}))
    w.run("not json", ["hook", "check"], "nope")
    shutil.rmtree(other)


@scenario
def send_back_and_waive(w):
    w.gates(FAIL, PASS, {"name": "md", "severity": "error", "files": "\\.md$", "run": ["true"]})
    w.write("a.ts", "1")
    w.commit()
    w.hook("session-start", source="startup")
    w.prompt()
    w.state("after prompt")
    w.stop(label="stop nothing changed")
    w.prompt()
    w.write("a.ts", "2")
    w.stop(label="stop red")
    w.state("after red")
    w.stop(retry=True, label="stop red again, brief")
    w.stop(said='done\n\n[deterministic-gates:fail]: waive "cannot fix"\n[deterministic-gates:nope]: waive \'x\'', retry=True, label="waived")
    w.state("after waive")
    w.prompt()
    w.write("b.ts", "3")
    w.stop(said="[deterministic-gates:fail]: waive (early)", label="waive before send-back")


@scenario
def cap(w):
    w.gates(FAIL, maxSendBacks=1)
    w.write("a.ts", "1")
    w.prompt()
    w.write("a.ts", "2")
    w.stop(label="first")
    w.stop(retry=True, label="capped")
    w.gates(FAIL, maxSendBacks=0)
    w.prompt()
    w.write("a.ts", "3")
    w.stop(label="off")


@scenario
def config_errors(w):
    w.write(".gates.json", "{nope")
    w.prompt()
    w.stop(label="invalid json")
    w.run("check invalid", ["check"])
    w.write(".gates.json", json.dumps({"gates": [], "other": 1}))
    w.run("check unknown key", ["check"])
    w.write(".gates.json", json.dumps({"gates": [{"severity": "error"}]}))
    w.run("check nameless", ["check"])
    for bad in [
        {"maxTimeoutSeconds": 0}, {"showAllPasses": 1}, {"maxSendBacks": 1.5}, {"maxReportChars": 0},
        {"maxReportChars": None}, {"maxTotalReportChars": "x"}, {"prompts": {"x": "y"}}, {"prompts": {"sendBack": ""}},
        {"prompts": None}, {"gates": None},
    ]:
        w.write(".gates.json", json.dumps({"gates": [], **bad}) if "gates" not in bad else json.dumps(bad))
        w.run(f"check {bad}", ["check"])


@scenario
def refused(w):
    base = {"severity": "error", "files": "^", "run": ["true"]}
    bad = [
        {"name": "Bad"}, {"name": "sev", "severity": "warn"}, {"name": "files", "files": "("}, {"name": "run", "run": []},
        {"name": "cmp", "compare": "x"}, {"name": "cmpfiles", "compare": "turn-start", "run": ["a", "{files}"]},
        {"name": "ign", "ignoreLines": "("}, {"name": "key", "lineKey": "x"}, {"name": "time", "timeoutSeconds": -1},
        {"name": "chars", "maxReportChars": 1.5}, {"name": "omit", "omitLines": 3}, {"name": "codes", "brokenExitCodes": [0]},
        {"name": "each", "each": "a/b"}, {"name": "eachengine", "each": "go.mod", "run": ["{engine}/x.ts"]},
        {"name": "prompt", "prompt": {"replace": ""}}, {"name": "unk", "nope": 1}, {"name": "w1", "watch": 3},
        {"name": "w2", "watch": {"run": ["x"], "cycleStart": "a", "cycleEnd": "b", "failed": "c", "sync": "../x"}},
        {"name": "w3", "watch": {"run": ["x", "{turn}"], "cycleStart": "a", "cycleEnd": "b", "failed": "c", "sync": "x"}},
        {"name": "w4", "watch": {"run": ["x"], "cycleStart": "(", "cycleEnd": "b", "failed": "c", "sync": "x"}},
        {"name": "w5", "compare": "turn-start", "watch": {"run": ["x"], "cycleStart": "a", "cycleEnd": "b", "failed": "c", "sync": "x"}},
        {"name": "w6", "watch": {"run": ["x"], "cycleStart": "a", "cycleEnd": "b", "sync": "x", "nope": 1}},
        {"name": "off", "severity": "off", "files": "("},
        {"name": "lookahead", "files": "^(?!.*\\.(test|spec)\\.).*\\.(ts|tsx)$"},
    ]
    w.gates(*[{**base, **entry} for entry in bad])
    w.write("a.ts", "1")
    w.run("check refused", ["check"])
    w.run("check refused json", ["check", "--format", "json"])
    w.prompt()
    w.write("a.ts", "2")
    w.stop()


@scenario
def local_file(w):
    w.gates(FAIL, PASS, maxSendBacks=2, prompts={"sendBack": "Shared words.", "brokenGate": {"replace": "Repair it."}})
    w.write(".gates.local.json", json.dumps({
        "gates": [{"name": "fail", "run": ["sh", "-c", "echo local; exit 3"], "brokenExitCodes": [3], "prompt": "Own prompt."},
                  {"name": "extra", "severity": "error", "files": "^", "run": ["true"]}],
        "showAllPasses": True, "prompts": {"sendBack": {"replace": "Local words."}},
    }))
    w.write("a.ts", "1")
    w.prompt()
    w.write("a.ts", "2")
    w.stop()
    w.run("check", ["check"])


@scenario
def missing_tools(w):
    w.gates(
        {"name": "nope", "severity": "error", "files": "^", "run": ["no-such-program-xyz"]},
        {"name": "path", "severity": "error", "files": "^", "run": ["./tools/none"]},
        {"name": "py", "severity": "error", "files": "^", "run": ["tools/x.py"]},
        PASS,
        prompts={"missingTools": "Ask the owner."},
    )
    w.write("a.ts", "1")
    w.prompt()
    w.prompt()
    w.write("a.ts", "2")
    w.stop()
    w.hook("session-start", source="compact")
    w.prompt()
    w.hook("session-start", source="resume")
    w.prompt()
    w.run("check", ["check"])


@scenario
def scripts_and_packages(w):
    w.write("tools/ok.py", "import sys\nprint('py', sys.argv[1:])\nsys.exit(1)")
    w.write("tools/run.sh", "#!/bin/sh\necho \"sh $PWD $NO_COLOR $FORCE_COLOR ${GATES_NO_TURN:-unset} ${GATES_PROMPT_REPLACED:-unset}\"\nprintf '\\033[31mred\\033[0m\\n'\nexit 1\n")
    os.chmod(os.path.join(w.repo, "tools/run.sh"), 0o755)
    w.write("node_modules/pkg/package.json", json.dumps({"name": "pkg", "bin": {"other": "o.js", "pkg": "cli.js"}}))
    w.write("node_modules/pkg/cli.js", "console.log('pkg', process.argv.slice(2).join(' ')); process.exit(2)")
    w.write("node_modules/single/package.json", json.dumps({"name": "single", "bin": "s.js"}))
    w.write("node_modules/single/s.js", "console.error('single on stderr'); console.log('single on stdout')")
    w.write("node_modules/nobin/package.json", json.dumps({"name": "nobin"}))
    w.write("node_modules/.bin/binned", "#!/bin/sh\necho binned from .bin\nexit 1\n")
    os.chmod(os.path.join(w.repo, "node_modules/.bin/binned"), 0o755)
    w.write(".gitignore", "node_modules\n")
    w.write("src/x.mjs", "console.log('mjs', process.argv.slice(2).join(' ')); process.exit(1)")
    gate = lambda name, run, **more: {"name": name, "severity": "error", "files": "\\.ts$", "run": run, **more}
    w.gates(
        gate("py", ["tools/ok.py", "{files}"]), gate("sh", ["./tools/run.sh"], prompt={"replace": "Mine."}),
        gate("pkg", ["pkg", "{turn}", "x{turn}y", "{dirs}"]), gate("single", ["single"]), gate("nobin", ["nobin"]),
        gate("binned", ["binned"]), gate("mjs", ["src/x.mjs", "{files}"]), gate("silent", ["sh", "-c", "exit 7"]),
        gate("signal", ["sh", "-c", "kill -9 $$"]),
        gate("slow", ["sh", "-c", "sleep 5; echo late"], timeoutSeconds=0.5),
        gate("broken", ["sh", "-c", "echo boom; exit 2"], brokenExitCodes=[2]),
        maxTotalReportChars=100000,
    )
    w.write("a.ts", "1")
    w.write("d/e/b.ts", "1")
    w.commit()
    w.prompt()
    w.write("a.ts", "2")
    w.write("d/e/b.ts", "2")
    w.write("gone.ts", "x")
    w.stop()
    w.run("check", ["check"])
    w.run("check json", ["check", "--format", "json"])


@scenario
def compared(w):
    w.write("lint.sh", "#!/bin/sh\ncat problems.txt\n")
    os.chmod(os.path.join(w.repo, "lint.sh"), 0o755)
    w.write("problems.txt", "a.ts: error TS1 at `x`\tfirst\nb.ts: error TS2 at `y`\tsecond\nnoise (12)\n")
    w.gates(
        {"name": "types", "severity": "error", "files": "^", "run": ["./lint.sh"], "compare": "turn-start",
         "lineKey": "^((?<file>.+?): error TS\\d+) at [^\\t]*", "ignoreLines": "\\(\\d+\\)$"},
        {"name": "plain", "severity": "error", "files": "^", "run": ["./lint.sh"], "compare": "turn-start"},
        {"name": "crash", "severity": "error", "files": "^", "run": ["sh", "-c", "echo x; exit 1"], "compare": "turn-start"},
    )
    w.commit()
    w.prompt()
    w.state("baselines")
    w.write("problems.txt", "a.ts: error TS1 at `x2`\tfirst\nb.ts: error TS2 at `y`\tsecond\nc.ts: error TS3 at `z`\tthird\nnoise (13)\nother (99)\n")
    w.stop(label="added lines")
    w.write("problems.txt", "a.ts: error TS1 at `x`\tfirst\nb.ts: error TS2 at `y`\tsecond\nnoise (12)\n")
    w.stop(retry=True, label="fixed")
    w.prompt()
    w.write("z.ts", "1")
    w.stop(label="clean")
    w.commit("base")
    w.write("q.ts", "1")
    w.run("check since", ["check", "--since", "HEAD", "--format", "json"])
    w.run("check since bad", ["check", "--since", "nope"])
    w.run("check all", ["check"])


@scenario
def each_project(w):
    w.write("mod.sh", "#!/bin/sh\necho \"in $(basename $PWD): $@\"\ntest ! -f fail\n")
    os.chmod(os.path.join(w.repo, "mod.sh"), 0o755)
    for dir in ["a", "b/c", "."]:
        w.write(f"{dir}/go.mod", "m")
        w.write(f"{dir}/x.go", "1")
    w.write("b/c/sub/y.go", "1")
    w.gates(
        {"name": "build", "severity": "error", "files": "\\.go$", "run": ["./mod.sh", "{files}"], "each": "go.mod"},
        {"name": "dirs", "severity": "error", "files": "\\.go$", "run": ["./mod.sh", "{dirs}"], "each": "go.mod"},
        {"name": "none", "severity": "error", "files": "\\.go$", "run": ["./mod.sh"], "each": "nope.mod"},
    )
    w.commit()
    w.prompt()
    for dir in ["a", "b/c", "."]:
        w.write(f"{dir}/x.go", "2")
    w.write("b/c/sub/y.go", "2")
    w.write("a/fail", "")
    w.write("b/c/fail", "")
    w.stop(label="two projects fail")
    os.remove(os.path.join(w.repo, "a/fail"))
    os.remove(os.path.join(w.repo, "b/c/fail"))
    os.remove(os.path.join(w.repo, "b/c/sub/y.go"))
    w.stop(retry=True, label="green")
    w.run("check", ["check"])


@scenario
def long_reports(w):
    w.write("big.sh", "#!/bin/sh\ni=0; while [ $i -lt 400 ]; do echo \"line $i of the report é\"; i=$((i+1)); done; exit 1\n")
    w.write("frames.sh", "#!/bin/sh\necho problem; echo '    at frame'; echo '    at frame'; echo 'x.ts ` (2)\tsame'; echo 'x.ts ` (3)\tsame'; exit 1\n")
    for name in ["big.sh", "frames.sh"]:
        os.chmod(os.path.join(w.repo, name), 0o755)
    w.gates(
        {"name": "big", "severity": "error", "files": "^", "run": ["./big.sh"]},
        {"name": "small", "severity": "error", "files": "^", "run": ["./big.sh"], "maxReportChars": 120},
        {"name": "frames", "severity": "error", "files": "^", "run": ["./frames.sh"], "omitLines": "^\\s+at "},
        maxTotalReportChars=1500,
    )
    w.write("a.ts", "1")
    w.prompt()
    w.write("a.ts", "2")
    w.stop()
    w.run("check", ["check"])


@scenario
def head_moves(w):
    w.gates({"name": "list", "severity": "error", "files": "\\.ts$", "run": ["sh", "-c", "echo \"$@\"; exit 1", "x", "{files}"]})
    w.write("a.ts", "1")
    w.commit("first")
    w.git("checkout", "--quiet", "-b", "other")
    w.write("b.ts", "1")
    w.write("c.ts", "1")
    w.commit("other")
    w.git("checkout", "--quiet", "-")
    w.prompt()
    w.git("checkout", "--quiet", "other")
    w.write("c.ts", "2")
    w.stop(label="after checkout")
    w.prompt()
    w.write("d.ts", "1")
    w.commit("mine")
    w.write("e.ts", "1")
    w.stop(label="after own commit")
    w.state("there")
    w.prompt()
    w.git("reset", "--quiet", "--hard", "HEAD~2")
    w.stop(label="after reset")


@scenario
def interrupted(w):
    w.gates(FAIL)
    w.write("a.ts", "1")
    w.commit()
    w.prompt()
    w.write("a.ts", "2")
    w.prompt()
    w.write("b.ts", "2")
    w.stop(label="covers both")
    w.hook("check", label="stop with no turn", stop_hook_active=False)
    sub = os.path.join(w.repo, "sub")
    os.makedirs(sub)
    w.prompt()
    w.write("gatesfile.ts", "1")
    w.gates(PASS)
    w.stop(label="gates changed mid-turn")


@scenario
def display(w):
    for text in ["plain\n", 'a\n[deterministic-gates:x]: waive "why"\nb\n', "   [deterministic-gates:x]: waive (r)  \r\n", "    [deterministic-gates:x]: waive 'four spaces'\n"]:
        w.run(f"display {text!r}", [], json.dumps({"delta": text}), cmd=DISPLAY[w.engine])
    w.run("display not json", [], "x", cmd=DISPLAY[w.engine])


WATCH = r'''
import { readdirSync, readFileSync, statSync } from "node:fs";
process.on("SIGTERM", () => process.exit(0));
const seen = new Map();
const cycle = (first) => {
  const files = readdirSync(".").filter((f) => f.endsWith(".ts") || f === "watch.sync");
  let changed = first;
  for (const f of files) { const at = statSync(f).mtimeMs; if (seen.get(f) !== at) { seen.set(f, at); changed = true; } }
  if (!changed) return;
  if (!first) { console.log("Changes detected. Rebuilding"); console.log("Changes detected. Rebuilding"); }
  for (const f of files) if (f.endsWith(".ts") && readFileSync(f, "utf8").includes("broken")) console.log("FAIL " + process.cwd() + "/" + f);
  console.log("build complete");
};
cycle(true);
setInterval(() => cycle(false), 50);
'''


@scenario
def watched(w):
    w.write("watch.mjs", WATCH)
    w.write("watch.sync", "")
    w.write("a.ts", "fine")
    w.gates({
        "name": "tests", "severity": "error", "files": "\\.ts$", "run": ["false"], "timeoutSeconds": 20,
        "watch": {"run": ["watch.mjs"], "cycleStart": "Changes detected", "cycleEnd": "build complete", "failed": "^FAIL ", "sync": "watch.sync"},
    })
    w.commit()
    w.hook("session-start", source="startup")
    w.prompt()
    w.write("a.ts", "broken")
    w.stop(label="watch red")
    w.write("a.ts", "fine again")
    w.stop(retry=True, label="watch green")
    w.hook("session-end")


def play(name, engine):
    world = World(engine)
    try:
        SCENARIOS[name](world)
    finally:
        world.clean()
    return "\n".join(world.log)


def main():
    names = sys.argv[1:] or list(SCENARIOS)
    failed = 0
    for name in names:
        node, rust = play(name, "node"), play(name, "rust")
        if node == rust:
            print(f"same     {name} ({node.count('## ')} steps)")
            continue
        failed += 1
        print(f"DIFFERS  {name}")
        open(f"{name}.node.txt", "w").write(node)
        open(f"{name}.rust.txt", "w").write(rust)
        diff = subprocess.run(["diff", "-u", f"{name}.node.txt", f"{name}.rust.txt"], capture_output=True, text=True).stdout
        print("\n".join(diff.split("\n")[:60]))
    sys.exit(1 if failed else 0)


main()
