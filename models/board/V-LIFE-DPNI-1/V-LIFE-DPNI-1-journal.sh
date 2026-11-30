#!/bin/sh
# suite: V-LIFE-DPNI-1-journal
# class: object-lifecycle-only  (mutates the board through the drive; the EXIT trap tears down)
# HAND-AUTHORED — not emitted by dpaa2-verify. Edit this file directly.
#
# The first journal-witness capture (trace-conformance, ADR-0025; trace-consolidation
# task 5.2, bead dpaa2-controlplane-4dy6.16). It drives the suite's frozen trace online
# through `dpaa2-verify drive --journal`, so the run's wire actuations are frozen as
# journal-witness.json for offline conformance triage. The southbound stays on its ledger
# default. `--promoted` skips per-step confirmation: dpni survived the full V-LIFE-DPNI-1
# batch suite (mc-portal-backend task 7.3). The drive still asks on a divergence.
# The witness's frames come from the backend's own capture source; no tap runs here.
#
# Teardown: the online drive does not tear its objects down (driver.rs Decision::Abort
# leaves it to the operator; only livediff calls teardown::walk). The EXIT trap does it in
# the generated suite's order, reading the created ids from the transcript's "created" field.
#
# OPERATOR, READ FIRST:
#   - Run as root (docs/baseline/mc-ioctl-policy.md).
#   - Usage: V-LIFE-DPNI-1-journal.sh <results-dir>. The results dir must hold no transcript.
#   - Copy the suite directory with models/board/harness-lib.sh one level above it.
#   - Run from the repo root on the board, where the current HEAD was just built:
#     ./target/release/dpaa2-verify is used unless the DPAA2_VERIFY override names another.
#   - After the run, check `restool dprc show dprc.1` lists no object this run created.
#   - Board validation is pending this sitting: the script was checked offline only
#     (sh -n, shellcheck).
#   - Afterwards, back in the repo, triage the witness offline:
#       dpaa2-verify conformance --witness <results>/journal-witness.json \
#         --trace models/board/V-LIFE-DPNI-1/vlife_dpni1.itf.json \
#         --name <chosen at triage> --out <results>/triage
set -eu
RESULTS="${1:?usage: $0 <results-dir>}"
case "$RESULTS" in /*) ;; *) RESULTS="$PWD/$RESULTS" ;; esac
mkdir -p "$RESULTS"
SUITE="$(dirname "$0")"
TRACE="$SUITE/vlife_dpni1.itf.json"
TRANSCRIPT="$RESULTS/transcript.jsonl"

# --- harness library (bead dpaa2-controlplane-bhd) ---
# shellcheck disable=SC2034 # KMSG is read by the sourced library
KMSG="dpaa2-verify V-LIFE-DPNI-1-journal pid $$"
LIB="$SUITE/../harness-lib.sh"
[ -r "$LIB" ] || { echo "refusing: harness library missing: $LIB (copy models/board/harness-lib.sh with the suite)" >&2; exit 1; }
# shellcheck source=../harness-lib.sh
. "$LIB"

# --- preconditions: root, binary, trace, reference pair (ADR-0003 §2) ---
[ "$(id -u)" = 0 ] || { echo "refusing: run as root" >&2; exit 1; }
DPAA2_VERIFY="${DPAA2_VERIFY:-./target/release/dpaa2-verify}"
[ -x "$DPAA2_VERIFY" ] || { echo "refusing: dpaa2-verify not executable at $DPAA2_VERIFY (run from the repo root after a release build, or set DPAA2_VERIFY)" >&2; exit 1; }
command -v restool >/dev/null 2>&1 || { echo "refusing: restool not found" >&2; exit 1; }
[ -r "$TRACE" ] || { echo "refusing: trace missing: $TRACE" >&2; exit 1; }
# The drive appends; a stale transcript would mix another run's created ids into teardown.
[ ! -e "$TRANSCRIPT" ] || { echo "refusing: $TRANSCRIPT already exists; use a fresh results dir" >&2; exit 1; }
mc="$(restool -m 2>/dev/null || true)"
case "$mc" in *10.39.0*) ;; *) echo "refusing: MC firmware is not 10.39.0: $mc" >&2; exit 1 ;; esac
kernel="$(uname -r)"
case "$kernel" in 6.6.52*) ;; *) echo "refusing: kernel is not 6.6.52: $kernel" >&2; exit 1 ;; esac
echo "git rev: $(git -C "$SUITE" rev-parse HEAD 2>/dev/null || echo unknown)" > "$RESULTS/git-rev.txt"

# --- unconditional teardown (ADR-0003 §6) ---
# created FAM: the last board name the transcript bound for that family, or empty.
created() { grep -o "\"created\":\"$1\\.[0-9]*\"" "$TRANSCRIPT" 2>/dev/null | tail -n 1 | cut -d'"' -f4; }
# save_dmesg overwrites the drive's own dmesg.txt with this wider window (teardown included).
teardown() {
  teardown_obj dpni "$(created dpni)" "dprc.1" 1 -
  teardown_obj dpcon "$(created dpcon)" "dprc.1" 1 -
  teardown_obj dpbp "$(created dpbp)" "dprc.1" 1 -
  teardown_obj dpmcp "$(created dpmcp)" "dprc.1" 1 -
  save_dmesg
}
trap teardown EXIT

# --- the journaled drive ---
# set -e would kill the pipeline's subshell on a failed drive; the exit code is kept instead.
{ drc=0; "$DPAA2_VERIFY" drive --trace "$TRACE" --class lifecycle --promoted \
    --transcript "$TRANSCRIPT" --journal "$RESULTS/journal-witness.json" || drc=$?
  echo "$drc" > "$RESULTS/drive-exit.txt"; } 2>&1 | tee "$RESULTS/drive.log"
rc="$(cat "$RESULTS/drive-exit.txt")"
echo "suite V-LIFE-DPNI-1-journal complete (drive exit $rc)"
exit "$rc"
