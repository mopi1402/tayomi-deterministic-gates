# Agents

## Rules

### Scope

- Deterministic only: the same code always gets the same verdict. Nothing judged by a model enters this project, and a check that can go red then green on unchanged code is a defect.
- Agent-agnostic: everything works with Claude Code and Codex, never with one alone.
- macOS and Linux only: no native Windows.
- Everything ships in the plugin, the four builds included: nothing is downloaded at run time.
- Only what was asked for: no field, option or step that answers no stated need.

### Code

- No dead code: what a change makes dead is removed in that same change.
- One file, one responsibility: split as you write.
- A part that could serve another project is a package of its own.
- A text the engine tells the agent has a default, and `.gates.json` can replace it.
- A real boundary (git, a process, a wait) is tested once, in a file of its own: every other test gets a fake.

### Privacy

- Specs, tickets and work notes stay local under `.scratch/`: nothing on the public repo.
- No name from a private repo enters this one, tests included: write neutral names such as `api`, `jobs`, `web`.

### Git and releases

- Never commit work on `main`: open a branch first.
- Commit and push only when asked.
- To release, follow `docs/agents/release.md`.

### Docs and method

- The README holds the essentials: every field and detailed rule goes in `docs/`, with a link.
- A changelog entry is one short line: what changed for the user.
- Plan with the tayomi skills: spec, then slices, then tdd.
- Work on another repo is done in that repo's own session: never edit it from here.

## Agent skills

### Issue tracker

Issues and specs live as local markdown files under `.scratch/`, ignored by git: nothing is published. See `docs/agents/issue-tracker.md`.

### Triage labels

The five default labels: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one `GLOSSARY.md` and `docs/adr/` at the root. See `docs/agents/domain.md`.
