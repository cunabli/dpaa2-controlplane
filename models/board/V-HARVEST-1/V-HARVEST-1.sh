#!/bin/sh
# suite: V-HARVEST-1
# class: mutating  (scratch objects only — every object it creates it destroys)
# HAND-AUTHORED — not emitted by dpaa2-verify. Edit this file directly.
#
# The capture-harvest sitting of mc-portal-backend (bead dpaa2-controlplane-fbb): it
# banks the restool MC command frames the per-family migration gates still lack
# (mc-portal-backend design D7: the offline byte-diff gate needs one banked payload per
# family x verb). It drives restool only, under the passive ioctl tap of
# dpsw-typestate design D7 (the program below is the V-DPDMUX-4 / V-DPSW-5 one, verbatim),
# one capture file per phase:
#   capture-phase-1-generate-dpl.mc   every family's OPEN/GET_ATTR/GET_API_VERSION/CLOSE
#   capture-phase-2-set-prim-mac.mc   dpni SET_PRIM_MAC on a scratch dpni
#   capture-phase-3-dprc-wiring.mc    CREATE_CONT/ASSIGN/UNASSIGN/SET_OBJ_LABEL/CONNECT/
#                                     DISCONNECT/DESTROY_CONT, HARVEST_ITERS iterations
#   capture-phase-4-dpio-dpseci.mc    DPIO CREATE/DESTROY and DPSECI CREATE/DESTROY, x3
#   capture-phase-5-dpseci-info.mc    dpseci info rounds (lifecycle-read depth)
# After the sitting, bank the capture-phase-*.mc files under models/board/V-HARVEST-1/corpus/
# and re-run tmp/mc-portal-census/mc_census.py.
#
# SAFETY LAWS (non-negotiable, ADR-0003 §4):
#   - Only objects this script creates are mutated; each is created UNPLUGGED and never
#     plugged, so no kernel driver binds it. The ADR-0003 §4 total-deny objects are NEVER
#     named here (the self-check below greps for them, so prose may not name them either).
#   - The board ends exactly as found: an object census (every container, its objects,
#     labels and plugged states) is taken before phase 1 and after the teardown, and any
#     difference fails the sitting loudly (exit 1). An EXIT trap destroys whatever the
#     ledger still holds, so a mid-phase failure tears down too.
#
# OPERATOR, READ FIRST:
#   - Run as root (creates/destroys gate on CAP_NET_ADMIN, docs/baseline/mc-ioctl-policy.md).
#   - Usage: V-HARVEST-1.sh <results-dir>. HARVEST_ITERS (default 6) sets the phase-3 loop
#     count; BPFTRACE overrides the bpftrace binary.
#   - A create the pool cannot serve (the reference board is pool-tight) is RECORDED, not
#     fatal: its CMD/RSP pair is still banked, and the phase skips that object's later verbs.
#   - Board validation is pending this sitting: the script was checked offline only
#     (sh -n, shellcheck).
set -eu
RESULTS="${1:?usage: $0 <results-dir>}"
case "$RESULTS" in /*) ;; *) RESULTS="$PWD/$RESULTS" ;; esac
mkdir -p "$RESULTS"
SELF="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
ITERS="${HARVEST_ITERS:-6}"
LOG="$RESULTS/harvest.log"
LEDGER="$RESULTS/created.txt"
: > "$LOG"
: > "$LEDGER"

# --- independent safety self-check (ADR-0003 §4) ---
if grep -nE 'dpmac[.]3([^0-9]|$)|dpmac[.]17([^0-9]|$)|dpni[.]0([^0-9]|$)' "$SELF" | grep -v safety-self-check; then
  echo "refusing: total-deny object referenced in this script" >&2  # safety-self-check
  exit 1
fi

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
echo "git rev: $(git -C "$(dirname "$SELF")" rev-parse HEAD 2>/dev/null || echo unknown)" > "$RESULTS/git-rev.txt"

# --- passive ioctl-payload capture tap (dpsw-typestate design D7; ADR-0004 §6/§8) ---
# Verbatim from models/board/V-DPDMUX-4/V-DPDMUX-4.sh so every corpus shares one decoder.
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

# --- helpers ---
# try cmd...: run a restool step, log its output; a nonzero exit is RECORDED, not fatal.
try() {
  echo "+ $*" >> "$LOG"
  if "$@" >> "$LOG" 2>&1; then return 0; fi
  echo "RECORD rc!=0: $*" | tee -a "$LOG" >&2
  return 1
}
# create fam args...: `restool --script <fam> create`, ledger the new object, print it.
# Prints nothing when the pool refuses (recorded).
create() {
  fam="$1"; shift
  echo "+ restool --script $fam create $*" >> "$LOG"
  if obj="$(restool --script "$fam" create "$@" 2>>"$LOG")" && [ -n "$obj" ]; then
    echo "$obj" >> "$LEDGER"; echo "$obj"
  else
    echo "RECORD create refused: $fam $*" | tee -a "$LOG" >&2
  fi
}
# forget obj: drop obj from the ledger once destroyed.
forget() { grep -vxF "$1" "$LEDGER" > "$LEDGER.tmp" || true; mv "$LEDGER.tmp" "$LEDGER"; }
# destroy obj: `restool <fam> destroy obj`; forget it on success.
destroy() { if try restool "${1%%.*}" destroy "$1"; then forget "$1"; fi; }
# census file: every container (dprc list) and each one's object/label/plugged rows.
census() {
  : > "$RESULTS/$1"
  for c in $(restool dprc list 2>/dev/null | grep -oE 'dprc\.[0-9]+' | sort -u); do
    restool dprc show "$c" 2>/dev/null | awk -v c="$c" 'NR > 2 && NF { print c, $0 }' >> "$RESULTS/$1"
  done
  sort -o "$RESULTS/$1" "$RESULTS/$1"
}

# --- teardown backstop (ADR-0003 §6) ---
# Destroys whatever the ledger still holds: child-held objects return to dprc.1 first,
# dpnis are disconnected, children go last.
teardown() {
  cap_stop
  for c in $(grep '^dprc\.' "$LEDGER" || true); do
    for o in $(restool dprc show "$c" 2>/dev/null | awk 'NR > 2 && NF { print $1 }'); do
      try restool dprc unassign dprc.1 --child="$c" --object="$o" || true
    done
  done
  for o in $(grep -v '^dprc\.' "$LEDGER" || true); do
    case "$o" in dpni.*) try restool dprc disconnect dprc.1 --endpoint="$o" || true ;; esac
    destroy "$o" || true
  done
  for c in $(grep '^dprc\.' "$LEDGER" || true); do destroy "$c" || true; done
  census census-after.txt
  if diff -u "$RESULTS/census-before.txt" "$RESULTS/census-after.txt" > "$RESULTS/census-diff.txt"; then
    echo "PASS census: the board ends exactly as found"
  else
    echo "FAIL census: the board differs from the pre-sitting census (census-diff.txt) — reconcile by hand" >&2
    exit 1
  fi
}

# --- tap self-test before anything is created ---
cap_start selftest
restool dprc list >/dev/null 2>&1 || true
sleep 1
cap_stop
{ grep -q '^CMD ' "$RESULTS/capture-selftest.mc" && grep -q '^RSP ' "$RESULTS/capture-selftest.mc"; } || { echo "refusing: capture self-test yielded no CMD/RSP pair — a dead tap" >&2; exit 1; }

census census-before.txt
trap teardown EXIT

# --- phase 1: every family's lifecycle reads, one restool command ---
cap_start phase-1-generate-dpl
echo "+ restool dprc generate-dpl dprc.1" >> "$LOG"
restool dprc generate-dpl dprc.1 > "$RESULTS/phase-1-dpl.dts" 2>> "$LOG" || echo "RECORD rc!=0: generate-dpl" | tee -a "$LOG" >&2
cap_stop

# --- phase 2: dpni SET_PRIM_MAC on a scratch dpni (read the MAC, set it back) ---
cap_start phase-2-set-prim-mac
ni="$(create dpni --container=dprc.1)"
if [ -n "$ni" ]; then
  mac="$(restool dpni info "$ni" 2>>"$LOG" | awk '/^mac address:/ { print $3; exit }')" || mac=""
  echo "phase 2: $ni reads mac ${mac:-<none>}" >> "$LOG"
  [ -n "$mac" ] && { try restool dpni update "$ni" --mac-addr="$mac" || true; }
  for n in 1 2; do try restool dpni update "$ni" --mac-addr="02:00:00:00:00:0$n" || true; done
  destroy "$ni"
fi
cap_stop

# --- phase 3: dprc wiring depth ---
# Per iteration: a scratch child container, two scratch dpnis and a dpbp in dprc.1;
# the dpbp moves to the child and back (ASSIGN/UNASSIGN, both plugged-flag shapes, the
# plugged state left 0), labels, a dpni<->dpni link up and down, then everything goes.
cap_start phase-3-dprc-wiring
i=1
while [ "$i" -le "$ITERS" ]; do
  case $((i % 3)) in
    0) opts=DPRC_CFG_OPT_SPAWN_ALLOWED,DPRC_CFG_OPT_ALLOC_ALLOWED,DPRC_CFG_OPT_OBJ_CREATE_ALLOWED,DPRC_CFG_OPT_IRQ_CFG_ALLOWED ;;
    1) opts=DPRC_CFG_OPT_ALLOC_ALLOWED,DPRC_CFG_OPT_OBJ_CREATE_ALLOWED,DPRC_CFG_OPT_IRQ_CFG_ALLOWED ;;
    *) opts=DPRC_CFG_OPT_SPAWN_ALLOWED,DPRC_CFG_OPT_ALLOC_ALLOWED,DPRC_CFG_OPT_IRQ_CFG_ALLOWED ;;
  esac
  child="$(create dprc dprc.1 --options="$opts" --label="hvc$i")"
  a="$(create dpni --container=dprc.1)"
  b="$(create dpni --container=dprc.1)"
  bp="$(create dpbp --container=dprc.1)"
  if [ -n "$child" ] && [ -n "$bp" ]; then
    try restool dprc set-label "$bp" --label="hvbp$i" || true
    if [ $((i % 2)) = 0 ]; then
      try restool dprc assign dprc.1 --child="$child" --object="$bp" || true
    else
      try restool dprc assign dprc.1 --child="$child" --object="$bp" --plugged=0 || true
    fi
    try restool dprc unassign dprc.1 --child="$child" --object="$bp" || true
  fi
  if [ -n "$a" ] && [ -n "$b" ]; then
    try restool dprc set-label "$a" --label="hva$i" || true
    try restool dprc connect dprc.1 --endpoint1="$a" --endpoint2="$b" || true
    try restool dprc disconnect dprc.1 --endpoint="$a" || true
  fi
  for o in $bp $b $a; do destroy "$o" || true; done
  [ -z "$child" ] || destroy "$child" || true
  i=$((i+1))
done
cap_stop

# --- phase 4: DPIO DESTROY and DPSECI CREATE/DESTROY, three of each ---
cap_start phase-4-dpio-dpseci
objs=""
for n in 1 2 3; do
  objs="$objs $(create dpio --channel-mode=DPIO_LOCAL_CHANNEL --num-priorities=8 --container=dprc.1)"
  objs="$objs $(create dpseci --num-queues=2 --priorities=2,4 --container=dprc.1)"
  echo "phase 4: round $n" >> "$LOG"
done
for o in $objs; do destroy "$o" || true; done
cap_stop

# --- phase 5: dpseci info rounds (read-only on every dpseci in dprc.1, else a scratch one) ---
cap_start phase-5-dpseci-info
secis="$(restool dprc show dprc.1 2>/dev/null | awk '$1 ~ /^dpseci\./ { print $1 }')" || secis=""
scratch=""
if [ -z "$secis" ]; then scratch="$(create dpseci --num-queues=2 --priorities=2,4 --container=dprc.1)"; secis="$scratch"; fi
for n in 1 2 3; do
  for s in $secis; do try restool dpseci info "$s" || true; done
done
[ -z "$scratch" ] || destroy "$scratch" || true
cap_stop

# --- per-phase summary (the census verdict prints from the EXIT trap) ---
echo "V-HARVEST-1 capture summary (CMD/RSP lines per phase):"
for f in "$RESULTS"/capture-phase-*.mc; do
  echo "  $(basename "$f"): CMD $(grep -c '^CMD ' "$f" || true) RSP $(grep -c '^RSP ' "$f" || true)"
done
echo "recorded refusals: $(grep -c '^RECORD' "$LOG" || true) (harvest.log)"
