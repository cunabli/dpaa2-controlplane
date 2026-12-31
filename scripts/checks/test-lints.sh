#!/bin/sh
# test-lints.sh — self-test for the source lints, runnable from the repo root.
#
# Builds a throwaway git repo and exercises the failure and pass paths of each
# lint. No framework: an assert helper and a nonzero exit on the first miss.
set -eu

checks=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

fail() { echo "SELFTEST FAIL: $1"; exit 1; }

cd "$tmp"
git init -q
git config user.email t@example.com
git config user.name test
mkdir -p crates/x/src

# --- anchored-refs -----------------------------------------------------------
printf '// design D6 rationale\n' > crates/x/src/a.rs
git add crates/x/src/a.rs
if sh "$checks/anchored-refs.sh" --staged >/dev/null; then
  fail "anchored-refs missed a bare D6"
fi
git reset -q

printf '// design D6 anchored to ADR-0016\n' > crates/x/src/a.rs
git add crates/x/src/a.rs
if ! sh "$checks/anchored-refs.sh" --staged >/dev/null; then
  fail "anchored-refs flagged an ADR-0016-anchored D6"
fi
git reset -q
rm crates/x/src/a.rs

# .sh: a bare D6 in a # comment fails; the shebang line is exempt.
printf '#!/bin/sh\n# design D6 rationale\n' > crates/x/src/t.sh
if sh "$checks/anchored-refs.sh" crates/x/src/t.sh >/dev/null; then
  fail "anchored-refs missed a bare D6 in a shell comment"
fi
rm crates/x/src/t.sh

# .md: every line is prose, so a bare "task 1.2" fails but an anchored ref passes.
mkdir -p docs
printf 'follow task 1.2 next\n' > docs/note.md
if sh "$checks/anchored-refs.sh" docs/note.md >/dev/null; then
  fail "anchored-refs missed a bare task 1.2 in markdown"
fi
printf 'see ADR-0016 D6 for the decision\n' > docs/note.md
if ! sh "$checks/anchored-refs.sh" docs/note.md >/dev/null; then
  fail "anchored-refs flagged an ADR-0016-anchored D6 in markdown"
fi
rm docs/note.md

# scripts/checks/ is the lint's own home: its fixtures must not lint themselves.
mkdir -p scripts/checks
printf 'bare D6 here\n' > scripts/checks/fixture.md
if ! sh "$checks/anchored-refs.sh" scripts/checks >/dev/null; then
  fail "anchored-refs linted a fixture under scripts/checks/"
fi
rm scripts/checks/fixture.md

# openspec/ is a definition site: a bare D-number there is anchored by its change.
mkdir -p openspec/changes/x
printf 'D6 defined here\n' > openspec/changes/x/design.md
if ! sh "$checks/anchored-refs.sh" openspec >/dev/null; then
  fail "anchored-refs linted a definition site under openspec/"
fi
rm -rf openspec

# --- comment-density ---------------------------------------------------------
# cd_case <pass|fail> <c.rs body> <message>: stage c.rs and run the staged lint.
cd_case() {
  printf '%b' "$2" > crates/x/src/c.rs
  git add crates/x/src/c.rs
  if sh "$checks/comment-density.sh" --staged >/dev/null; then got=pass; else got=fail; fi
  git reset -q
  [ "$got" = "$1" ] || fail "$3"
}
code4='fn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\n'
cd_case fail '// only a comment\n// and another\n' "comment-density passed a comment-only diff"
cd_case pass "$code4// one note\n" "comment-density failed a normal diff"
# grace: 1 comment over 8 code is under the 3-line floor, so it passes.
cd_case pass "$code4${code4}// one note\n" "comment-density failed 1 comment over 8 code (within the 3-line grace)"
# boundary: 4 comments over 10 code trips both >3 and >10%.
cd_case fail "$code4${code4}fn i() {}\nfn j() {}\n// one\n// two\n// three\n// four\n" "comment-density passed 4 comments over 10 code (>3 and >10%)"
# grace: 3 comments over 40 code stays at the 3-line floor, so it passes.
code40=$(i=0; while [ "$i" -lt 40 ]; do printf 'fn f%d() {}\\n' "$i"; i=$((i + 1)); done)
cd_case pass "$code40// one\n// two\n// three\n" "comment-density failed 3 comments over 40 code (at the 3-line floor)"
rm crates/x/src/c.rs

# --- string-slots ------------------------------------------------------------
# ss_case <pass|fail> <allowlist> <s.rs body> <message>; /dev/null is an empty
# allowlist (the real one names files absent here, so it would fail as stale).
ss_case() {
  printf '%b' "$3" > crates/x/src/s.rs
  if STRING_SLOTS_ALLOW="$2" sh "$checks/string-slots.sh" >/dev/null; then got=pass; else got=fail; fi
  [ "$got" = "$1" ] || fail "$4"
}
slot='struct S {\n    name: String,\n}\n'
printf 'crates/x/src/s.rs:name: String\n' > "$tmp/allow.txt"
ss_case fail /dev/null "$slot" "string-slots missed a bare name: String"
ss_case pass "$tmp/allow.txt" "$slot" "string-slots ignored its allowlist"
ss_case fail "$tmp/allow.txt" "$slot$slot" "string-slots let an allowlist entry cover two lines"
ss_case fail "$tmp/allow.txt" 'fn f() {}\n' "string-slots kept a stale allowlist entry"
printf '2x crates/x/src/s.rs:name: String\n' > "$tmp/allow.txt"
ss_case pass "$tmp/allow.txt" "$slot$slot" "string-slots ignored a 2x count prefix"
rm crates/x/src/s.rs

# --- label-lookups -----------------------------------------------------------
# ll_case <pass|fail> <allowlist> <l.rs body> <message>; /dev/null is an empty
# allowlist (the real one names files absent here, so it would fail as stale).
ll_case() {
  printf '%b' "$3" > crates/x/src/l.rs
  if LABEL_LOOKUPS_ALLOW="$2" sh "$checks/label-lookups.sh" >/dev/null; then got=pass; else got=fail; fi
  [ "$got" = "$1" ] || fail "$4"
}
scan='    rows.iter().find(|r| r.label == key);\n'
printf 'crates/x/src/l.rs:rows.iter().find(|r| r.label == key)\n' > "$tmp/allow.txt"
ll_case fail /dev/null "fn f() {\n$scan}\n" "label-lookups missed a find(label scan"
ll_case fail /dev/null 'fn f() {\n    rows.iter().rfind(|r| r.label == key);\n}\n' "label-lookups missed an rfind(label scan"
ll_case pass "$tmp/allow.txt" "fn f() {\n$scan}\n" "label-lookups ignored its allowlist"
ll_case fail "$tmp/allow.txt" "fn f() {\n$scan$scan}\n" "label-lookups let an allowlist entry cover two lines"
ll_case fail "$tmp/allow.txt" 'fn f() {}\n' "label-lookups kept a stale allowlist entry"
ll_case pass /dev/null "#[cfg(test)]\nmod tests {\n    fn f() {\n$scan    }\n}\n" "label-lookups flagged a test-module scan"
# A brace inside a test-module literal must not hold the skip open past it.
ll_case fail /dev/null "#[cfg(test)]\nmod tests {\n    let s = \"{\";\n}\n\nfn g() {\n$scan}\n" "label-lookups skipped production code after a test module"
rm crates/x/src/l.rs

# --- CHANGELOG guard ---------------------------------------------------------
# The guard lives inline in pre-commit-lints.sh; staging CHANGELOG.md must make
# that entry point fail with its cliff-owned message.
printf 'edited by hand\n' > CHANGELOG.md
git add CHANGELOG.md
if out=$("$checks/pre-commit-lints.sh" 2>&1); then
  fail "CHANGELOG guard passed a staged CHANGELOG.md edit"
fi
case "$out" in
  *cliff-owned*) ;;
  *) fail "CHANGELOG guard fired without its message" ;;
esac
git reset -q
rm CHANGELOG.md

# --- leak-scan ---------------------------------------------------------------
# leak_case <fail|pass> <path> <content> <message>: stage one added line and
# assert leak-scan either flags it (fail) or lets it through (pass).
leak_case() {
  mkdir -p "$(dirname "$2")"
  printf '%s\n' "$3" > "$2"
  git add "$2"
  if sh "$checks/leak-scan.sh" >/dev/null; then hit=0; else hit=1; fi
  git reset -q; rm "$2"
  { [ "$1" = fail ] && [ "$hit" = 0 ]; } && fail "$4"
  { [ "$1" = pass ] && [ "$hit" = 1 ]; } && fail "$4"
  return 0
}

leak_case fail crates/x/src/leak.rs '// mac 01:23:45:67:89:ab' "leak-scan missed a MAC address"
leak_case fail crates/x/src/leak.rs '// host 10.0.0.1' "leak-scan missed a real IPv4"
leak_case fail crates/x/src/leak.rs '# built for the ClearFog LX2160A' "leak-scan missed a brand name"
# RFC 5737/3849/7042 documentation addresses pass, as does plain text.
leak_case pass crates/x/src/leak.rs '// doc 192.0.2.1 and 2001:db8::1 are examples' "leak-scan flagged RFC docs"
leak_case pass crates/x/src/leak.rs '// mac 00:00:5e:00:53:01' "leak-scan flagged an RFC 7042 doc MAC"
leak_case pass crates/x/src/leak.rs '// mac 00-00-5E-00-53-FF' "leak-scan flagged an RFC 7042 doc MAC"
leak_case pass crates/x/src/leak.rs '// ordinary prose with nothing to leak' "leak-scan flagged plain text"
# The suite's own fixtures carry test IPs/MACs/brands; scripts/checks/ is skipped.
leak_case pass scripts/checks/fixture.sh '// 01:23:45:67:89:ab 10.0.0.1 clearfog' "leak-scan scanned a scripts/checks/ fixture"

# --- gate-coverage -----------------------------------------------------------
# An allowlisted script passes; a planted orphan, on neither floor nor allowlist, fails.
: > scripts/checks/quality-floor.sh
sh "$checks/gate-coverage.sh" >/dev/null || fail "gate-coverage flagged an allowlisted script"
: > scripts/checks/zz-orphan.sh
sh "$checks/gate-coverage.sh" >/dev/null && fail "gate-coverage missed an orphan check script"
rm scripts/checks/quality-floor.sh scripts/checks/zz-orphan.sh

# --- offload tripwire --------------------------------------------------------
# The hook resolves the repo from its own location, so exercise it with paths
# under the real repo (the files need not exist — the hook only inspects paths).
repo=$(sh "$checks/repo-root.sh")

out=$(printf '{"tool_input":{"file_path":"%s"}}' "$repo/crates/x/src/lib.rs" |
  sh "$checks/hook-offload-tripwire.sh" 2>&1) && rc=0 || rc=$?
[ "$rc" = 2 ] || fail "tripwire should exit 2 on a crates/*.rs edit"
case "$out" in
  *"offload tripwire"*) ;;
  *) fail "tripwire fired without its message" ;;
esac

if ! printf '{"tool_input":{"file_path":"%s"}}' "$repo/README.md" |
  sh "$checks/hook-offload-tripwire.sh" >/dev/null 2>&1; then
  fail "tripwire fired on a README.md edit"
fi

echo "SELFTEST PASS"
