#!/bin/sh
# cli-contract.sh — the CLI's JSON output vets against its schema under api/.
#
# Stops at the first failure with a FAIL line (nested-cli task 2.3; nested-cli design D6):
#   1. cue vet -c ./... over the api module. Concrete mode is required: plain vet
#      lets a missing required field pass as merely incomplete.
#   2. Every committed insta snapshot of the CLI tree whose body is a JSON
#      document vets -c against #Document in the output package. Zero such
#      snapshots fails. The lane reads snapshots; it never runs the binary.
#   3. Fixture sweep: api/_fixtures/accept_*.json vet green; every refuse_*.json
#      fails with its .expect sidecar substring in the vet output; the refuse
#      set holds exactly the known count.
# cue is expected on PATH (however it got there); no cue is a FAIL, not a skip.
set -eu

here=$(dirname "$0")
root=$(git -C "$here" rev-parse --show-toplevel)

fail() {
  echo "FAIL: cli-contract: $*"
  exit 1
}

command -v cue >/dev/null 2>&1 || fail "cue not found on PATH"

cd "$root/api"

cue vet -c ./... || fail "cue vet -c ./... over api/"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# The flat commands' snapshots predate the contract; this exemption goes at nested-cli task 5.9.
exempt=flat

found=0
for f in "$root"/crates/dpaa2-cli/tests/*/snapshots/*.snap; do
  [ -f "$f" ] || continue
  case $f in */tests/"$exempt"/*) continue ;; esac
  # The body is what follows the insta header's closing --- line.
  awk 'n >= 2 { print } /^---$/ && n < 2 { n++ }' "$f" >"$tmp/body.json"
  [ "$(head -c 1 "$tmp/body.json")" = "{" ] || continue
  found=$((found + 1))
  name=${f#"$root"/}
  if ! out=$(cue vet -c -d '#Document' ./output "$tmp/body.json" 2>&1); then
    echo "$out"
    fail "JSON snapshot refused by the schema: $name"
  fi
done
[ "$found" -gt 0 ] || fail "no JSON snapshot under crates/dpaa2-cli/tests/*/snapshots"

set -- _fixtures/accept_*.json
[ -f "$1" ] || fail "no accept fixture under api/_fixtures"
for f in "$@"; do
  cue vet -c -d '#Document' ./output "$f" || fail "accept fixture refused: api/$f"
done
# A count, not a name list: it catches a lost or an unswept fixture with one
# number to bump when a fixture lands.
set -- _fixtures/refuse_*.json
[ $# -eq 5 ] && [ -f "$1" ] || fail "expected 5 refuse fixtures under api/_fixtures, found: $*"
for f in "$@"; do
  want=$(cat "${f%.json}.expect" 2>/dev/null) || fail "refuse fixture has no .expect sidecar: api/$f"
  [ -n "$want" ] || fail "refuse fixture has an empty .expect sidecar: api/$f"
  if out=$(cue vet -c -d '#Document' ./output "$f" 2>&1); then
    fail "refuse fixture vets clean: api/$f"
  fi
  case $out in
    *"$want"*) ;;
    *)
      echo "$out"
      fail "refuse fixture refused without its expect substring: api/$f"
      ;;
  esac
done

echo "PASS: cli-contract ($found JSON snapshots)"
