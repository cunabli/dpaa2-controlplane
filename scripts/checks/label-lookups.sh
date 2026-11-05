#!/bin/sh
# label-lookups.sh — row resolution by label lives in the matcher alone.
#
# Every pass resolves an observed row through crates/dpaa2-api/src/plan/matcher.rs
# (design D6 point 1; matcher-unification). This flags a pass-local label scan in
# production code anywhere else: a find/find_map/position/any/filter whose
# closure compares a label within three lines, or a labeled( first-match helper.
# Test modules (#[cfg(test)] mod … { … }) and /tests/ trees are out of scope:
# their label scans are fixture builders and oracles, not resolution sites.
# Accepted hits live in the allowlist below as `file:line-fragment`, each with
# its reason; LABEL_LOOKUPS_ALLOW=<file> overrides it for the self-test.
set -eu

if [ -n "${LABEL_LOOKUPS_ALLOW:-}" ]; then
  allow=$(cat "$LABEL_LOOKUPS_ALLOW")
else
  allow=$(cat <<'ALLOW'
# classify_container, plan_prune's declared-label census over dprc containers:
# a membership test, not an attribution (the row-13 membership reasoning applied
# to dprc containers; design D5; matcher-unification task 5.3).
crates/dpaa2-api/src/plan/dprc.rs:declared.values().any(|c| c.label == observed.label)
# judge_dpseci's signature census: collects the custody multiset for the
# assign-or-refuse judgment, a membership collection, not a first-match pick
# (design D5 row 19, the named style precedent; matcher-unification).
crates/dpaa2-mc/src/populate.rs:rows.iter().filter(|r| r.label.as_str() == label.as_str())
ALLOW
)
fi

find crates -path '*/src/*' -name '*.rs' ! -path '*/tests/*' \
     ! -path 'crates/dpaa2-api/src/plan/matcher.rs' | sort |
  while read -r f; do
    awk -v F="$f" '
      pend && /^[[:space:]]*(pub[^ ]* )?mod [a-z_]+[[:space:]]*\{/ { skip = 1; depth = 0 }
      { pend = 0 }
      /^[[:space:]]*#\[cfg\(test\)\]/ { pend = 1 }
      skip {
        depth += gsub(/\{/, "{") - gsub(/\}/, "}")
        if (depth <= 0) skip = 0
        next
      }
      /\.(find|find_map|position|any|filter)\(/ { start = NR }
      start && NR - start <= 3 && /label[a-z_]*(\(\))?(\.as_str\(\))?[[:space:]]*==|==[[:space:]]*[^&|]*label/ {
        print F ":" NR ":" $0; start = 0
      }
      /labeled\(/ { print F ":" NR ":" $0 }
    ' "$f"
  done |
  awk -v allow="$allow" '
    BEGIN {
      na = split(allow, lines, "\n")
      for (idx = 1; idx <= na; idx++) {
        a = lines[idx]
        if (a == "" || substr(a, 1, 1) == "#") continue
        i = index(a, ":"); nk++; af[nk] = substr(a, 1, i-1); ag[nk] = substr(a, i+1)
      }
    }
    {
      i = index($0, ":"); file = substr($0, 1, i-1); rest = substr($0, i+1)
      j = index(rest, ":"); content = substr(rest, j+1)
      for (m = 1; m <= nk; m++)
        if (af[m] == file && index(content, ag[m]) > 0) { next }
      print "label lookup outside plan/matcher.rs: " $0; n++
    }
    END { exit (n > 0) ? 1 : 0 }
  '
