#!/bin/sh
# root-constants.sh — production code reads its root from the backend, not as dprc.1.
#
# A run acts in the container --root names, so the library and CLI crates must
# not assume dprc.1 (object-mutations task 3.9.1). This lists each use of
# DprcId::ROOT, CONNECT_ANCESTOR, DprcId::new(1), a const set to DprcId(1) or
# Self(1), and the literal "dprc.1" in the non-test code of dpaa2-api, dpaa2-mc, dpaa2-hal, dpaa2-config, dpaa2-tools and
# dpaa2-cli. Test modules (#[cfg(test)] mod … { … }), tests/ trees and
# comment-only lines are skipped; the test-module skip is the one label-lookups.sh
# uses. dpaa2-verify is out of scope: it drives a board whose root is dprc.1.
# Prints `file:line: text` per hit and a count line.
#
# Allowlist rows (ROOT_CONSTANTS_ALLOW=<file> overrides it for the self-test) are
# `<path>:<fragment><TAB><reason>`: each exempts the hits of that file whose line
# holds the fragment. A row without a reason always fails; a row that exempts
# nothing is stale and counts as a hit.
set -eu

# Fails on any hit; 0 reports only (ROOT_CONSTANTS_ENFORCE overrides it).
enforce=${ROOT_CONSTANTS_ENFORCE:-1}

here=$(cd "$(dirname "$0")" && pwd)
allow=${ROOT_CONSTANTS_ALLOW:-$here/root-constants.allow}
cd "$(git rev-parse --show-toplevel)"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

: > "$tmp/files"
for crate in dpaa2-api dpaa2-mc dpaa2-hal dpaa2-config dpaa2-tools dpaa2-cli; do
  [ -d "crates/$crate" ] || continue
  find "crates/$crate" -path '*/src/*' -name '*.rs' ! -path '*/tests/*' >> "$tmp/files"
done
# A file that is a whole test module (`#[cfg(test)] mod name;`) is test code too.
while read -r f; do
  awk -v F="$f" '
    pend && match($0, /^[[:space:]]*(pub[^ ]* )?mod [a-z_0-9]+;/) {
      name = $0; sub(/^[[:space:]]*(pub[^ ]* )?mod /, "", name); sub(/;.*/, "", name)
      dir = F; sub(/[^\/]*$/, "", dir); base = F; sub(/^.*\//, "", base); sub(/\.rs$/, "", base)
      if (base != "lib" && base != "mod" && base != "main") dir = dir base "/"
      print dir name ".rs"; print dir name "/mod.rs"
    }
    { pend = ($0 ~ /^[[:space:]]*#\[cfg\(test\)\]/) }
  ' "$f"
done < "$tmp/files" > "$tmp/test-modules"
grep -vxF -f "$tmp/test-modules" "$tmp/files" > "$tmp/scanned" || true
sort -o "$tmp/files" "$tmp/scanned"

: > "$tmp/hits"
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
    /^[[:space:]]*\/\// { next }
    /DprcId::ROOT([^A-Za-z0-9_]|$)|CONNECT_ANCESTOR([^A-Za-z0-9_]|$)|DprcId::new\(1\)|const [A-Z_0-9]+: (DprcId|Self) = (DprcId|Self)(::new)?\(1\)|"dprc\.1"/ {
      print F ":" NR ": " $0
    }
  ' "$f" >> "$tmp/hits"
done < "$tmp/files"

awk -v enforce="$enforce" -v allow_file="$allow" '
  FILENAME == allow_file {
    if ($0 ~ /^[[:space:]]*$/ || $0 ~ /^#/) next
    t = index($0, "\t")
    if (t == 0 || substr($0, t + 1) ~ /^[[:space:]]*$/) { print "allowlist row without a reason: " $0; bad = 1; next }
    rows++; key[rows] = substr($0, 1, t - 1)
    c = index(key[rows], ":"); path[rows] = substr(key[rows], 1, c - 1); fragment[rows] = substr(key[rows], c + 1)
    next
  }
  {
    file = substr($0, 1, index($0, ":") - 1)
    text = $0; sub(/^[^:]*:[0-9]+: /, "", text)
    for (k = 1; k <= rows; k++)
      if (file == path[k] && index(text, fragment[k])) { used[k]++; exempt++; next }
    print; hits++
  }
  END {
    for (k = 1; k <= rows; k++)
      if (!used[k]) { print "stale allowlist row: " key[k]; hits++ }
    printf "root-constants: %d hits, %d allowlisted (enforce=%s)\n", hits, exempt, enforce
    if (bad) exit 1
    exit (enforce == 1 && hits > 0) ? 1 : 0
  }
' "$allow" "$tmp/hits"
