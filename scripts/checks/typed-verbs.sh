#!/bin/sh
# typed-verbs.sh — counts what change typed-orchestration removes, one detector per outcome.
#
#   O1 backend-acts: a backend that changes the board twice in one method. It lists
#      the composite create helpers and the in-method label and plug calls in the
#      non-test code of dpaa2-mc and the fake board.
#   O3 flow-acts: a create, label, plug or connect a pass or a mutation issues
#      itself instead of through a verb: the McControl calls and wire primitives of
#      those acts in dpaa2-tools and in the dpaa2-mc pool and population sequences.
#   O4 root-lookups: the root asked of a backend (`.root()`, `fn root(`, the
#      `answer` row of the verbs! table) and a function that takes a bare root or
#      ancestor container beside a backend or a run, in the non-test code of every
#      crate but dpaa2-verify. A backend's constructor and the contract's own
#      methods take the root by design and are not listed.
#
# Test modules (#[cfg(test)] mod … { … } and whole test-module files), tests/
# trees and comment-only lines are skipped, as root-constants.sh skips them.
# Residual: a text scan; a board change made through a helper it does not name,
# and a multi-line call split before its `(`, escape it.
# Prints `detector: file:line: text` per hit and one count line per detector.
# Report-only: it fails only when TYPED_VERBS_ENFORCE=1 and a count is not zero.
set -eu

enforce=${TYPED_VERBS_ENFORCE:-0}

root=$(sh "$(dirname "$0")/repo-root.sh")
cd "$root"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# files <path>...: the .rs files under the paths, less tests/ trees and the files
# a `#[cfg(test)] mod name;` line makes whole test modules.
files() {
  find "$@" -name '*.rs' ! -path '*/tests/*' 2>/dev/null | sort > "$tmp/all"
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
  done < "$tmp/all" > "$tmp/test-modules"
  grep -vxF -f "$tmp/test-modules" "$tmp/all" || true
}

# awk -v reads backslash escapes, so each regex brackets its metacharacters.
# scan <detector> <regex> <signature-regex>: prints each non-test, non-comment line
# of the files on stdin that matches <regex>, and the first line of each function
# signature that matches <signature-regex> and also takes a backend or a run.
# An empty regex matches nothing.
scan() {
  while read -r f; do
    awk -v F="$f" -v D="$1" -v RE="$2" -v SIG="$3" '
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
      RE != "" && $0 ~ RE { print D ": " F ":" NR ": " $0 }
      !sig && /(^|[^a-z_])fn [a-z_0-9]+/ { sig = 1; head = F ":" NR ": " $0; buf = "" }
      sig { buf = buf " " $0 }
      sig && /[{;][[:space:]]*$/ {
        sig = 0
        if (SIG != "" && buf ~ SIG && buf ~ /(mc|run|backend|acting): |McControl|Acting|Run[^A-Za-z]/)
          print D ": " head
      }
    ' "$f"
  done
}

files crates/dpaa2-mc/src crates/dpaa2-api/src/contract/fake.rs |
  scan backend-acts \
    'composed_create[(]|create_and_plug[(]|pool_create[(]|stamp_label[(]|assign_plugged[(]|After::' \
    '' > "$tmp/backend-acts"

files crates/dpaa2-tools/src crates/dpaa2-mc/src/pool.rs crates/dpaa2-mc/src/populate.rs |
  scan flow-acts \
    '[.](create_dpni|create_dpni_in|connect|dprc_connect|set_label|dprc_set_label|dprc_assign|dpbp_create|dpmcp_create|dpcon_create|dpio_create|create_dpseci_in|create_dpsw_in|create_dpdmux_in|connect_switch_port|connect_demux_port|dprc_create)[(]|Primitive::(Create|SetLabel|SetPlugged|Connect)([^A-Za-z]|$)' \
    '' > "$tmp/flow-acts"

files crates/dpaa2-api/src crates/dpaa2-mc/src crates/dpaa2-hal/src crates/dpaa2-config/src \
    crates/dpaa2-tools/src crates/dpaa2-cli/src |
  scan root-lookups \
    '[.]root[(][)]|fn root[(]|answer root[(]' \
    '(^|[^a-z_])(root|board_root|ancestor): (DprcId|u32)' > "$tmp/root-lookups"

total=0
for detector in backend-acts flow-acts root-lookups; do
  cat "$tmp/$detector"
  count=$(wc -l < "$tmp/$detector")
  total=$((total + count))
  printf 'typed-verbs: %s %d hits (enforce=%s)\n' "$detector" "$count" "$enforce"
done

[ "$enforce" = 1 ] && [ "$total" -gt 0 ] && exit 1
exit 0
