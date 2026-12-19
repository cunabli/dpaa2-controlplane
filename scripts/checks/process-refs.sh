#!/bin/sh
# process-refs.sh — what dpaa2ctl can emit carries no process references.
#
# Usage: process-refs.sh snapshots|literals|text <file>
#   snapshots: committed CLI snapshots (insta .snap past its header, trycmd
#              cases) under crates/dpaa2-tools and crates/dpaa2-cli.
#   literals:  text inside string literals of non-test source in every crate;
#              comments, identifiers and #[cfg(test)] module blocks are skipped.
#   text:      every line of one file (the help walk's render); it ignores the
#              allowlist and always enforces.
# Banned: decision record numbers, design-decision ids, task numbers, tracker
# ids, openspec change names, board suite ids, register row ids (nested-cli
# design D12). Prints `file:line: class: text` per hit and a count line.
#
# Allowlist rows (PROCESS_REFS_ALLOW=<file> overrides it for the self-test) are
# `<path-prefix><TAB><reason>`, or `<path>:<fragment><TAB><reason>` to exempt
# only the hits in that one file whose line contains the fragment; a row without
# a reason always fails. A row that exempts nothing in a lane whose files it
# covers, or covers no scanned file at all, is stale.
set -eu

# Enforcing; PROCESS_REFS_ENFORCE=0 reports without failing.
enforce=${PROCESS_REFS_ENFORCE:-1}

lane=${1:-}
case "$lane" in
  snapshots|literals) ;;
  text) [ -f "${2:-}" ] || lane= ;;
  *) lane= ;;
esac
[ -n "$lane" ] || { echo "usage: process-refs.sh snapshots|literals|text <file>" >&2; exit 2; }

here=$(cd "$(dirname "$0")" && pwd)
allow=${PROCESS_REFS_ALLOW:-$here/process-refs.allow}
if [ "$lane" = text ]; then
  file=$(cd "$(dirname "$2")" && pwd)/$(basename "$2") allow=/dev/null enforce=1
fi
cd "$(git rev-parse --show-toplevel)"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

git ls-files -- 'crates/dpaa2-tools/*' 'crates/dpaa2-cli/*' |
  grep -E '\.(snap|trycmd)$|/tests/cli/cases/.*\.(toml|stdout|stderr)$' > "$tmp/snapshots" || true
find crates -path 'crates/*/src/*' -name '*.rs' ! -path '*/tests/*' \
     ! -name '*_tests.rs' ! -name testkit.rs | sort > "$tmp/literals"
cat "$tmp/snapshots" "$tmp/literals" > "$tmp/all"
[ "$lane" = text ] && printf '%s\n' "$file" > "$tmp/text"

# Change names come from the openspec tree; archive dirs carry a date prefix.
for dir in openspec/changes/*/ openspec/changes/archive/*/; do
  [ -d "$dir" ] && basename "$dir"
done | sed 's/^[0-9]\{4\}-[0-9][0-9]-[0-9][0-9]-//' | grep -vx archive > "$tmp/slugs" || true
slugs=$(paste -sd'|' "$tmp/slugs")

# The banned pattern, one `class<TAB>ERE` per line.
tab=$(printf '\t')
classes="decision-record${tab}ADR-[0-9][0-9][0-9][0-9]
design-decision${tab}(^|[^A-Za-z0-9_])D[0-9][0-9]?([^A-Za-z0-9_]|$)
task-number${tab}[Tt]ask [0-9]+\\.[0-9]+
tracker-id${tab}dpaa2-controlplane-[a-z0-9]
board-suite${tab}(^|[^A-Za-z0-9_-])V-[A-Z]+(-[A-Z]+)*-[0-9]+
register-row${tab}DP[A-Z]+-I[0-9]+"
[ -n "$slugs" ] && classes="$classes
change-name${tab}(^|[^A-Za-z0-9_-])($slugs)([^A-Za-z0-9_-]|$)"

# ENVIRON, not -v: awk -v would expand the backslashes inside a pattern.
: > "$tmp/hits"
if [ -s "$tmp/$lane" ]; then
  CLASSES="$classes" xargs awk -v lane="$lane" '
    BEGIN {
      n = split(ENVIRON["CLASSES"], rows, "\n")
      for (k = 1; k <= n; k++) {
        t = index(rows[k], "\t"); name[k] = substr(rows[k], 1, t - 1); pattern[k] = substr(rows[k], t + 1)
      }
    }
    # Splits a line into code (outside literals and comments) and text (inside
    # string and raw-string literals); str/raw carry an open literal across lines.
    function split_line(line,   i, c, rest) {
      code = ""; text = ""; i = 1
      while (i <= length(line)) {
        c = substr(line, i, 1); rest = substr(line, i)
        if (raw != "") {
          if (index(rest, raw) == 1) { i += length(raw); raw = ""; text = text " " } else { text = text c; i++ }
        } else if (str) {
          if (c == "\\") { text = text substr(line, i, 2); i += 2 }
          else { if (c == "\"") { str = 0; c = " " } text = text c; i++ }
        } else if (substr(rest, 1, 2) == "//") {
          break
        } else if (match(rest, /^r#*"/)) {
          raw = "\"" substr(rest, 2, RLENGTH - 2); i += RLENGTH
        } else if (c == "\"") {
          str = 1; i++
        } else if (match(rest, "^\047(\\\\u\\{[0-9a-fA-F]+\\}|\\\\.|[^\\\\\047])\047")) {
          i += RLENGTH
        } else { code = code c; i++ }
      }
    }
    FNR == 1 { str = 0; raw = ""; skip = 0; pend = 0; header = 0 }
    lane != "literals" {
      if (lane == "snapshots" && FNR == 1 && FILENAME ~ /\.snap$/ && $0 == "---") { header = 1; next }
      if (header) { if ($0 == "---") header = 0; next }
      text = $0
    }
    lane == "literals" {
      if (pend && !str && raw == "" && $0 ~ /^[[:space:]]*(pub[^ ]* )?mod [a-z_]+[[:space:]]*\{/) { skip = 1; depth = 0 }
      opened = (str || raw != "")
      pend = !opened && $0 ~ /^[[:space:]]*#\[cfg\(test\)\]/
      split_line($0)
      if (skip) {
        depth += gsub(/\{/, "{", code) - gsub(/\}/, "}", code)
        if (depth <= 0) skip = 0
        next
      }
    }
    {
      for (k = 1; k <= n; k++)
        if (pattern[k] != "" && text ~ pattern[k]) { print FILENAME ":" FNR ": " name[k] ": " $0; break }
    }
  ' < "$tmp/$lane" > "$tmp/hits"
fi

awk -v lane="$lane" -v enforce="$enforce" \
    -v allow_file="$allow" -v lane_file="$tmp/$lane" -v all_file="$tmp/all" '
  # A path-prefix row covers the files under it; a fragment row covers its one file.
  function covers(k, f) { return fragment[k] == "" ? index(f, prefix[k]) == 1 : f == prefix[k] }
  FILENAME == allow_file {
    if ($0 ~ /^[[:space:]]*$/ || $0 ~ /^#/) next
    t = index($0, "\t")
    if (t == 0 || substr($0, t + 1) ~ /^[[:space:]]*$/) { print "allowlist row without a reason: " $0; bad = 1; next }
    rows++; key[rows] = substr($0, 1, t - 1); prefix[rows] = key[rows]; fragment[rows] = ""
    c = index(key[rows], ":")
    if (c) { prefix[rows] = substr(key[rows], 1, c - 1); fragment[rows] = substr(key[rows], c + 1) }
    next
  }
  FILENAME == lane_file { for (k = 1; k <= rows; k++) if (covers(k, $0)) covers_lane[k] = 1; next }
  FILENAME == all_file { for (k = 1; k <= rows; k++) if (covers(k, $0)) covers_any[k] = 1; next }
  {
    file = substr($0, 1, index($0, ":") - 1)
    text = $0; sub(/^[^:]*:[0-9]+: [a-z-]+: /, "", text)
    for (k = 1; k <= rows; k++)
      if (covers(k, file) && (fragment[k] == "" || index(text, fragment[k]))) { used[k]++; exempt++; next }
    print; hits++
  }
  END {
    for (k = 1; k <= rows; k++)
      if (!used[k] && (covers_lane[k] || !covers_any[k])) { print "stale allowlist row: " key[k]; stale++ }
    printf "process-refs %s: %d hits, %d allowlisted, %d stale rows (enforce=%s)\n", lane, hits, exempt, stale, enforce
    if (bad) exit 1
    exit (enforce == 1 && hits + stale > 0) ? 1 : 0
  }
' "$allow" "$tmp/$lane" "$tmp/all" "$tmp/hits"
