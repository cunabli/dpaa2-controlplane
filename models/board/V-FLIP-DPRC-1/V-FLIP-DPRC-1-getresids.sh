#!/bin/sh
# suite: V-FLIP-DPRC-1-getresids
# class: read-only  (mutates nothing — no census and no teardown trap are needed)
# HAND-AUTHORED — not emitted by dpaa2-verify. Edit this file directly.
#
# The mc-portal-backend task 8.2 capture (bead dpaa2-controlplane-lah.30): it banks the
# dprc.get_res_ids (0x15c) frames no corpus holds yet. `restool dprc list` is the only
# emitter, so the script runs it under the passive ioctl tap, one capture file:
#   capture-phase-getresids.mc
# Banking it retires the UNCOVERED `_dprc_res_ids_owed` row in
# data/dpaa2/lx2160a/ledger.cue. The listing's plain stdout lands in step-0-probe-0.txt,
# the human-readable twin of the frames.
#
# Why the tap program is inlined here rather than sourced:
#   1. Precedent: V-DPDMUX-4, V-DPSW-5, V-HARVEST-1 and V-FLIP-DPIO-1-vum are hand-authored
#      suites that inline this same program; this script joins that set.
#   2. Moving the tap into models/board/harness-lib.sh would edit committed
#      board-evidence scripts, the record of what actually ran, which are never rewritten
#      in place (and would disturb bead dpaa2-controlplane-bhd's byte pin and regen proofs).
#   3. The v1 `comm == "restool"` predicate is the correct program here: the capture banks
#      restool's own frames into the corpus, so restool-only is the wanted scope. The
#      pid-aware v2 program exists for harness frames the referee pairs.
# The shared helpers it does provide (kernel-log window, safety self-check, probe) come
# from models/board/harness-lib.sh.
#
# OPERATOR, READ FIRST:
#   - Run as root (docs/baseline/mc-ioctl-policy.md).
#   - Usage: V-FLIP-DPRC-1-getresids.sh <results-dir>. BPFTRACE overrides the bpftrace binary.
#   - Copy the suite directory with models/board/harness-lib.sh one level above it.
#   - Board validation is pending this sitting: the script was checked offline only
#     (sh -n, shellcheck).
set -eu
RESULTS="${1:?usage: $0 <results-dir>}"
case "$RESULTS" in /*) ;; *) RESULTS="$PWD/$RESULTS" ;; esac
mkdir -p "$RESULTS"
LOG="$RESULTS/getresids.log"
: > "$LOG"

# --- harness library (bead dpaa2-controlplane-bhd) ---
# shellcheck disable=SC2034 # KMSG is read by the sourced library
KMSG="dpaa2-verify V-FLIP-DPRC-1-getresids pid $$"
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
# Verbatim from models/board/V-HARVEST-1/V-HARVEST-1.sh, itself verbatim from
# models/board/V-DPDMUX-4/V-DPDMUX-4.sh, so every corpus shares one decoder.
# bpftrace's %r prints a printable byte (0x20..0x7e, the backslash included) raw and any
# other byte as \xNN.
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
# Not a teardown: nothing is created. The trap only stops the recorder and saves the
# kernel-log window, so an early exit leaves no bpftrace behind.
trap 'cap_stop; save_dmesg' EXIT

# --- the bracketed list read ---
cap_start phase-getresids
echo "+ restool dprc list" >> "$LOG"
probe 0 0 restool dprc list
cap_stop

echo "suite V-FLIP-DPRC-1-getresids complete"
