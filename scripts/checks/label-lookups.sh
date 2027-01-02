#!/bin/sh
# label-lookups.sh — row resolution by label lives in the matcher alone.
#
# Every pass resolves an observed row through crates/dpaa2-api/src/plan/matcher.rs
# (design D6 point 1; matcher-unification). This flags a pass-local label scan in
# production code anywhere else: a find/rfind/find_map/position/any/filter whose
# closure compares a label within three lines, or a labeled( first-match helper.
# Test modules (#[cfg(test)] mod … { … }) and /tests/ trees are out of scope:
# their label scans are fixture builders and oracles, not resolution sites. The
# skip counts braces after stripping string, raw-string, and char literals (an
# open literal carries across lines), so a "{" inside a literal cannot hold it
# open past the module's end.
# Accepted hits live in the allowlist below as `file:line-fragment`, each with
# its reason; LABEL_LOOKUPS_ALLOW=<file> overrides it for the self-test. Each
# entry must suppress exactly one hit: a second copy of the fragment or a stale
# entry that matches nothing fails the lint.
#
# Residual: a rebuilt label->row map read with .get(label), .eq()/matches!
# equality forms, and equalities between two plain variables escape the regex.
# The backstop is the conformance twins and the perturbed matrix runners
# (converges_after/refuses_after); it holds only where matrix rows exist.
# Comments are not stripped: an unbalanced brace in a // comment inside a test
# module still skews the skip's brace count.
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
crates/dpaa2-tools/src/orchestration/population.rs:rows.iter().filter(|r| r.label.as_str() == label.as_str())
ALLOW
)
fi

find crates -path '*/src/*' -name '*.rs' ! -path '*/tests/*' \
     ! -path 'crates/dpaa2-api/src/plan/matcher.rs' | sort |
  while read -r f; do
    awk -v F="$f" '
      # Drops string, raw-string, and char literals; str/raw carry an open
      # literal across lines. A lone quote (a lifetime) passes through.
      function strip(line,   out, i, c, rest) {
        out = ""; i = 1
        while (i <= length(line)) {
          c = substr(line, i, 1); rest = substr(line, i)
          if (raw != "") {
            if (index(rest, raw) == 1) { i += length(raw); raw = "" } else i++
          } else if (str) {
            if (c == "\\") i += 2; else { if (c == "\"") str = 0; i++ }
          } else if (match(rest, /^r#*"/)) {
            raw = "\"" substr(rest, 2, RLENGTH - 2); i += RLENGTH
          } else if (c == "\"") {
            str = 1; i++
          } else if (match(rest, "^\047(\\\\u\\{[0-9a-fA-F]+\\}|\\\\.|[^\\\\\047])\047")) {
            i += RLENGTH
          } else { out = out c; i++ }
        }
        return out
      }
      pend && /^[[:space:]]*(pub[^ ]* )?mod [a-z_]+[[:space:]]*\{/ { skip = 1; depth = 0; str = 0; raw = "" }
      { pend = 0 }
      /^[[:space:]]*#\[cfg\(test\)\]/ { pend = 1 }
      skip {
        s = strip($0)
        depth += gsub(/\{/, "{", s) - gsub(/\}/, "}", s)
        if (depth <= 0) skip = 0
        next
      }
      /\.(find|rfind|find_map|position|any|filter)\(/ { start = NR }
      start && NR - start <= 3 && /label[a-z_]*(\(\))?(\.as_str\(\))?[[:space:]]*==|==[[:space:]]*[^&|]*label/ {
        print F ":" NR ":" $0; start = 0
      }
      /labeled\(/ { print F ":" NR ":" $0 }
    ' "$f"
  done |
  ALLOW="$allow" awk '
    # ENVIRON, not -v: awk -v would expand a backslash escape inside an entry.
    BEGIN {
      na = split(ENVIRON["ALLOW"], lines, "\n")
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
        if (af[m] == file && index(content, ag[m]) > 0) { hits[m]++; next }
      print "label lookup outside plan/matcher.rs: " $0; n++
    }
    END {
      for (m = 1; m <= nk; m++)
        if (hits[m] + 0 != 1) {
          print "allowlist entry matched " hits[m] + 0 " lines, want 1: " af[m] ":" ag[m]; n++
        }
      exit (n > 0) ? 1 : 0
    }
  '
