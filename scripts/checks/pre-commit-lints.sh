#!/bin/sh
# pre-commit-lints.sh — fast staged-source lints, the pre-commit hook entry point.
#
# Runs the repo-tracked source lints over the staged change and fails if any of
# them do. Kept fast: no cargo unless a board ledger file is staged, no whole-tree
# walk (see quality-floor.sh for the heavy acceptance gate).
set -eu

here=$(dirname "$0")
rc=0

# CHANGELOG.md is git-cliff's output, generated at release time; a session must
# never hand-edit it. --no-verify is the escape for an actual release run.
if git diff --cached --name-only | grep -q '^CHANGELOG[.]md$'; then
  echo "CHANGELOG.md is cliff-owned — generated at release, never edited in a session (--no-verify for a release run)" >&2
  rc=1
fi

sh "$here/anchored-refs.sh" --staged || rc=1
sh "$here/comment-density.sh" --staged || rc=1
sh "$here/string-slots.sh" || rc=1
sh "$here/leak-scan.sh" || rc=1
sh "$here/shell-sanity.sh" || rc=1

# A board ledger status and its VERDICTS index must move together (the R8 four-ledger
# agreement); the dpdmux-typestate review caught a passed-status bank without its index entry.
if git diff --cached --name-only | grep -qE '^models/board/(README[.]md|VERDICTS[.]json)$'; then
  if ! cargo test -q -p dpaa2-verify --test ledger_lint; then
    echo "board ledger and VERDICTS.json disagree — a status and its index entry move together (ledger_lint)" >&2
    rc=1
  fi
fi

# Run shellcheck over the suite and hooks; a casual clone without a shellcheck
# binary or uvx is warned and skipped rather than blocked (exit 2).
sc=0
sh "$here/shellcheck-suite.sh" || sc=$?
case "$sc" in
  0) ;;
  2) echo "pre-commit: shellcheck unavailable (no PATH binary, no uvx) — skipping" >&2 ;;
  *) rc=1 ;;
esac

exit "$rc"
