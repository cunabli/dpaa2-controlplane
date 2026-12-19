#!/bin/sh
# repo-root.sh — prints the checkout root these checks live in.
#
# A git hook or a `rebase --exec` step exports GIT_DIR, and then
# `git -C <dir> rev-parse --show-toplevel` answers <dir> itself, so a check
# would read scripts/checks/scripts/checks or skip in silence. The root is
# taken from this file's own place instead, with no git involved (ADR-0016
# development-process model: a gate checks or fails, never skips silently).
set -eu
cd "$(dirname "$0")/../.." && pwd
