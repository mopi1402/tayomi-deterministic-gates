# Deterministic gates

The checks a repo runs on what a coding agent changed, at the end of each turn or on demand, and what the engine does with their verdicts.

## Language

### A gate that takes long

**Out of time**:
What a gate is at the stop of a turn when it has not ended in the time it has: stopped, neither green nor red, and the agent is not sent back for it. Under a check, the same gate fails the check.
_Avoid_: Timed out, abandoned, skipped, deferred
