#!/bin/sh
# What a hook of the plugin starts when the link to the engine of this machine is not in the data folder yet, or
# cannot be started: it finds, in the plugin, the engine built for this machine, leaves that link for the next hooks,
# and replaces itself with the engine, so the engine reads the event and answers the agent. Nothing is downloaded,
# and nothing is written in the plugin. A hook that cannot start the engine blocks nothing: it exits with 0, and says
# why the gates did not run.

# What the launcher was started for: a hook and its event, or the display of a reply.
started="$1 $2"

# Ends a hook that has no engine, for the reason given. The hooks of a session start, a prompt and a stop answer the
# line a broken engine prints to the owner, so that gates that did not run never pass for green. The hooks of a
# session end and of a display print nothing.
without_engine() {
  case $started in
    "hook session-start" | "hook turn-start" | "hook check")
      printf '{"systemMessage":"\\u001b[1;31m● gates\\u001b[0m  could not run: %s"}\n' "$1"
      ;;
  esac
  exit 0
}

machine=$(uname -sm)
case $machine in
  "Darwin arm64") build=darwin-arm64 ;;
  "Darwin x86_64") build=darwin-x64 ;;
  "Linux x86_64") build=linux-x64 ;;
  "Linux aarch64" | "Linux arm64") build=linux-arm64 ;;
  *) without_engine "there is no engine for this platform ($machine)." ;;
esac

# The builds are beside the hooks, in the folder of the plugin this launcher is in.
missing="the engine for this platform ($machine) is not in the plugin, or cannot be started."
plugin=$(CDPATH='' cd -- "${0%/*}/.." 2>/dev/null && pwd) || without_engine "$missing"
engine=$plugin/engine/deterministic-gates-$build
[ -x "$engine" ] || without_engine "$missing"

# The machine does not change from one hook to the next: the next hooks start the engine by this link, kept in the
# data folder Claude Code gives the plugin, or Codex. With no such folder, or one that cannot be written, each hook
# comes here.
data=${CLAUDE_PLUGIN_DATA:-$PLUGIN_DATA}
[ -z "$data" ] || { mkdir -p "$data" && ln -sfn "$engine" "$data/current"; } 2>/dev/null
exec "$engine" "$@"
