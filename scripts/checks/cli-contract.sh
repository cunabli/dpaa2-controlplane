#!/bin/sh
# cli-contract.sh — the CLI's JSON output vets against its schema under api/.
#
# Stops at the first failure with a FAIL line (nested-cli task 2.3; nested-cli design D6):
#   1. cue vet -c ./... over the api module. Concrete mode is required: plain vet
#      lets a missing required field pass as merely incomplete.
#   2. Every committed insta snapshot of the CLI tree whose body is a JSON
#      document vets -c against #Document in the output package; a snapshot
#      named *__trace.snap holds a --trace file and vets against #Trace
#      (nested-cli task 2.5). Zero such snapshots fails. The lane reads
#      snapshots; it never runs the binary.
#   3. Export + drift (nested-cli task 2.4; nested-cli design D7): the error
#      catalogue re-exports to api/gen/error.json and the help catalogue to
#      api/gen/help.json; a difference from a tracked file fails, and so does
#      any untracked file under api/.
#   4. Fixture sweeps, one folder per package (api/_fixtures/output/,
#      api/_fixtures/error/, api/_fixtures/help/): each fixture is one .cue file
#      that binds its value to the package's definition. accept_*.cue vet
#      green; every refuse_*.cue fails with its `// expect:` header substring
#      in the vet output; the refuse set holds exactly the known count.
# cue is expected on PATH (however it got there); no cue is a FAIL, not a skip.
set -eu

here=$(dirname "$0")
root=$(sh "$here/repo-root.sh")
# A hook or `rebase --exec` exports these; drop them so git finds the repo from the directory.
unset GIT_DIR GIT_WORK_TREE GIT_PREFIX GIT_INDEX_FILE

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
  definition='#Document'
  case $f in *__trace.snap) definition='#Trace' ;; esac
  if ! out=$(cue vet -c -d "$definition" ./output "$tmp/body.json" 2>&1); then
    echo "$out"
    fail "JSON snapshot refused by the schema: $name"
  fi
done
[ "$found" -gt 0 ] || fail "no JSON snapshot under crates/dpaa2-cli/tests/*/snapshots"

cue export ./error --out json --force --outfile gen/error.json ||
  fail "cue export ./error"
git diff --exit-code -- gen/error.json ||
  fail "api/gen/error.json differs from a fresh export of the catalogue"
cue export ./help --out json --force --outfile gen/help.json ||
  fail "cue export ./help"
git diff --exit-code -- gen/help.json ||
  fail "api/gen/help.json differs from a fresh export of the help catalogue"
untracked=$(git ls-files --others --exclude-standard --full-name -- .)
if [ -n "$untracked" ]; then
  echo "$untracked" | sed 's/^/untracked: /'
  fail "untracked files under api/"
fi

# sweep DIR COUNT: _fixtures/DIR/accept_*.cue vet green; exactly COUNT
# _fixtures/DIR/refuse_*.cue fail with their `// expect:` header substring.
sweep() {
  dir=_fixtures/$1 count=$2
  set -- "$dir"/accept_*.cue
  [ -f "$1" ] || fail "no accept fixture under api/$dir"
  for f in "$@"; do
    cue vet -c "$f" || fail "accept fixture refused: api/$f"
  done
  # A count, not a name list: it catches a lost or an unswept fixture with one
  # number to bump when a fixture lands.
  set -- "$dir"/refuse_*.cue
  [ $# -eq "$count" ] && [ -f "$1" ] ||
    fail "expected $count refuse fixtures under api/$dir, found: $*"
  for f in "$@"; do
    want=$(sed -n 's|^// expect: ||p' "$f")
    [ -n "$want" ] || fail "refuse fixture has no // expect: header: api/$f"
    if out=$(cue vet -c "$f" 2>&1); then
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
}

sweep output 36
sweep error 6
sweep help 1

echo "PASS: cli-contract ($found JSON snapshots)"
