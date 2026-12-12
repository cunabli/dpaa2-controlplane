#!/bin/sh
# suite-vacuity.sh — run the board-suite vacuity lint on every seal.
#
# Executes the one lint test that discovers every preflighted suite under
# models/board and refuses a vacuous preflight, an unwitnessed suite grep, or a
# moved reach (portal-evidence-hardening design D6, bead
# dpaa2-controlplane-ova.3). Scoped to that test so the floor compiles one test
# binary, not the whole suite tree; --nocapture prints the reach by name.
set -eu

cd "$(git rev-parse --show-toplevel)"

cargo test -p dpaa2-verify --test suite_vacuity \
  every_preflighted_suite_passes_the_vacuity_lint -- --exact --nocapture
