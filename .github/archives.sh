#!/bin/sh
# Makes, in the folder given, what a release holds for a machine that has no plugin, such as a CI: one archive for
# each platform, with the build of the engine for it and the scripts the gates of the catalog name under {engine}/,
# then the list of the checksums of the archives. An archive unpacks as one folder, deterministic-gates/, whose
# program of the same name is the engine.
set -eu

out=$1
plugin=$(CDPATH='' cd -- "${0%/*}/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"

for build in darwin-arm64 darwin-x64 linux-x64 linux-arm64; do
  folder=$work/$build/deterministic-gates
  mkdir -p "$folder"
  cp "$plugin/engine/deterministic-gates-$build" "$folder/deterministic-gates"
  # The engine reads the version of the plugin there, and Node reads there that the scripts are modules.
  cp "$plugin/package.json" "$folder/package.json"
  # The scripts and what they import, without their tests.
  for part in core helpers; do
    mkdir -p "$folder/src/$part"
    for file in "$plugin/src/$part"/*.ts; do
      case $file in
        *.test.ts | */testing.ts) ;;
        *) cp "$file" "$folder/src/$part/" ;;
      esac
    done
  done
  tar -czf "$out/deterministic-gates-$build.tar.gz" -C "$work/$build" deterministic-gates
done

cd "$out"
if command -v sha256sum >/dev/null; then
  sha256sum deterministic-gates-*.tar.gz >SHA256SUMS
else
  shasum -a 256 deterministic-gates-*.tar.gz >SHA256SUMS
fi
