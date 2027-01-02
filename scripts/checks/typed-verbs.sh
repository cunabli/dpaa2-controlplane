#!/bin/sh
# typed-verbs.sh — counts what change typed-orchestration removes, one detector per outcome.
#
#   O1 backend-acts: a backend that changes the board twice in one method. It lists
#      the composite create helpers and the in-method label and plug calls in the
#      non-test code of dpaa2-mc and the fake board.
#   O3 flow-acts: a create, label, plug or connect a pass or a mutation issues
#      itself instead of asking the run for it: the McControl calls and the wire
#      primitives of those acts in dpaa2-tools. A call on the run (`run.name(`,
#      also split before its `.`) is asked through the run, and the run's own file
#      is where the run issues them; a primitive in a match pattern issues nothing.
#   O4 root-lookups: the root asked of anything but the run (`.root()` on another
#      receiver, `fn root(`, the `answer` row of the verbs! table) and a function
#      that takes a bare root or ancestor container beside a backend or a run, in
#      the non-test code of every crate but dpaa2-verify. The run's own file holds
#      the one root and its constructor; a backend's constructor and the contract's
#      own methods take the root by design. None of them is listed.
#
# Test modules (#[cfg(test)] mod … { … } and whole test-module files), tests/
# trees and comment-only lines are skipped, as root-constants.sh skips them.
# Residual: a text scan; a board change made through a helper it does not name,
# and a multi-line call split before its `(`, escape it.
# Prints `detector: file:line: text` per hit and one count line per detector.
# Enforcing: it fails when a count is not zero; TYPED_VERBS_ENFORCE=0 only reports.
set -eu

enforce=${TYPED_VERBS_ENFORCE:-1}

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
# scan <detector> <regex> <signature-regex> [<erase-regex>]: prints each non-test,
# non-comment line of the files on stdin that matches <regex> once the text
# <erase-regex> matches is taken out of it, and the first line of each function
# signature that matches <signature-regex> and also takes a backend or a run. A line
# that opens with `.` continues the call on the line before it. An empty regex
# matches nothing.
scan() {
  while read -r f; do
    awk -v F="$f" -v D="$1" -v RE="$2" -v SIG="$3" -v ERASE="${4:-}" '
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
      # Takes out of `line` each match of `re` that starts a word, so `run.` never
      # matches inside `self.run.` or `acting_run.`.
      function erase(line, re,   out, before) {
        out = ""
        while (match(line, re)) {
          before = RSTART > 1 ? substr(line, RSTART - 1, 1) : ""
          out = out substr(line, 1, before ~ /[A-Za-z0-9_.]/ ? RSTART + RLENGTH - 1 : RSTART - 1)
          line = substr(line, RSTART + RLENGTH)
        }
        return out line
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
      {
        own = $0; sub(/^[[:space:]]+/, "", own)
        text = ($0 ~ /^[[:space:]]*[.]/) ? last own : own
        last = text
        if (ERASE != "") { text = erase(text, ERASE); own = erase(own, ERASE) }
      }
      RE != "" && text ~ RE && own ~ RE { print D ": " F ":" NR ": " $0 }
      !sig && /(^|[^a-z_])fn [a-z_0-9]+/ { sig = 1; head = F ":" NR ": " $0; buf = "" }
      sig { buf = buf " " $0 }
      sig && /[{;][[:space:]]*$/ {
        sig = 0
        if (SIG != "" && buf ~ SIG && buf ~ /(mc|run|acting): |backend: &|McControl|Acting|(^|[^A-Za-z])Run</)
          print D ": " head
      }
    ' "$f"
  done
}

files crates/dpaa2-mc/src crates/dpaa2-api/src/contract/fake.rs |
  scan backend-acts \
    'composed_create[(]|create_and_plug[(]|pool_create[(]|stamp_label[(]|assign_plugged[(]|After::' \
    '' > "$tmp/backend-acts"

# The run is the one issuer: its own file, a call on it, and a primitive matched in a
# pattern are not a flow's own act.
the_run=crates/dpaa2-tools/src/orchestration/run.rs

files crates/dpaa2-tools/src | grep -vxF "$the_run" |
  scan flow-acts \
    '[.](create_dpni|create_dpni_in|connect|dprc_connect|set_label|dprc_set_label|dprc_assign|dpbp_create|dpmcp_create|dpcon_create|dpio_create|create_dpseci_in|create_dpsw_in|create_dpdmux_in|connect_switch_port|connect_demux_port|dprc_create)[(]|Primitive::(Create|SetLabel|SetPlugged|Connect)([^A-Za-z]|$)' \
    '' \
    'run[.][a-z_]+[(]|Primitive::[A-Za-z]+[^=;]*=>' > "$tmp/flow-acts"

files crates/dpaa2-api/src crates/dpaa2-mc/src crates/dpaa2-hal/src crates/dpaa2-config/src \
    crates/dpaa2-tools/src crates/dpaa2-cli/src | grep -vxF "$the_run" |
  scan root-lookups \
    '[.]root[(][)]|fn root[(]|answer root[(]' \
    '(^|[^a-z_])(root|board_root|ancestor): (DprcId|u32)' \
    'run[.]root[(][)]' > "$tmp/root-lookups"

total=0
for detector in backend-acts flow-acts root-lookups; do
  cat "$tmp/$detector"
  count=$(wc -l < "$tmp/$detector")
  total=$((total + count))
  printf 'typed-verbs: %s %d hits (enforce=%s)\n' "$detector" "$count" "$enforce"
done

[ "$enforce" = 1 ] && [ "$total" -gt 0 ] && exit 1
exit 0
