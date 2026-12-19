#!/bin/sh
# descriptor-ir.sh — the interface descriptor IR's vet + export + diff gate.
#
# Runs over the CUE module under data/ (ADR-0026; interface-descriptor-ir
# design D4), stopping at the first failure with a FAIL line:
#   1. cue vet -c ./... over the module. Concrete mode is required: plain vet
#      lets a missing required field pass as merely incomplete.
#   2. Fixture sweep: data/_fixtures/accept*.cue must vet -c green, and every
#      data/_fixtures/refuse_*.cue must fail vet -c with its `// expect:`
#      header substring in the vet output; the refuse set must hold exactly
#      the known fixture count. The promoted-trace JSON under
#      dpaa2/lx2160a/conformance/ and its _fixtures/ get the same sweep
#      against #PromotedTrace, expect substrings in .expect sidecars.
#   3. cue export per package into the namespace's gen/ sibling, one JSON per
#      package: dpaa2/gen/dpaa2.json and dpaa2/lx2160a/gen/lx2160a.json; then
#      the generators rerun: mc_census.py --evidence (evidence.cue, needs the
#      restool tree) and mc-ioctl-policy.py (the policy md and qnt).
#   4. Drift: git diff --exit-code over data/ and the generated md and qnt
#      (working tree against the index) fails on a stale output or on authored
#      facts the export disagrees with, and any untracked file under data/ (a
#      gen/ JSON never added) fails too. No crate may invoke the cue binary.
#   5. Stale citations (design D6): every evidence row in the exported
#      lx2160a.json, whitelist, migration ledger, error surface, and
#      indicator evidence and sightings, and refusal probes alike,
#      names a corpus file that exists and, for a line-addressed row, has at
#      least that many lines.
# cue is expected on PATH (however it got there); no cue or no python3 is a
# FAIL, not a skip.
set -eu

here=$(dirname "$0")
root=$(sh "$here/repo-root.sh")
# A hook or `rebase --exec` exports these; drop them so git finds the repo from the directory.
unset GIT_DIR GIT_WORK_TREE GIT_PREFIX GIT_INDEX_FILE
data="$root/data"

fail() {
  echo "FAIL: descriptor-ir: $*"
  exit 1
}

command -v python3 >/dev/null 2>&1 || fail "python3 not found"
command -v cue >/dev/null 2>&1 || fail "cue not found on PATH"
# The restool tree sits beside the main checkout; a linked worktree finds that
# checkout through the common git dir. RESTOOL_PATH overrides the default.
common=$(git -C "$root" rev-parse --path-format=absolute --git-common-dir 2>/dev/null) || common="$root/.git"
main=${common%/.git}
restool="${RESTOOL_PATH:-${main%/*/*}/src/restool}"
[ -d "$restool/mc_v10" ] || fail "restool tree not found at $restool; set RESTOOL_PATH to the restool source tree (mc_census.py --evidence reads it)"

cd "$data"

cue vet -c ./... || fail "cue vet -c ./... over data/"

for f in _fixtures/accept*.cue; do
  cue vet -c "$f" || fail "accept fixture refused: data/$f"
done
# A count, not a name list: it catches a lost or an unswept fixture with one
# number to bump when a fixture lands.
set -- _fixtures/refuse_*.cue
[ $# -eq 27 ] && [ -f "$1" ] || fail "expected 27 refuse fixtures under data/_fixtures, found: $*"
for f in "$@"; do
  want=$(sed -n 's|^// expect: ||p' "$f")
  [ -n "$want" ] || fail "refuse fixture has no // expect: header: data/$f"
  if out=$(cue vet -c "$f" 2>&1); then
    fail "refuse fixture vets clean: data/$f"
  fi
  case $out in
    *"$want"*) ;;
    *)
      echo "$out"
      fail "refuse fixture refused without its expect substring: data/$f"
      ;;
  esac
done

# The promoted-trace corpus is JSON, not package members: vet each file
# against #PromotedTrace by hand. An empty corpus fails.
conf=dpaa2/lx2160a/conformance
set -- "$conf"/*.json
[ -f "$1" ] || fail "no promoted traces under data/$conf"
cue vet -c -d '#PromotedTrace' dpaa2/schema.cue "$@" "$conf/_fixtures/kitchen_sink.json" ||
  fail "promoted trace or kitchen sink refused under data/$conf"
# JSON carries no comments, so each refusal's expect substring sits in a
# .expect sidecar; the same files feed PromotedTrace::parse in
# tests/conformance_corpus.rs.
set -- "$conf"/_fixtures/refuse_*.json
[ $# -eq 4 ] && [ -f "$1" ] || fail "expected 4 promoted-trace refuse fixtures under data/$conf/_fixtures, found: $*"
for f in "$@"; do
  want=$(cat "${f%.json}.expect" 2>/dev/null) || fail "refuse fixture has no .expect sidecar: data/$f"
  [ -n "$want" ] || fail "refuse fixture has an empty .expect sidecar: data/$f"
  if out=$(cue vet -c -d '#PromotedTrace' dpaa2/schema.cue "$f" 2>&1); then
    fail "refuse fixture vets clean: data/$f"
  fi
  case $out in
    *"$want"*) ;;
    *)
      echo "$out"
      fail "refuse fixture refused without its expect substring: data/$f"
      ;;
  esac
done

mkdir -p dpaa2/gen dpaa2/lx2160a/gen
cue export ./dpaa2 --out json --force --outfile dpaa2/gen/dpaa2.json ||
  fail "cue export ./dpaa2"
cue export ./dpaa2/lx2160a --out json --force --outfile dpaa2/lx2160a/gen/lx2160a.json ||
  fail "cue export ./dpaa2/lx2160a"

# --extract stays a manual step: it reads the out-of-repo vendor trees.
python3 -I "$root/models/helpers/mc_census.py" --restool "$restool" --evidence >/dev/null ||
  fail "mc_census.py --evidence"
python3 -I "$root/models/helpers/mc-ioctl-policy.py" --restool "$restool" >/dev/null ||
  fail "mc-ioctl-policy.py render"

generated="../docs/baseline/mc-ioctl-policy.md ../models/core/ioctl_policy.qnt"
# shellcheck disable=SC2086 # word-split the fixed path list
if ! git diff --exit-code --name-only -- . $generated >/dev/null; then
  git diff --name-only -- . $generated | sed 's/^/stale: /'
  fail "data/ or a generated output differs from the index (stale generator output or unstaged fact edits)"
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
indicators = sil["indicators"].values()
rows = [*sil["whitelist"], *sil["ledger"].values(), *sil["error_surface"]["errno"], *sil["error_surface"]["policy"], *indicators, *sil["refusal_probes"].values()]
rows += [{"evidence": [s["observed"] for s in ind["sightings"]]} for ind in indicators]
for row in rows:
    for ev in row["evidence"]:
        path = root / ev["file"]
        if not path.is_file():
            bad.append(f"{ev['id']}: {ev['file']} does not exist")
        elif "line" in ev:
            with open(path, "rb") as fh:
                n = sum(1 for _ in fh)
            if n < ev["line"]:
                bad.append(f"{ev['id']}: {ev['file']} has {n} lines, cites line {ev['line']}")
        elif "anchor" in ev and ev["anchor"] not in path.read_text():
            bad.append(f"{ev['id']}: {ev['file']} lacks anchor {ev['anchor']!r}")
for b in bad:
    print(f"stale: {b}")
sys.exit(1 if bad else 0)
PY

if grep -rnE 'Command::new\("cue"\)|(^|[;&|(`[:space:]])cue (vet|export|eval|def|fmt|cmd|mod|version)( |$)' "$root/crates"; then
  fail "a crate invokes the cue binary (cue stays a gate-time tool)"
fi

echo "PASS: descriptor-ir"
