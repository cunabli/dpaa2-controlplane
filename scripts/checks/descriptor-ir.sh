#!/bin/sh
# descriptor-ir.sh — the interface descriptor IR's vet + export + diff gate.
#
# Runs over the CUE module under data/ (ADR-0026; interface-descriptor-ir
# design D4), stopping at the first failure with a FAIL line:
#   1. cue vet -c ./... over the module. Concrete mode is required: plain vet
#      lets a missing required field pass as merely incomplete.
#   2. Fixture sweep: data/_fixtures/accept*.cue must vet -c green, and every
#      data/_fixtures/refuse_*.cue must fail vet -c.
#   3. cue export per package into the namespace's gen/ sibling, one JSON per
#      package: dpaa2/gen/dpaa2.json and dpaa2/lx2160a/gen/lx2160a.json.
#   4. Drift: git diff --exit-code over data/ (working tree against the index)
#      fails on a stale JSON or on authored facts the export disagrees with,
#      and any untracked file under data/ (a gen/ JSON never added) fails too.
#   5. Stale citations (design D6): every evidence row in the exported
#      lx2160a.json names a corpus file that exists and, for a line-addressed
#      row, has at least that many lines.
# cue is expected on PATH (however it got there); no cue or no python3 is a
# FAIL, not a skip.
set -eu

here=$(dirname "$0")
root=$(git -C "$here" rev-parse --show-toplevel)
data="$root/data"

fail() {
  echo "FAIL: descriptor-ir: $*"
  exit 1
}

command -v python3 >/dev/null 2>&1 || fail "python3 not found"
command -v cue >/dev/null 2>&1 || fail "cue not found on PATH"

cd "$data"

cue vet -c ./... || fail "cue vet -c ./... over data/"

for f in _fixtures/accept*.cue; do
  cue vet -c "$f" || fail "accept fixture refused: data/$f"
done
for f in _fixtures/refuse_*.cue; do
  if cue vet -c "$f" >/dev/null 2>&1; then
    fail "refuse fixture vets clean: data/$f"
  fi
done

mkdir -p dpaa2/gen dpaa2/lx2160a/gen
cue export ./dpaa2 --out json --force --outfile dpaa2/gen/dpaa2.json ||
  fail "cue export ./dpaa2"
cue export ./dpaa2/lx2160a --out json --force --outfile dpaa2/lx2160a/gen/lx2160a.json ||
  fail "cue export ./dpaa2/lx2160a"

if ! git diff --exit-code --name-only -- . >/dev/null; then
  git diff --name-only -- . | sed 's/^/stale: /'
  fail "data/ differs from the index (stale gen/ JSON or unstaged fact edits)"
fi
untracked=$(git ls-files --others --exclude-standard --full-name -- .)
if [ -n "$untracked" ]; then
  echo "$untracked" | sed 's/^/untracked: /'
  fail "untracked files under data/ (gen/ JSON not added)"
fi

python3 - "$root" dpaa2/lx2160a/gen/lx2160a.json <<'PY' || fail "stale evidence citations"
import json, sys
from pathlib import Path

root, sil = Path(sys.argv[1]), json.load(open(sys.argv[2]))
bad = []
for row in sil["whitelist"]:
    for ev in row["evidence"]:
        path = root / ev["file"]
        if not path.is_file():
            bad.append(f"{ev['id']}: {ev['file']} does not exist")
        elif "line" in ev:
            with open(path, "rb") as fh:
                n = sum(1 for _ in fh)
            if n < ev["line"]:
                bad.append(f"{ev['id']}: {ev['file']} has {n} lines, cites line {ev['line']}")
for b in bad:
    print(f"stale: {b}")
sys.exit(1 if bad else 0)
PY

echo "PASS: descriptor-ir"
