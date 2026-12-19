#!/bin/sh
# test-process-refs.sh — self-test for process-refs.sh, runnable from the repo root.
#
# Builds a throwaway git repo and exercises each banned class in both lanes,
# the skips (test modules, comments, the insta header) and the allowlist rules.
set -eu

checks=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

fail() { echo "SELFTEST FAIL: $1"; exit 1; }

# lane expected-exit [label] [file]: runs one enforcing lane into $tmp/out.
check() {
  rc=0
  PROCESS_REFS_ENFORCE=${enforce-1} PROCESS_REFS_ALLOW=${allow:-$tmp/none.allow} \
    sh "$checks/process-refs.sh" "$1" ${4:+"$4"} > "$tmp/out" 2>&1 || rc=$?
  [ "$rc" = "$2" ] || { cat "$tmp/out"; fail "${3:-$1} exited $rc, want $2"; }
}

source_file=crates/x/src/lib.rs
snapshot=crates/dpaa2-cli/tests/cli/snapshots/x.snap
mkdir -p "$tmp/repo"
cd "$tmp/repo"
git init -q
mkdir -p crates/x/src crates/dpaa2-cli/tests/cli/snapshots openspec/changes/archive/2026-01-01-demo-change
printf '# no rows\n' > "$tmp/none.allow"
printf 'fn f() -> u8 { 0 }\n' > "$source_file"
printf -- '---\nsource: x\n---\nclean output\n' > "$snapshot"
git add -A

check literals 0 "clean literals"
check snapshots 0 "clean snapshots"
printf 'clean help\n' > "$tmp/help.txt"
check text 0 "clean text" "$tmp/help.txt"

# Each class is caught by each lane.
for fixture in 'decision-record:see ADR-0017' 'design-decision:per D7 rule' \
               'task-number:after task 1.2' 'tracker-id:bead dpaa2-controlplane-zkxr.2' \
               'change-name:from demo-change here' 'board-suite:verified V-FLIP-DPNI-1' \
               'register-row:holds DPMAC-I3'; do
  class=${fixture%%:*} text=${fixture#*:}
  printf 'fn f() -> &'\''static str { "%s" }\n' "$text" > "$source_file"
  check literals 1 "literals $class"
  grep -q "^$source_file:1: $class: " "$tmp/out" || fail "literals missed $class"
  printf -- '---\nsource: x\n---\n%s\n' "$text" > "$snapshot"
  git add -A
  check snapshots 1 "snapshots $class"
  grep -q "^$snapshot:4: $class: " "$tmp/out" || fail "snapshots missed $class"
  printf 'clean help\n%s\n' "$text" > "$tmp/help.txt"
  check text 1 "text $class" "$tmp/help.txt"
  grep -q "^$tmp/help.txt:2: $class: " "$tmp/out" || fail "text missed $class"
  printf 'fn f() -> u8 { 0 }\n' > "$source_file"
  printf -- '---\nsource: x\n---\nclean output\n' > "$snapshot"
done

# Skips: a test module literal, a comment, a multi-line literal's close, the insta header.
printf 'fn f() {}\n#[cfg(test)]\nmod tests {\n    fn g() { let _ = "ADR-0017 {"; }\n}\n' > "$source_file"
check literals 0 "cfg(test) module"
printf '// "ADR-0017" design D3\n/// task 1.2\nfn f() -> u8 { 0 } // V-DPSW-2\n' > "$source_file"
check literals 0 "comments"
printf 'fn f() -> &'\''static str {\n    r#"line one\nsee ADR-0017"#\n}\n' > "$source_file"
check literals 1 "raw multi-line literal"
grep -q "^$source_file:3: " "$tmp/out" || fail "raw multi-line literal hit on the wrong line"
printf -- '---\nsource: ADR-0017 task 1.2\nexpression: D3\n---\nclean output\n' > "$snapshot"
git add -A
check snapshots 0 "insta header"

# Allowlist: a row exempts its path; no reason fails; a stale row fails.
printf 'fn f() -> &'\''static str { "ADR-0017" }\n' > "$source_file"
printf 'crates/x/\tfixture reason\n' > "$tmp/row.allow"
allow=$tmp/row.allow
check literals 0 "allowlisted path"
printf 'crates/x/\t\n' > "$tmp/bare.allow"
allow=$tmp/bare.allow enforce=0
check literals 1 "row without a reason"
printf 'crates/x/\tfixture reason\ncrates/gone/\tfixture reason\n' > "$tmp/stale.allow"
allow=$tmp/stale.allow enforce=1
check literals 1 "stale row"
grep -q 'stale allowlist row: crates/gone/' "$tmp/out" || fail "stale row not named"

# A fragment row exempts only the lines of its file that hold the fragment.
printf 'fn f() -> &'\''static str { "ADR-0017" }\nfn g() -> &'\''static str { "keep: ADR-0018" }\n' > "$source_file"
printf '%s:keep:\tfixture reason\n' "$source_file" > "$tmp/fragment.allow"
allow=$tmp/fragment.allow
check literals 1 "fragment row"
grep -q "^$source_file:1: " "$tmp/out" || fail "fragment row hid a line without the fragment"
! grep -q "^$source_file:2: " "$tmp/out" || fail "fragment row kept a line with the fragment"
printf '%s:gone:\tfixture reason\n' "$source_file" > "$tmp/fragment-stale.allow"
allow=$tmp/fragment-stale.allow
check literals 1 "stale fragment row"
grep -q "stale allowlist row: $source_file:gone:" "$tmp/out" || fail "stale fragment row not named"
printf '%s:keep:\t\n' "$source_file" > "$tmp/fragment-bare.allow"
allow=$tmp/fragment-bare.allow enforce=0
check literals 1 "fragment row without a reason"
printf 'fn f() -> &'\''static str { "ADR-0017" }\n' > "$source_file"
enforce=1

# Text mode ignores the allowlist and the report-only switch.
printf '%s/\tfixture reason\n' "$tmp" > "$tmp/text.allow"
allow=$tmp/text.allow enforce=0
check text 1 "text under allowlist and report-only" "$tmp/help.txt"

# Enforcing by default; report-only exits 0 on a dirty tree and still prints the hit.
allow='' enforce=''
check literals 1 "default enforces"
enforce=0
check literals 0 "report-only"
grep -q "^$source_file:1: decision-record: " "$tmp/out" || fail "report-only hid the hit"

echo "test-process-refs: all checks passed"
