#!/bin/sh
# test-root-constants.sh — self-test for root-constants.sh, runnable from the repo root.
#
# Builds a throwaway git repo and exercises each listed form, the skips (test
# modules, whole test-module files, tests/ trees, comments, dpaa2-verify), the
# allowlist rules and the report-only switch.
set -eu

checks=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

fail() { echo "SELFTEST FAIL: $1"; exit 1; }

# expected-exit label: runs the check into $tmp/out, enforcing unless enforce=0.
check() {
  rc=0
  ROOT_CONSTANTS_ENFORCE=${enforce-1} ROOT_CONSTANTS_ALLOW=${allow:-$tmp/none.allow} \
    sh "$checks/root-constants.sh" > "$tmp/out" 2>&1 || rc=$?
  [ "$rc" = "$1" ] || { cat "$tmp/out"; fail "$2 exited $rc, want $1"; }
}

source_file=crates/dpaa2-api/src/lib.rs
mkdir -p "$tmp/repo"
cd "$tmp/repo"
git init -q
mkdir -p crates/dpaa2-api/src crates/dpaa2-api/tests crates/dpaa2-verify/src
printf '# no rows\n' > "$tmp/none.allow"
printf 'fn f() -> u8 { 0 }\n' > "$source_file"

check 0 "clean tree"

# Each form is listed.
for text in 'DprcId::ROOT' 'CONNECT_ANCESTOR' 'DprcId::new(1)' '"dprc.1"'; do
  printf 'fn f() {\n    let _ = %s;\n}\n' "$text" > "$source_file"
  check 1 "$text"
  grep -qF "$source_file:2: " "$tmp/out" || fail "missed $text"
done
printf 'fn f() { let _ = DprcId::ROOTS; let _ = DprcId::new(10); let _ = "dprc.12"; }\n' > "$source_file"
check 0 "look-alikes"

# Skips: a test module, a whole test-module file, a tests/ tree, a comment, dpaa2-verify.
printf 'fn f() {}\n#[cfg(test)]\nmod tests {\n    fn g() { let _ = "{"; let _ = DprcId::ROOT; }\n}\n' > "$source_file"
check 0 "cfg(test) module"
printf '#[cfg(test)]\nmod fixtures;\n' > "$source_file"
printf 'fn g() { let _ = DprcId::ROOT; }\n' > crates/dpaa2-api/src/fixtures.rs
check 0 "test-module file"
rm crates/dpaa2-api/src/fixtures.rs
printf '// DprcId::ROOT\n/// [`CONNECT_ANCESTOR`]\nfn f() {}\n' > "$source_file"
printf 'fn g() { let _ = DprcId::ROOT; }\n' > crates/dpaa2-api/tests/it.rs
printf 'fn g() { let _ = DprcId::ROOT; }\n' > crates/dpaa2-verify/src/lib.rs
check 0 "comments, tests/ and dpaa2-verify"

# Allowlist: a row exempts its fragment; no reason fails; a stale row is a hit.
printf 'pub const ANCESTOR: DprcId = DprcId::ROOT;\n' > "$source_file"
printf '%s:pub const ANCESTOR\tfixture reason\n' "$source_file" > "$tmp/row.allow"
allow=$tmp/row.allow
check 0 "allowlisted line"
printf '%s:pub const ANCESTOR\t\n' "$source_file" > "$tmp/bare.allow"
allow=$tmp/bare.allow enforce=0
check 1 "row without a reason"
printf '%s:pub const ANCESTOR\tfixture reason\n%s:gone\tfixture reason\n' \
  "$source_file" "$source_file" > "$tmp/stale.allow"
allow=$tmp/stale.allow enforce=1
check 1 "stale row"
grep -q "stale allowlist row: $source_file:gone" "$tmp/out" || fail "stale row not named"

# Report-only by default: a dirty tree exits 0 and still prints the hit and the count.
unset enforce
ROOT_CONSTANTS_ALLOW=$tmp/none.allow sh "$checks/root-constants.sh" > "$tmp/out" ||
  fail "report-only failed"
grep -qF "$source_file:1: " "$tmp/out" || fail "report-only hid the hit"
grep -q '^root-constants: 1 hits, 0 allowlisted (enforce=0)$' "$tmp/out" || fail "count line"

echo "test-root-constants: all checks passed"
