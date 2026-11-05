#!/bin/sh
# witness-mutations.sh — each matcher witness fails when the code it pins is stubbed.
#
# The epic review checked by hand that the labelFungibleRung and rename-bound
# witnesses are not vacuous (bead dpaa2-controlplane-a9a). This mechanizes it:
# per mutation, patch one line, run the named witness, require that witness to
# fail as a test (not a build error), restore. A trap restores the patched file
# on every exit path, so an abort never leaves the tree dirty. Quint and cargo
# runs make it slow, so it stays off the floor (gate-coverage.sh allowlist) and
# runs at review re-verdicts (bead dbl).
set -eu

root=$(git rev-parse --show-toplevel)
cd "$root"

bak=$(mktemp)
log=$(mktemp)
cur=""
restore() {
  [ -n "$cur" ] && cp "$bak" "$cur"
  cur=""
}
trap 'restore; rm -f "$bak" "$log"' EXIT
trap 'exit 1' INT TERM HUP

rc=0

# mutate <file> <sed-expr> <signal> <witness command...>
# Applies the sed expression, which must change the file, then runs the
# witness; the mutation is caught when the witness exits non-zero AND its
# output carries the signal line naming the failed witness.
mutate() {
  file=$1 expr=$2 signal=$3
  shift 3
  cp "$file" "$bak"
  cur=$file
  sed -i "$expr" "$file"
  if cmp -s "$file" "$bak"; then
    echo "FAIL: mutation did not apply to $file: $expr"
    restore
    rc=1
    return
  fi
  if "$@" >"$log" 2>&1; then
    echo "FAIL: $* passed under the mutation of $file"
    rc=1
  elif grep -qF "$signal" "$log"; then
    echo "caught: $* ($signal)"
  else
    echo "FAIL: $* failed without '$signal' (a build error?):"
    tail -n 20 "$log"
    rc=1
  fi
  restore
}

qnt=models/intent/match.qnt
rs=crates/dpaa2-api/src/plan/matcher.rs

# (a) labelFungibleRung's body stubbed to acc0 (match.qnt).
mutate "$qnt" \
  's/^    leftoverAll(compiled, acc0)\.fold(acc0, (acc, c) => bindMin(acc, c, labelRows(board, acc, c)))$/    acc0/' \
  "Test labelFungibleRungTest returned false" \
  pnpm exec quint test "$qnt" --main=intent_match --match labelFungibleRungTest

# (b) match_board's label_fungible_rung call commented out (matcher.rs).
mutate "$rs" \
  's|^    label_fungible_rung(board, compiled, &mut acc);$|    // label_fungible_rung(board, compiled, \&mut acc);|' \
  "label_fungible_rung_binds_min_handle ... FAILED" \
  cargo test -p dpaa2-api label_fungible_rung_binds_min_handle

# (c) renameBoundTest expects the surplus handle 2, not the least handle 1.
mutate "$qnt" \
  's/^\(      plan\.renamed == Set({ compiled: compiledObj(Dpsw, "new", Set(), 0, "old"), id: \)1 }),$/\12 }),/' \
  "Test renameBoundTest returned false" \
  pnpm exec quint test "$qnt" --main=intent_match --match renameBoundTest

[ "$rc" -eq 0 ] && echo "PASS: every witness failed under its mutation"
exit "$rc"
