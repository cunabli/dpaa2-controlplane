#!/bin/sh
# env-reads.sh — the dpaa2ctl binary reads its environment in main.rs alone.
#
# main.rs is the one environment read point (nested-cli design D2; R23): it
# hands what it read to the run, so tests inject it and no test-only switch
# hides in a library. This fails on env::var, env::vars or env::var_os in the
# non-test source of every workspace crate the binary links (cargo tree,
# normal edges), outside crates/dpaa2-cli/src/main.rs. Test modules
# (#[cfg(test)] mod ... { ... }), comments and one-line string literals are
# skipped; the brace count is naive, so a brace in a multi-line literal inside
# a test module can end the skip early (a false hit, never a miss).
# Residual: a read through `use std::env::var;` and a bare var(...) call, and
# a read a dependency makes inside its own code.
# Self-test: a planted read in a scratch file must fail the scan before the
# tree is scanned, so a broken pattern cannot pass silently.
set -eu

here=$(dirname "$0")
root=$(sh "$here/repo-root.sh")

# scan FILE...: prints file:line:text for each read outside a test module.
scan() {
  awk '
    FNR == 1 { skip = 0; pend = 0 }
    {
      line = $0
      gsub(/"([^"\\]|\\.)*"/, "\"\"", line)
      sub(/\/\/.*/, "", line)
    }
    pend && line ~ /^[[:space:]]*(pub[^ ]* )?mod [a-z_]+[[:space:]]*\{/ { skip = 1; depth = 0 }
    { pend = 0 }
    line ~ /^[[:space:]]*#\[cfg\(test\)\]/ { pend = 1 }
    skip {
      depth += gsub(/\{/, "{", line) - gsub(/\}/, "}", line)
      if (depth <= 0) skip = 0
      next
    }
    line ~ /env::var(s|_os)?[[:space:]]*\(/ { print FILENAME ":" FNR ":" $0 }
  ' "$@"
}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

cat >"$tmp/planted.rs" <<'EOF'
// std::env::var("IN_A_COMMENT")
fn planted() -> Option<String> { std::env::var("PLANTED").ok() }
#[cfg(test)]
mod tests {
    fn read() { let _ = std::env::var_os("IN_A_TEST"); }
}
EOF
hits=$(scan "$tmp/planted.rs")
case $hits in
  *":2:"*"PLANTED"*) ;;
  *)
    echo "FAIL: env-reads: self-test: the planted read was not found"
    exit 1
    ;;
esac
[ "$(echo "$hits" | wc -l)" -eq 1 ] || {
  echo "$hits"
  echo "FAIL: env-reads: self-test: a comment or a test module was flagged"
  exit 1
}

cd "$root"
cargo tree -q -p dpaa2-cli -e normal --prefix none --format '{p}' >"$tmp/tree"
sed -n 's|^[^(]*(\([^)]*\)).*|\1|p' "$tmp/tree" | sort -u >"$tmp/crates"
grep -q "/crates/dpaa2-cli$" "$tmp/crates" || {
  echo "FAIL: env-reads: cargo tree did not list dpaa2-cli"
  exit 1
}

: >"$tmp/files"
while read -r crate; do
  case $crate in "$root"/crates/*) ;; *) continue ;; esac
  find "$crate/src" -name '*.rs' ! -path "$root/crates/dpaa2-cli/src/main.rs" >>"$tmp/files"
done <"$tmp/crates"

found=$(sort "$tmp/files" | while read -r f; do scan "$f"; done)
if [ -n "$found" ]; then
  echo "$found" | sed "s|^$root/||"
  echo "FAIL: env-reads: an environment read outside crates/dpaa2-cli/src/main.rs"
  exit 1
fi
echo "PASS: env-reads ($(wc -l <"$tmp/files") files)"
