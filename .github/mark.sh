#!/bin/sh
# Prints the mark of the Rust code of the commit checked out: what the builds of the engine are made from, so the
# sources, their tests, the two files of Cargo and the version of Rust. A commit that changes none of them keeps the
# mark, and its builds.
set -eu
git ls-tree HEAD Cargo.toml Cargo.lock rust-toolchain.toml src tests | git hash-object --stdin
