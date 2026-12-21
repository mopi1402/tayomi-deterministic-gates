# Wait for a gate at the stop, never let it finish in the background

A gate that takes long holds the agent at the stop until it ends or runs out of time. We considered letting such a gate finish after the stop and give its verdict later, so that the owner gets the hand back sooner, and set it aside: it only serves a human who watches the session, and it brings problems no tool we found has solved for a coding agent. An agent that works through tickets alone loses nothing by waiting.

## The option set aside: a deferred gate

The stop waits a delay, say 45 s, then hands back with what it has: the gates that ended are green or red, and a gate still running is shown apart and goes on in the background, up to a timeout of its own, say 10 min. Its verdict comes when it has one. A red one sends the agent back, even when nobody is typing.

## Why not

- **The code moves while the gate runs.** The agent goes on editing, so the verdict is about code that is gone. It takes one run at a time, one rerun waiting, and each verdict tagged with the state it judged, a newer one replacing it whole. Tools that rerun on a change do this (GitHub Actions `concurrency`, Vitest, Turborepo), none of them for an agent that is sent back on the result.
- **A late red has to wake the agent.** The engine only speaks on an event: a prompt, a tool, a stop. Claude Code documents a background hook that wakes an idle session when it fails (`asyncRewake`). Its docs neither confirm it for a Stop hook nor give a guard against a loop of wake-ups, and we never saw it work.
- **Codex cannot be woken.** Its docs say that a background hook that ends does not start a turn. A late red would wait there for the next message of the owner, so the two agents would behave differently on the one thing the option is for.
- **A verdict can be lost.** A session that is cleared or closed before the gate ends never hears of it, unless the engine also keeps every verdict on disk and gives it back at the next session: a second way in, to build and to test.
- **Nobody has done it.** We found no tool that runs gates in the background for a coding agent and handles code changed since.

## What covers the need instead

- A repo gives each gate the time it is worth: little for one that must be quick, more for one worth two minutes of waiting.
- A gate too slow for the stop runs at a later moment that waits for it, before a commit. One slice, one commit, then a new session: the commit is where the work of a session ends. This adds to [checking at the stop](0001-check-at-the-stop.md), it does not replace it.

## If this is taken up again

Prove the wake-up first, in a real session of each agent, a cleared one included: everything else rests on it. The notes above come from the docs of both agents and the code of the tools named, read in December 2026, and nothing was tested.
