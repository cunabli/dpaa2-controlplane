#!/bin/sh
# test-hook-env.sh — self-test that the checks find their root when git runs
# them from a hook or a `rebase --exec` step, which export GIT_DIR.
#
# A stub shellcheck echoes the paths it is given, so the case proves the suite
# reaches scripts/checks/*.sh and .githooks/* with no doubled path and no skip.
set -eu

checks=$(cd "$(dirname "$0")" && pwd)
repo=$(sh "$checks/repo-root.sh")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

fail() { echo "SELFTEST FAIL: $1"; exit 1; }

printf '#!/bin/sh\necho "$@"\n' > "$tmp/shellcheck"
chmod +x "$tmp/shellcheck"
cd "$repo"
GIT_DIR=$(git rev-parse --absolute-git-dir)
GIT_INDEX_FILE="$GIT_DIR/index"
export GIT_DIR GIT_INDEX_FILE

out=$(PATH="$tmp:$PATH" sh "$checks/shellcheck-suite.sh" 2>&1) || fail "shellcheck-suite failed under a hook environment"
case "$out" in
  *scripts/checks/scripts/checks*) fail "shellcheck-suite doubled its path under a hook environment" ;;
  *"$repo/scripts/checks/quality-floor.sh"*"$repo/.githooks/pre-commit"*) ;;
  *) fail "shellcheck-suite missed the suite or the hooks under a hook environment" ;;
esac

# The edit-time hooks must check the path, never exit 0 on a misread root.
rc=0
printf '{"tool_input":{"file_path":"%s"}}' "$repo/crates/x/src/lib.rs" |
  sh "$checks/hook-offload-tripwire.sh" >/dev/null 2>&1 || rc=$?
[ "$rc" = 2 ] || fail "tripwire skipped silently under a hook environment"

echo "SELFTEST PASS"
