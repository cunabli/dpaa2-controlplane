#!/bin/bash
# suite: V-FLIP-DPMAC-1-recreate-probe
# class: mutating  (one boot dpmac destroyed and recreated in place; the script restores it)
# HAND-AUTHORED — not emitted by dpaa2-verify. Edit this file directly.
#
# The step-1 disambiguation probe of models/board/V-FLIP-DPMAC-1/RUNBOOK.md (bead
# dpaa2-controlplane-lah.26 rulings). It takes one lifecycle-only boot dpmac out of its
# standalone driver, destroys it, recreates it under the same mac id, probes a mac id the
# DPC does not define, then plugs and re-binds the dpmac and diffs the root container
# against the pre-state. One tap bracket covers every step:
#   capture-probe-recreate.mc (+ .err)
# Every restool line, with its stdout and stderr, lands in probe.log.
#
# The questions the log answers:
#   (a) MC recreate within the DPC: is "the set of dpmacs is constant at runtime"
#       (DPMAC-I1) a runtime constraint the MC enforces, or only the DPC's configuration?
#       Step 4's create answers it.
#   (b) Created id == mac id: the board has never shown that `dpmac create --mac-id=N`
#       names dpmac.N, the fact the typed teardown's rebuild law checks. Step 4's
#       printed name answers it.
#   (c) The destroy holder: once step 2 has unbound the standalone driver, does the MC
#       still refuse the destroy (an MC-side holder), or was restool's client-side
#       in_use guard the only holder? Step 3 answers it.
#   (d) The DPC boundary: the refusal shape for a mac id no DPC entry backs. Step 5's
#       stderr answers it.
# The banked capture also holds the first dpmac create and destroy frames the corpus has;
# banked at the sitting, it retires the ("dpmac", "create") and ("dpmac", "destroy")
# entries of UNCOVERED in crates/dpaa2-verify/tests/capture_corpus.rs.
#
# Why the tap program is inlined here rather than sourced: as for
# models/board/V-FLIP-DPIO-1/V-FLIP-DPIO-1-vum.sh, whose program this is verbatim (the v1
# `comm == "restool"` predicate banks restool's own frames, the wanted scope).
#
# OPERATOR, READ FIRST:
#   - Run as root (docs/baseline/mc-ioctl-policy.md).
#   - Usage: V-FLIP-DPMAC-1-recreate-probe.sh <results-dir>. MAC_ID overrides the dpmac
#     (default 5); BPFTRACE overrides the bpftrace binary.
#   - Copy the suite directory with models/board/harness-lib.sh one level above it.
#   - On any stop, the log's last lines name the restore commands still to run by hand.
#   - Board validation is pending this sitting: the script was checked offline only
#     (bash -n, shellcheck).
set -euo pipefail
RESULTS="${1:?usage: $0 <results-dir>}"
case "$RESULTS" in /*) ;; *) RESULTS="$PWD/$RESULTS" ;; esac
mkdir -p "$RESULTS"
LOG="$RESULTS/probe.log"
: > "$LOG"
MAC_ID="${MAC_ID:-5}"

# --- the envelope, by hand (ADR-0003 §4): the Rust envelope is not in this path ---
case "$MAC_ID" in
  ''|*[!0-9]*) echo "refusing: MAC_ID must be a number, got '$MAC_ID'" >&2; exit 1 ;;
esac
case "$MAC_ID" in
  3|17) echo "refusing: mac id $MAC_ID is total-deny (ADR-0003 §4)" >&2; exit 1 ;;
  7|9) echo "refusing: mac id $MAC_ID is the wired pair, not lifecycle class (ADR-0003 §4)" >&2; exit 1 ;;
esac
MAC="dpmac.$MAC_ID"
DEV="/sys/bus/fsl-mc/devices/$MAC"
DRV="/sys/bus/fsl-mc/drivers/fsl_dpaa2_mac"

# --- harness library (bead dpaa2-controlplane-bhd) ---
# shellcheck disable=SC2034 # KMSG is read by the sourced library
KMSG="dpaa2-verify V-FLIP-DPMAC-1-recreate-probe pid $$"
LIB="$(dirname "$0")/../harness-lib.sh"
[ -r "$LIB" ] || { echo "refusing: harness library missing: $LIB (copy models/board/harness-lib.sh with the suite)" >&2; exit 1; }
# shellcheck source=../harness-lib.sh
. "$LIB"

# --- preconditions: root, tools, reference pair (ADR-0003 §2) ---
[ "$(id -u)" = 0 ] || { echo "refusing: run as root" >&2; exit 1; }
command -v restool >/dev/null 2>&1 || { echo "refusing: restool not found" >&2; exit 1; }
BPFTRACE="${BPFTRACE:-bpftrace}"
command -v "$BPFTRACE" >/dev/null 2>&1 || { echo "refusing: bpftrace ($BPFTRACE) not found (dpsw-typestate design D7)" >&2; exit 1; }
mc="$(restool -m 2>/dev/null || true)"
case "$mc" in *10.39.0*) ;; *) echo "refusing: MC firmware is not 10.39.0: $mc" >&2; exit 1 ;; esac
kernel="$(uname -r)"
case "$kernel" in 6.6.52*) ;; *) echo "refusing: kernel is not 6.6.52: $kernel" >&2; exit 1 ;; esac
restool dprc show dprc.1 >/dev/null 2>&1 || { echo "refusing: root container dprc.1 not readable" >&2; exit 1; }
echo "git rev: $(git -C "$(dirname "$0")" rev-parse HEAD 2>/dev/null || echo unknown)" > "$RESULTS/git-rev.txt"

# --- passive ioctl-payload capture tap (dpsw-typestate design D7; ADR-0004 §6/§8) ---
# Verbatim from models/board/V-FLIP-DPIO-1/V-FLIP-DPIO-1-vum.sh, so every corpus shares
# one decoder. bpftrace's %r prints a printable byte (0x20..0x7e, the backslash included)
# raw and any other byte as \xNN.
CAP_CMD="0xc04052e0"
CAP_PROG='tracepoint:syscalls:sys_enter_ioctl /comm == "restool" && args->cmd == '"$CAP_CMD"'/ { @p[tid] = args->arg; printf("CMD fd=%d %r\n", args->fd, buf(args->arg, 64)); } tracepoint:syscalls:sys_exit_ioctl /@p[tid] != 0/ { printf("RSP ret=%d %r\n", args->ret, buf(@p[tid], 64)); delete(@p[tid]); }'
CAP_PID=""
CAP_FILE=""
cap_wait_attach() { i=0; while [ "$i" -lt 10 ]; do grep -q Attaching "$@" 2>/dev/null && return 0; sleep 1; i=$((i+1)); done; return 1; }
cap_start() {
  CAP_FILE="$RESULTS/capture-$1.mc"
  "$BPFTRACE" -e "$CAP_PROG" > "$CAP_FILE" 2>"$RESULTS/capture-$1.err" &
  CAP_PID=$!
  cap_wait_attach "$CAP_FILE" "$RESULTS/capture-$1.err" || { kill "$CAP_PID" 2>/dev/null || true; CAP_PID=""; echo "refusing: capture recorder did not attach for $1 (dpsw-typestate design D7)" >&2; return 1; }
}
cap_stop() {
  [ -n "$CAP_PID" ] || return 0
  nc=0; nr=0
  i=0; while [ "$i" -lt 5 ]; do nc=$(grep -c '^CMD ' "$CAP_FILE" || true); nr=$(grep -c '^RSP ' "$CAP_FILE" || true); [ "$nc" = "$nr" ] && break; sleep 1; i=$((i+1)); done
  [ "$nc" = "$nr" ] || echo "RECORD: capture $CAP_FILE unpaired after 5s drain (CMD=$nc RSP=$nr)" >&2
  kill -INT "$CAP_PID" 2>/dev/null || true; wait "$CAP_PID" 2>/dev/null || true; CAP_PID=""
}

# --- logging and the restore ledger ---
# say: one line to the console and the log.
say() { echo "$*" | tee -a "$LOG"; }
# lr cmd...: log the command, run it, log its stdout and stderr verbatim and its exit
# code; stdout stays in $RESULTS/.out for the caller. Returns the command's exit code.
lr() {
  say "+ $*"
  rc=0
  "$@" > "$RESULTS/.out" 2> "$RESULTS/.err" || rc=$?
  sed 's/^/  stdout: /' "$RESULTS/.out" | tee -a "$LOG"
  sed 's/^/  stderr: /' "$RESULTS/.err" | tee -a "$LOG"
  say "  exit: $rc"
  return "$rc"
}
# PENDING holds the restore commands still owed, in order; each step that completes a
# restore drops its line. The EXIT trap prints whatever is left.
PENDING=()
owe() { PENDING=("$@"); }
finish() {
  rc=$?
  cap_stop
  save_dmesg
  if [ "${#PENDING[@]}" -gt 0 ]; then
    say "RESTORE BY HAND — the probe stopped before restoring $MAC; run, in order:"
    for c in "${PENDING[@]}"; do say "  $c"; done
  fi
  exit "$rc"
}
trap finish EXIT
# stop why...: a step could not go on; the trap names what is left to restore.
stop() { say "STOP: $*"; exit 1; }
# plugged_state show-file: the dpmac's plugged-state column in a `dprc show` listing.
plugged_state() { awk -v o="$MAC" '$1 == o { print $NF }' "$1"; }

cap_start probe-recreate

# 1. Pre-state: the baseline the verdict diffs against, and the driver link, recorded
#    (reference-environment.md: 8 of 9 dpmacs boot on fsl_dpaa2_mac).
lr restool dprc show dprc.1 || stop "the root listing did not read"
cp "$RESULTS/.out" "$RESULTS/pre-dprc-show.txt"
grep -qE "^${MAC}[[:space:]]" "$RESULTS/pre-dprc-show.txt" || stop "$MAC is not listed in dprc.1"
pre_driver="$(readlink "$DEV/driver" 2>/dev/null || true)"
echo "$pre_driver" > "$RESULTS/pre-driver.txt"
say "pre-state driver link: ${pre_driver:-<none>}"
[ -n "$pre_driver" ] || say "FINDING: $MAC boots driverless, unlike the reference environment"

# 2. Unbind the standalone driver, then confirm the link is gone.
if [ -n "$pre_driver" ]; then
  say "+ echo $MAC > $DRV/unbind"
  echo "$MAC" > "$DRV/unbind" || stop "the unbind write failed"
  owe "echo $MAC > $DRV/bind"
  [ -z "$(readlink "$DEV/driver" 2>/dev/null || true)" ] || stop "$MAC is still bound after the unbind"
  say "driver link gone"
fi

# 3. Destroy. A refusal here, with no driver bound, names an MC-side holder (c).
lr restool dpmac destroy "$MAC" || stop "the destroy was refused with no driver bound: answers (c), the MC holds it"
owe "restool dpmac create --mac-id=$MAC_ID" \
    "restool dprc assign dprc.1 --object=$MAC --plugged=1" \
    "echo $MAC > $DRV/bind"

# 4. Recreate under the same mac id; the printed name answers (b).
lr restool dpmac create --mac-id="$MAC_ID" || stop "the recreate was refused: answers (a), the MC forbids a runtime dpmac create"
cp "$RESULTS/.out" "$RESULTS/recreate-stdout.txt"
created="$(grep -oE 'dpmac\.[0-9]+' "$RESULTS/.out" | head -n 1 || true)"
if [ "$created" = "$MAC" ]; then
  say "created $created: the created id equals the mac id (b)"
else
  say "FINDING (b): dpmac create --mac-id=$MAC_ID named '${created:-<nothing>}', not $MAC"
  [ -n "$created" ] || stop "the recreate named no object"
fi
owe "restool dprc assign dprc.1 --object=$created --plugged=1" \
    "echo $created > $DRV/bind"

# 5. The DPC boundary: mac id 11 has no DPC entry, so the create must fail (d).
if lr restool dpmac create --mac-id=11; then
  stray="$(grep -oE 'dpmac\.[0-9]+' "$RESULTS/.out" | head -n 1 || true)"
  say "FINDING (d): dpmac create --mac-id=11 was ACCEPTED as '${stray:-<unnamed>}'; destroying it"
  [ -z "$stray" ] || lr restool dpmac destroy "$stray" || say "FINDING: the stray $stray did not destroy; destroy it by hand"
else
  say "dpmac create --mac-id=11 refused: the stderr above is the boundary's refusal shape (d)"
fi

# 6. Plug back, if the recreate left it unplugged and it booted plugged.
lr restool dprc show dprc.1 || stop "the root listing did not read after the recreate"
cp "$RESULTS/.out" "$RESULTS/recreated-dprc-show.txt"
before="$(plugged_state "$RESULTS/pre-dprc-show.txt")"
now="$(awk -v o="$created" '$1 == o { print $NF }' "$RESULTS/recreated-dprc-show.txt")"
say "plugged state: booted '$before', recreated '$now'"
if [ "$before" = "plugged" ] && [ "$now" != "plugged" ]; then
  lr restool dprc assign dprc.1 --object="$created" --plugged=1 || stop "the replug was refused"
fi
owe "echo $created > $DRV/bind"

# 7. Re-bind the standalone driver, as it booted.
if [ -n "$pre_driver" ]; then
  say "+ echo $created > $DRV/bind"
  echo "$created" > "$DRV/bind" || say "the bind write failed; settling through the bus"
  bind_settle "/sys/bus/fsl-mc/devices/$created/driver" "$created"
  post_driver="$(readlink "/sys/bus/fsl-mc/devices/$created/driver" 2>/dev/null || true)"
  say "post-state driver link: ${post_driver:-<none>}"
  [ -n "$post_driver" ] || stop "$created did not re-bind"
fi
owe

# 8. Verdict: the root listing must come back byte for byte. The EXIT trap closes the
#    tap bracket after this read.
lr restool dprc show dprc.1 || stop "the final root listing did not read"
cp "$RESULTS/.out" "$RESULTS/post-dprc-show.txt"
if diff -u "$RESULTS/pre-dprc-show.txt" "$RESULTS/post-dprc-show.txt" > "$RESULTS/dprc-show.diff"; then
  say "PROBE PASS: dprc.1 lists exactly what it listed before"
else
  say "PROBE FAIL: dprc.1 differs from the pre-state:"
  tee -a "$LOG" < "$RESULTS/dprc-show.diff"
  exit 1
fi
echo "suite V-FLIP-DPMAC-1-recreate-probe complete"
