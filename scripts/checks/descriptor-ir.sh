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
#   5. Cross-carrier equivalence of the exported JSON with the md §1–§2 rows.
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

# Cross-carrier equivalence: retires at IR-2 with the md parsers
# (interface-descriptor-ir task 2.3).
python3 - "$root/docs/baseline/mc-ioctl-policy.md" dpaa2/gen/dpaa2.json \
  dpaa2/lx2160a/gen/lx2160a.json <<'PY' || fail "md §1–§2 rows disagree with the exported JSON"
import json, re, sys

md_path, plat_path, sil_path = sys.argv[1:4]
md = open(md_path).read()
plat = json.load(open(plat_path))
sil = json.load(open(sil_path))
bad = []

def section(start, end):
    body = md.split(start, 1)[1].split(end, 1)[0]
    lines = body.splitlines() + [""]
    # A table row followed by the |--- rule is a header; each table has one.
    rows = [l for l, nxt in zip(lines, lines[1:])
            if l.startswith("|") and not l.startswith("|---") and not nxt.startswith("|---")]
    return [[c.strip() for c in r.strip("|").split("|")] for r in rows]

# §1 columns: index, name, value, mask, size, token, flags; flags decode to booleans.
s1 = section("## 1. ", "## 2. ")
wl = sil["whitelist"]
if len(s1) != len(wl):
    bad.append(f"§1 has {len(s1)} rows, JSON whitelist has {len(wl)}")
for i, (cells, j) in enumerate(zip(s1, wl)):
    _, name, value, mask, size, token, flags = cells
    words = set() if flags == "-" else set(flags.split(", "))
    if words - {"CAP_NET_ADMIN", "CHECK_MODULE_ID"}:
        bad.append(f"§1 row {i} {name}: unknown flags {flags}")
    want = dict(name=name, value=int(value, 16), mask=int(mask, 16), size=int(size),
                token=token == "true", cap_net_admin="CAP_NET_ADMIN" in words,
                check_module_id="CHECK_MODULE_ID" in words)
    got = {k: j.get(k) for k in want}
    if got != want:
        bad.append(f"§1 row {i} {name}: md {want} != JSON {got}")

# §2: key is the first cell before any parenthetical; symbols cell holds
# `flib = FAM_CMDID_VERB = 0xNNNN` pairs, verb id fam.verb lowercased.
verbs = plat["verbs"]
inv = {r["key"]: r for r in plat["invocations"]}
md_keys, md_words = [], {}
for cells in section("## 2. ", "## 3. "):
    m = re.match(r"(\([^)]*\)|[^(]*?)\s*(\(.*)?$", cells[0])
    key = m.group(1)
    md_keys.append(key)
    pairs = re.findall(r"(\w+) = ((\w+)_CMDID_(\w+)) = (0x[0-9a-f]+)", cells[2])
    for _, sym, fam, vb, val in pairs:
        if md_words.setdefault(sym, int(val, 16)) != int(val, 16):
            bad.append(f"§2 {sym}: two values in md")
    if key not in inv:
        bad.append(f"§2 row {key!r}: missing from JSON invocations")
        continue
    # A row without pairs (dprc sync, generate-dpl summary) carries no per-call
    # facts to compare; its key presence is the check.
    if pairs or not cells[2].startswith("("):
        md_calls = {(f, f"{fam.lower()}.{vb.lower()}", int(v, 16)) for f, _, fam, vb, v in pairs}
        js_calls = {(c["flib"], c["verb"], verbs[c["verb"]]["word"]) for c in inv[key]["calls"]}
        if md_calls != js_calls:
            bad.append(f"§2 row {key!r}: md {sorted(md_calls ^ js_calls)} differ from JSON")
if len(md_keys) != len(set(md_keys)) or set(md_keys) != set(inv):
    bad.append(f"§2 keys differ: md-only {set(md_keys) - set(inv)}, JSON-only {set(inv) - set(md_keys)}")
md_ids = {f"{s.split('_CMDID_')[0].lower()}.{s.split('_CMDID_')[1].lower()}": v
          for s, v in md_words.items()}
js_ids = {k: v["word"] for k, v in verbs.items()}
for k in sorted(set(md_ids) | set(js_ids)):
    if md_ids.get(k) != js_ids.get(k):
        bad.append(f"verb {k}: md {md_ids.get(k)} != JSON {js_ids.get(k)}")

for b in bad:
    print("mismatch:", b)
if not bad:
    print(f"equivalence: {len(wl)} whitelist rows, {len(md_keys)} §2 keys, "
          f"{len(md_ids)} symbol words agree")
sys.exit(1 if bad else 0)
PY

echo "PASS: descriptor-ir"
