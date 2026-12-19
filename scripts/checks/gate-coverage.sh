#!/bin/sh
# gate-coverage.sh — every check script runs in the acceptance floor or says why not.
#
# A detector reachable only through a bypassable path (a hook that --no-verify
# skips) is a gate that lies (review claim L1, bead dpaa2-controlplane-a9a). This
# fails when a scripts/checks/*.sh is neither invoked by quality-floor.sh nor
# named in the allowlist below with a one-line reason. It reads the repo of the
# current directory, so the self-test can plant an orphan in a throwaway repo.
set -eu

root=$(git rev-parse --show-toplevel)
floor="$root/scripts/checks/quality-floor.sh"

# `script reason` — scripts that stay off the floor, one per line.
allow=$(cat <<'ALLOW'
quality-floor.sh the floor itself, the invoker of every gate
pre-commit-lints.sh the pre-commit hook entry point, an invoker of staged lints
commit-msg-check.sh needs a commit message file, so it runs at commit-msg time only
one-writer-check.sh reads staged state and the message file; called by commit-msg-check.sh
anchored-refs.sh staged-diff lint; its --tree mode still has a backlog of bare refs (bead 9ig tracks the backlog)
comment-density.sh staged-diff lint, accepts --staged only
leak-scan.sh staged-diff lint over the lines a commit adds (git diff --cached)
test-lints.sh self-test of the source lints, run by hand when a lint changes
test-commit-msg.sh self-test of commit-msg-check.sh, run by hand when it changes
test-hook-env.sh self-test that the checks find their root under a git hook environment, run by hand when one changes
hook-anchored-refs.sh Claude Code PostToolUse hook, reads the hook JSON on stdin
hook-offload-tripwire.sh Claude Code hook, reads the hook JSON on stdin
repo-root.sh helper that prints the checkout root for the other checks
witness-mutations.sh mutation self-check over quint+cargo, run at review re-verdicts (bead dbl), too slow for the floor
ALLOW
)

rc=0
for f in "$root"/scripts/checks/*.sh; do
  [ -f "$f" ] || continue
  name=$(basename "$f")
  grep -qF "/$name\"" "$floor" 2>/dev/null && continue
  printf '%s\n' "$allow" | awk -v n="$name" '$1 == n { ok = 1 } END { exit !ok }' && continue
  echo "$name: not run by quality-floor.sh and not allowlisted with a reason"
  rc=1
done

exit "$rc"
