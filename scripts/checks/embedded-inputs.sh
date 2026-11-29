#!/bin/sh
# embedded-inputs.sh — refuse an untracked include_str!/include_bytes! target.
#
# Every file a crate embeds at compile time must be tracked by git, so a fresh
# clone compiles every test the sealed tree compiled (portal-evidence-hardening
# design D5). This lane is a plain text-and-index comparison, not a cargo test:
# it catches the class before any compile.
#
# Scope is tracked crate sources only, so a scratch file cannot fail the lane.
# A target resolves against the including file's own directory, as rustc does.
# Only string-literal targets are checked; a macro-built path such as
# concat!(env!("CARGO_MANIFEST_DIR"), ...) cannot be resolved as text, so it is
# skipped rather than guessed (none exists in the tree today).
# Runs against the repository holding the current working directory.
set -eu

cd "$(git rev-parse --show-toplevel)"

bad=0
for src in $(git ls-files -- 'crates/*.rs'); do
  dir=$(dirname "$src")
  # Join lines first: a call may break after include_str!( onto the next line.
  for target in $(tr '\n' ' ' <"$src" |
    grep -oE 'include_(str|bytes)![[:space:]]*\([[:space:]]*"[^"]*"' |
    sed -E 's/.*"([^"]*)"$/\1/'); do
    # git normalizes the ../ segments; a missing or untracked file fails here.
    if ! git ls-files --error-unmatch -- "$dir/$target" >/dev/null 2>&1; then
      echo "untracked: $src embeds $target"
      bad=1
    fi
  done
done

[ "$bad" -eq 0 ] || {
  echo "FAIL: embedded-inputs: an include_str!/include_bytes! target is not tracked by git"
  exit 1
}
echo "PASS: embedded-inputs"
