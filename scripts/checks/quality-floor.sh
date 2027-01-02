#!/bin/sh
# quality-floor.sh — the workspace quality gate, run at task acceptance.
#
# Runs the shell and cargo gates in order, stopping at the first failure with a
# FAIL line. Prints PASS only when every gate holds. Here shellcheck is a hard
# requirement: no shellcheck binary and no uvx is a FAIL, not a skip.
set -eu

here=$(dirname "$0")

run() {
  echo "== $*"
  if ! "$@"; then
    echo "FAIL: $*"
    exit 1
  fi
}

run sh "$here/shell-sanity.sh"
run sh "$here/shellcheck-suite.sh"
run sh "$here/label-lookups.sh"
run sh "$here/string-slots.sh"
run sh "$here/gate-coverage.sh"
run sh "$here/descriptor-ir.sh"
run sh "$here/cli-contract.sh"
run sh "$here/embedded-inputs.sh"
run sh "$here/env-reads.sh"
run sh "$here/process-refs.sh" snapshots
run sh "$here/process-refs.sh" literals
run sh "$here/test-process-refs.sh"
run sh "$here/root-constants.sh"
run sh "$here/test-root-constants.sh"
# Fails on a backend that changes the board twice, a flow act not asked of the run, or a root
# asked of anything but the run (change typed-orchestration).
run sh "$here/typed-verbs.sh"
run cargo build --workspace
run cargo fmt --all --check
run cargo clippy --workspace -- -D warnings
run cargo clippy --workspace --tests -- -D warnings
# The board witness build's code is off by default; the two --features steps lint and test it (R23).
run cargo clippy -p dpaa2-cli --features board-witness --all-targets -- -D warnings
run cargo test -q --workspace
run cargo test -q -p dpaa2-cli --features board-witness
run cargo doc --workspace --no-deps
run sh "$here/suite-vacuity.sh"

echo "PASS"
