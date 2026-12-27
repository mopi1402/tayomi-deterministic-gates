#!/bin/sh
# The one thing every hook of the plugin starts: it finds the engine built for this machine and for the version of
# the plugin, and replaces itself with it, so the engine reads the event and answers the agent. The engine is kept in
# the data folder the agent gives the plugin. The first time, the hook of a session start or of a prompt downloads it
# from the release of the version, and keeps it only once its checksum is found on the list of that release.
# A hook that cannot have the engine blocks nothing: it exits with 0.

plugin=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd) || exit 0

# The version of the plugin, from the manifest the others are kept in step with.
version=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' "$plugin/package.json")
[ -n "$version" ] || exit 0

case $(uname -s) in
  Darwin) system=darwin ;;
  Linux) system=linux ;;
  *) exit 0 ;;
esac
case $(uname -m) in
  arm64 | aarch64) processor=arm64 ;;
  x86_64 | amd64) processor=x64 ;;
  *) exit 0 ;;
esac

# The name of a build, on a release and in the data folder, and the name of the list of checksums of a release.
build="deterministic-gates-$version-$system-$processor"
checksums=SHA256SUMS

# Claude Code, then Codex, then the cache of the user.
data=${CLAUDE_PLUGIN_DATA:-${PLUGIN_DATA:-${XDG_CACHE_HOME:-$HOME/.cache}/deterministic-gates}}
engine=$data/$build

if [ ! -x "$engine" ]; then
  # The time a download has, for each of its two files, below the time the hook has. Any other hook never downloads.
  case "$1 $2" in
    "hook session-start") limit=4 ;;
    "hook turn-start") limit=25 ;;
    *) exit 0 ;;
  esac
  release=${GATES_RELEASES_URL:-https://github.com/mopi1402/tayomi-deterministic-gates/releases/download}/v$version

  # A name of its own for each launcher: two hooks at once never write the same file.
  mkdir -p "$data" || exit 0
  downloaded=$engine.$$
  list=$engine.$checksums.$$
  if command -v sha256sum >/dev/null 2>&1; then
    checksum() { sha256sum "$1"; }
  else
    checksum() { shasum -a 256 "$1"; }
  fi

  # Kept only when the checksum of the file is the one the list gives for the build.
  if curl -fsSL --max-time "$limit" -o "$list" "$release/$checksums" 2>/dev/null &&
    curl -fsSL --max-time "$limit" -o "$downloaded" "$release/$build" 2>/dev/null &&
    found=$(checksum "$downloaded" 2>/dev/null) &&
    expected=$(awk -v build="$build" '$2 == build || $2 == "*" build { print $1 }' "$list") &&
    [ -n "$expected" ] && [ "${found%% *}" = "$expected" ] &&
    chmod +x "$downloaded"; then
    mv -f "$downloaded" "$engine"
  fi
  rm -f "$downloaded" "$list"
  [ -x "$engine" ] || exit 0
fi

# The engine is not under the plugin: it is told where the plugin is, for the helpers a gate runs.
GATES_ENGINE_DIR=$plugin
export GATES_ENGINE_DIR
exec "$engine" "$@"
