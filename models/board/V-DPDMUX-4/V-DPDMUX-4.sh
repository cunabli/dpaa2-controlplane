#!/bin/sh
# suite: V-DPDMUX-4
# class: mutating  (explicitly flagged run — the uplink takes wired dpmac.7)
# HAND-AUTHORED — not emitted by dpaa2-verify. The steps are `dpaa2ctl`
# invocations (intent plan -> intent apply -> read-back -> teardown), not model-trace
# restool verbs, so there is no generator to regenerate from. Edit this file directly.
# rev: 3 (nested-cli task 5.10): rev 2 (slot 3 of the nested-CLI sitting) rolled back at
# step 2 on a race in the child VFIO handoff: the child container's sysfs node was not yet
# registered when the VFIO override was written. The tool now waits for that node. The
# script is rev 2's, unchanged.
# rev 2 (nested-cli task 5.10): the steps call the nested commands (intent plan, intent
# apply, intent status, object dpdmux show); the checks read the plan's admission verdict and
# table, the demux's own show for the read-back, and the converged plan's headline and change
# count. The operand, the tap, the bind judgment and the census are rev 1's, unchanged.
#
# The shared-uplink witness of dpdmux-typestate (task 8.3, bead dpaa2-controlplane-17y.21;
# the mbt-harness delta "The witness suite converges the shared-uplink structurally";
# dpdmux-typestate design D9). ONE shared-uplink intent (intent-shared-uplink.toml)
# converges end to end through `dpaa2ctl intent apply`: the dpdmux is created in the root,
# its uplink (interface 0) faces the flagged dpmac.7, the kernel's own dpni and the
# `remote` tenant's VFIO-child dpni are its two downlinks (interfaces 1, 2) through the
# cross-dprc machinery (V-DPDMUX-3 control 2, cited), the evb bind is judged from the
# registered netdevs (never the probe exit), a second apply plans nothing, and the
# typed teardown leaves no residue the recovery check can see. No traffic leg: the
# reachability deferral and its named trigger are the dpsw-typestate ones (V-DPSW-5 row).
# The operand is pinned offline to the R1 pre-check intent by
# crates/dpaa2-verify/tests/vdpdmux4_intents.rs (dpdmux-typestate design D9 rule R1).
#
# SAFETY LAWS (non-negotiable, ADR-0003 §4):
#   - The uplink is dpmac.7 ONLY — the flagged wired pair, flagged-use-only, so
#     `--allow disruptive` suffices. The ADR-0003 §4 total-deny objects are NEVER named in
#     this script (the self-check below greps for them, so prose may not name them either).
#   - Every object the run touches is the reconciler's own (the one-label law, V-MVP-1);
#     the teardown prunes only what the reconciler owns.
#
# Banked verdicts are CITED, never re-run:
#   - V-DPDMUX-1 rev 2: the evb driver binds a runtime dpdmux (DPDMUX-I5).
#   - V-DPDMUX-3 rev 1: a downlink accepts a cross-container dpni with the uplink
#     populated, and the dpmac uplink disconnect is clean (severed-witness uplink row).
#
# OPERATOR, READ FIRST:
#   - Run as root — the apply legs issue MC creates/destroys and a VFIO bind that gate
#     on CAP_NET_ADMIN (docs/baseline/mc-ioctl-policy.md).
#   - The reference board is pool-tight (root dpcon recorded 0 free, V-DPRC-10). Step 1
#     reads the admission verdict and SKIPS (exit 2, an operator-prerequisite skip,
#     distinct from a witness FAIL) unless admission admits every drawn family — stage
#     free headroom for every drawn family before the sitting (the V-ROLLBACK-1 staging).
#   - KNOWN HAZARD, V-MVP-1 rev 5 finding-49 / V-DPMAC-3: a phylink link-up Oops can fire
#     at an ordered teardown on a wired port (docs/upstream/phylink-dpni-churn-crash.md).
#     If it fires, POWER-CYCLE after the sitting (the ADR-0003 §7 recovery guarantee).
#   - RUN ORDER: the apply grows the kernel's root pool; dpio seats are grow-only
#     (ADR-0003 §7) and the teardown CANNOT reclaim them — run V-DPDMUX-4 LAST in a
#     sitting and REBOOT after. The post-suite census shows the grow-only residue until then.
set -u
RESULTS="${1:?usage: $0 <results-dir>}"
# A relative results dir is anchored to the operator's cwd before the cd below.
case "$RESULTS" in /*) ;; *) RESULTS="$PWD/$RESULTS" ;; esac
mkdir -p "$RESULTS"

# --- repo-root cd (ADR-0003 §2) ---
# The `dpaa2ctl` steps name the operand relative to the repo root, so the sitting
# runs from there regardless of the operator's cwd. This script lives three
# levels down at models/board/<id>/<id>.sh; SELF is resolved absolute BEFORE the
# cd so the total-deny self-check still greps the right file.
SELF="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
cd "$(dirname "$SELF")/../../.." || { echo "refusing: cannot reach the repo root from $SELF" >&2; exit 1; }
INTENT="models/board/V-DPDMUX-4/intent-shared-uplink.toml"
[ -f "$INTENT" ] || { echo "refusing: not the repo root ($INTENT missing); run this script from its checkout" >&2; exit 1; }

# --- independent safety self-check (ADR-0003 §4) ---
# dpmac.7 is permitted here under the flagged class; the ADR-0003 §4 total-deny set is
# unchanged and must never appear by name anywhere in this file.
if grep -nE 'dpmac[.]3([^0-9]|$)|dpmac[.]17([^0-9]|$)|dpni[.]0([^0-9]|$)' "$SELF" | grep -v safety-self-check; then
  echo "refusing: total-deny object referenced in this script" >&2  # safety-self-check
  exit 1
fi

# --- dpaa2ctl from this checkout's build output (ADR-0003 §2) ---
if [ -z "${DPAA2CTL:-}" ]; then
  if [ -x target/release/dpaa2ctl ]; then
    DPAA2CTL=target/release/dpaa2ctl
  elif [ -x target/debug/dpaa2ctl ]; then
    DPAA2CTL=target/debug/dpaa2ctl
  else
    echo "refusing: no dpaa2ctl in target/release or target/debug — run: cargo build -p dpaa2-cli" >&2
    exit 1
  fi
fi
{ echo "$DPAA2CTL"; sha256sum "$DPAA2CTL" 2>/dev/null || ls -l "$DPAA2CTL"; } > "$RESULTS/dpaa2ctl-provenance.txt"
echo "git rev: $(git rev-parse HEAD 2>/dev/null || echo unknown)" > "$RESULTS/git-rev.txt"

# --- kernel-log window ---
KMSG="dpaa2-verify V-DPDMUX-4 pid $$"
echo "$KMSG start" > /dev/kmsg 2>/dev/null || true
save_dmesg() {
  dmesg 2>/dev/null | awk -v m="$KMSG start" 'w || index($0, m) { w = 1 } w' > "$RESULTS/dmesg.txt"
  [ -s "$RESULTS/dmesg.txt" ] || dmesg > "$RESULTS/dmesg.txt" 2>&1 || true
}

# --- passive ioctl-payload capture tap (dpsw-typestate design D7; ADR-0004 §6/§8) ---
# A bpftrace program on the ioctl syscall tracepoints, filtered to comm==restool and
# restool's SEND_MC_COMMAND request, records the 64-byte MC command+response of every
# MC ioctl. It is SYSTEM-WIDE and comm-filtered, so dpaa2ctl's restool children are
# captured with no per-spawn plumbing. Observation-only: it never alters a step. A dead
# tap fails the sitting loudly before any mutating step.
BPFTRACE="${BPFTRACE:-bpftrace}"
# dpaa2-hal portal::SEND_MC_COMMAND = _IOWR('R', 0xE0, 64); the single pinned request.
CAP_CMD="0xc04052e0"
CAP_PROG='tracepoint:syscalls:sys_enter_ioctl /comm == "restool" && args->cmd == '"$CAP_CMD"'/ { @p[tid] = args->arg; printf("CMD fd=%d %r\n", args->fd, buf(args->arg, 64)); } tracepoint:syscalls:sys_exit_ioctl /@p[tid] != 0/ { printf("RSP ret=%d %r\n", args->ret, buf(@p[tid], 64)); delete(@p[tid]); }'
CAP_PID=""
# cap_wait_attach FILE...: bounded wait for bpftrace's "Attaching" banner on ANY of the
# recorder's streams (the banner moved between stdout and stderr across bpftrace
# versions). A timeout is a loud failure, never a shorter capture.
cap_wait_attach() { i=0; while [ "$i" -lt 10 ]; do grep -q Attaching "$@" 2>/dev/null && return 0; sleep 1; i=$((i+1)); done; return 1; }
# cap_start LABEL: spawn the recorder writing capture-LABEL.mc, wait for the banner.
cap_start() {
  st="$RESULTS/capture-$1.mc"; se="$RESULTS/capture-$1.err"; CAP_FILE="$st"
  "$BPFTRACE" -e "$CAP_PROG" > "$st" 2>"$se" &
  CAP_PID=$!
  cap_wait_attach "$st" "$se" || { kill "$CAP_PID" 2>/dev/null || true; CAP_PID=""; echo "refusing: capture recorder did not attach for $1 (dpsw-typestate design D7)" >&2; return 1; }
}
# cap_stop: SIGINT the recorder so bpftrace flushes, then reap it.
cap_stop() {
  [ -n "$CAP_PID" ] || return 0
  # Drain first: the exit-tracepoint RSP printf can race the stop signal, losing the last RSP.
  i=0; while [ "$i" -lt 5 ]; do nc=$(grep -c '^CMD ' "$CAP_FILE"); nr=$(grep -c '^RSP ' "$CAP_FILE"); [ "$nc" = "$nr" ] && break; sleep 1; i=$((i+1)); done
  [ "$nc" = "$nr" ] || echo "RECORD: capture $CAP_FILE unpaired after 5s drain (CMD=$nc RSP=$nr)" >&2
  kill -INT "$CAP_PID" 2>/dev/null || true; wait "$CAP_PID" 2>/dev/null || true; CAP_PID=""; }
# capture_preamble: prove the whole chain before any mutating step — bpftrace present,
# probes attach, and a read-only self-query yields >=1 CMD/RSP pair — else refuse.
capture_preamble() {
  command -v "$BPFTRACE" >/dev/null 2>&1 || { echo "refusing: capture tap requested but bpftrace ($BPFTRACE) not found (dpsw-typestate design D7)" >&2; return 1; }
  cap_start selftest || return 1
  restool dprc list >/dev/null 2>&1 || true
  sleep 1
  cap_stop
  { grep -q '^CMD ' "$RESULTS/capture-selftest.mc" && grep -q '^RSP ' "$RESULTS/capture-selftest.mc"; } || { echo "refusing: capture self-test yielded no CMD/RSP pair — a dead tap (dpsw-typestate design D7)" >&2; return 1; }
}

# --- helpers ---
# run N cmd...: echo, execute bracketed by the capture recorder (one trace file per
# step), capture stdout, stderr and the exit code.
run() { n="$1"; shift; echo "+ $*"; cap_start "step-$n" || exit 1; "$@" >"$RESULTS/step-$n-out.txt" 2>"$RESULTS/step-$n-err.txt"; rc=$?; cap_stop; echo "$rc" > "$RESULTS/step-$n-exit.txt"; }
probe() { f="$1"; shift; echo "+ (probe) $*"; "$@" > "$RESULTS/$f" 2>/dev/null || true; }
pool_capture() { restool dprc show mc.global --resources > "$RESULTS/$1" 2>/dev/null || true; }
expect_zero() { rc=$(cat "$RESULTS/step-$1-exit.txt"); if [ "$rc" = 0 ]; then echo "PASS step $1: $2"; else echo "FAIL step $1: $2 (exit $rc)" >&2; fi; }
# iface_conn FILE N: the `connection:` a `restool dpdmux info` interface block names.
# Pasted verbatim from models/board/V-DPDMUX-3/controls.sh.
iface_conn() { # file interface_num
  awk -v want="interface $2:" '
    { line = $0; sub(/^[ \t]+/, "", line) }
    line == want { inb = 1; next }
    inb && line ~ /^interface / { inb = 0 }
    inb { c = line; if (sub(/^connection:[ \t]*/, "", c)) { print c; exit } }
  ' "$1"
}
# is_digits S: true iff S is a nonempty run of decimal digits.
is_digits() { case "$1" in ''|*[!0-9]*) return 1 ;; esac; return 0; }

# --- the demux's netdev names, as board-facts.json netdev_basenames records them ---
# The recorded basenames, verbatim (the evb probe registers num_ifs + 1 netdevs):
#   evb%d     the uplink face (the demux's own netdev, index 0)
#   evb%dp%d  one per downlink port
# They are printf formats; the prefix is stripped from each registered name and the
# remainder tested for digits (an uplink) or digits-p-digits (a downlink).
UPLINK_FMT='evb%d'
DOWNLINK_FMT='evb%dp%d'
NETDEV_PFX="${UPLINK_FMT%\%d}"
printf 'uplink %s\ndownlink %s\n' "$UPLINK_FMT" "$DOWNLINK_FMT" > "$RESULTS/netdev-basenames.txt"
# count_netdevs DEMUX FILE: list DEMUX's registered netdevs into FILE and set UP_N /
# DOWN_N to how many spell the uplink / downlink basename. This is the bind judgment.
count_netdevs() {
  UP_N=0; DOWN_N=0
  : > "$RESULTS/$2"
  for nd in "/sys/bus/fsl-mc/devices/$1"/net/*; do
    [ -e "$nd" ] || continue
    n="$(basename "$nd")"
    echo "$n" >> "$RESULTS/$2"
    rest="${n#"$NETDEV_PFX"}"
    [ "$rest" != "$n" ] || continue
    case "$rest" in
      *p*) if is_digits "${rest%%p*}" && is_digits "${rest#*p}"; then DOWN_N=$((DOWN_N + 1)); fi ;;
      *) if is_digits "$rest"; then UP_N=$((UP_N + 1)); fi ;;
    esac
  done
}
# poll_netdevs DEMUX FILE SECS: count_netdevs once a second until the uplink plus both
# downlinks are registered, or SECS run out. Returns 0 iff all three are present.
poll_netdevs() {
  i=0
  while [ "$i" -lt "$3" ]; do
    count_netdevs "$1" "$2"
    [ "$UP_N" -ge 1 ] && [ "$DOWN_N" -ge 2 ] && return 0
    sleep 1; i=$((i+1))
  done
  count_netdevs "$1" "$2"
  [ "$UP_N" -ge 1 ] && [ "$DOWN_N" -ge 2 ]
}

# --- reference pair assertion (ADR-0003 §2) ---
mc="$(restool -m 2>/dev/null || true)"
case "$mc" in *10.39.0*) ;; *) echo "refusing: MC firmware is not 10.39.0: $mc" >&2; exit 1 ;; esac
kernel="$(uname -r)"
case "$kernel" in 6.6.52*) ;; *) echo "refusing: kernel is not 6.6.52: $kernel" >&2; exit 1 ;; esac

# --- capture-tap preamble gate (dpsw-typestate design D7) ---
# Prove the whole chain before any mutating step and before the teardown trap is
# armed (nothing is created yet, so a refusal leaves nothing to tear down).
capture_preamble || exit 1

# --- pool baseline (ADR-0011) ---
pool_capture pool-baseline.txt

# step 0: pre-suite census — the baseline the teardown census is diffed against.
run 0 restool dprc list
expect_zero 0 "pre-suite census: container list"
probe step-0-show-dprc1.txt restool dprc show dprc.1
grep -oE 'dprc\.[0-9]+' "$RESULTS/step-0-out.txt" > "$RESULTS/step-0-containers.txt" 2>/dev/null || true

# step 1: the staging gate (exit 2). The plan shows the admission verdict
# `admission: admitted|refused` and a table of one row per drawn budget,
# `  <scope> <family> <needed> <free> <verdict>` (scope `dprc.1` the census, `board` the
# board-wide pool), a refused budget's verdict `refused`.
# Rev 1 recorded a fresh-board defect (bead "fresh-board dry-run previews pending"): the
# plan exited NONZERO after the admission section, at the demux-planning stage (the
# consumer-dpni peers did not exist yet). The gate still reads ONLY the admission verdict
# and table — never the plan's exit code, and never its demux rows as a preview.
run 1 "$DPAA2CTL" --config "$INTENT" intent plan
echo "RECORD step 1: intent plan exit $(cat "$RESULTS/step-1-exit.txt") (not gated — the rev-1 fresh-board demux-planning defect, see above)"
if ! grep -qE '^admission: (admitted|refused)$' "$RESULTS/step-1-out.txt"; then
  echo "refusing: the plan showed no admission verdict (step-1-err.txt) — the operand did not reach admission; nothing was created" >&2
  exit 1
fi
if ! grep -qE '^admission: admitted$' "$RESULTS/step-1-out.txt"; then
  REFUSED="$(awk '/^admission: / { a = 1; next } a && !/^  / { a = 0 } a && $NF == "refused"' "$RESULTS/step-1-out.txt")"
  printf '%s\n' "$REFUSED" | tee "$RESULTS/step-1-refused-rows.txt"
  echo "PRECONDITION NOT MET: admission must admit every drawn budget; the rows above are refused."
  echo "The reference board is pool-tight (root dpcon recorded dry at the reference boot); stage free headroom for every drawn family before this sitting (see the script header)."
  echo "suite V-DPDMUX-4 not run: operator prerequisite unmet"
  exit 2
fi
echo "PASS step 1: admission admits every drawn family (staging gate cleared)"

# --- unconditional teardown (ADR-0003 §6/§7) — the backstop, idempotent with step 7 ---
# Armed only after the staging gate: until step 2 nothing exists to tear down. An empty
# intent derives zero, and `intent apply --prune` destroys the demux, its companion, the
# kernel downlink dpni and the remote tenant's child dprc through the typed path.
# dpio seats are grow-only and NOT reclaimed here — the closing reboot restores them.
teardown() {
  printf '[intent]\nschema = 1\n' > "$RESULTS/teardown-empty.toml"
  "$DPAA2CTL" --config "$RESULTS/teardown-empty.toml" intent apply --prune --allow disruptive \
    > "$RESULTS/teardown-apply.txt" 2>>"$RESULTS/teardown.log" || true
  sleep 2
  pool_capture pool-teardown.txt
  save_dmesg
  echo "teardown: shared uplink destroyed through the typed path; dpio seats are grow-only — reboot to reclaim (ADR-0003 §7)"
}
trap teardown EXIT

# step 2: converge. In the apply pass order (crates/dpaa2-cli/src/intent/apply/passes.rs)
# the pool-grow pass pre-mints the demux's dpmcp companion (the root dpmcp census counts its draw, DPDMUX-I6); the link pass
# (converge_links, root demux-consumer slots) creates and PLUGS the kernel downlink
# dpni, and population builds the remote child with its VFIO dpni; then the demux pass
# dispatches: create -> connect uplink (if 0 <-> dpmac.7) -> connect downlink (if 1,
# the kernel dpni) -> connect downlink (if 2, the remote dpni) -> plug. No companion
# step in the demux pass. Expect exit 0.
run 2 "$DPAA2CTL" --config "$INTENT" intent apply --allow disruptive
expect_zero 2 "intent apply --allow disruptive converges the shared uplink"
probe step-2-list.txt restool dprc list
probe step-2-show-dprc1.txt restool dprc show dprc.1
pool_capture pool-after-converge.txt

# Resolve the demux (MC label = the shared-uplink construct name "wan").
DEMUX="$(restool dprc show dprc.1 | awk '$1 ~ /^dpdmux\./ && $2=="wan"{print $1; exit}')"
[ -n "$DEMUX" ] || DEMUX="$(restool dprc show dprc.1 | awk '$1 ~ /^dpdmux\./{print $1; exit}')"
echo "shared-uplink dpdmux: ${DEMUX:-<none>}" | tee "$RESULTS/dpdmux.txt"
# The remote tenant's child dprc: the container the baseline census did not hold.
grep -oE 'dprc\.[0-9]+' "$RESULTS/step-2-list.txt" | grep -vxF -f "$RESULTS/step-0-containers.txt" | head -1 > "$RESULTS/child.txt"
CHILD="$(cat "$RESULTS/child.txt")"
echo "remote tenant child dprc: ${CHILD:-<none>}"
if [ -n "$DEMUX" ]; then
  echo "PASS step 2: the shared-uplink dpdmux ($DEMUX) stands in dprc.1"
else
  echo "FAIL step 2: no dpdmux after the convergence" >&2
fi

# step 3: RECORD the plugged-dpni downlink connect (sitting arbitration). The link pass
# plugs the kernel dpni BEFORE the demux pass connects it to a downlink (bind-before-
# connect, a model-legal partial order), and connecting a PLUGGED dpni to a demux
# downlink has no prior board evidence (V-DPDMUX-3 control 2 connected an unplugged
# one). Expected: interface 0 = dpmac.7, interfaces 1 and 2 = dpni. A refusal here
# means the ordering needs a deferred-plug rework — surfaced loudly, never swallowed.
REC="$RESULTS/plugged-downlink-connect-RECORD.txt"
I0=""; I1=""; I2=""
if [ -n "$DEMUX" ]; then
  probe step-3-dpdmux-info.txt restool dpdmux info "$DEMUX"
  I0="$(iface_conn "$RESULTS/step-3-dpdmux-info.txt" 0)"
  I1="$(iface_conn "$RESULTS/step-3-dpdmux-info.txt" 1)"
  I2="$(iface_conn "$RESULTS/step-3-dpdmux-info.txt" 2)"
fi
{
  echo "step 2 apply exit: $(cat "$RESULTS/step-2-exit.txt")"
  echo "interface 0: ${I0:-<none read>}  interface 1: ${I1:-<none read>}  interface 2: ${I2:-<none read>}"
  echo "-- step 2 connect/refusal lines:"
  grep -hiE 'connect|MC error|refus' "$RESULTS/step-2-out.txt" "$RESULTS/step-2-err.txt" 2>/dev/null || true
} > "$REC"
case "$I1" in dpni.*) i1_dpni=1 ;; *) i1_dpni=0 ;; esac
case "$I2" in dpni.*) i2_dpni=1 ;; *) i2_dpni=0 ;; esac
if [ "$I0" = dpmac.7 ] && [ "$i1_dpni" = 1 ] && [ "$i2_dpni" = 1 ]; then
  echo "RECORD step 3: the MC ACCEPTED the plugged-dpni downlink connect — if 0 $I0, if 1 $I1, if 2 $I2 (plugged-downlink-connect-RECORD.txt)" | tee -a "$REC"
else
  echo "RECORD step 3: plugged-dpni downlink connect NOT read back (if 0 ${I0:-?}, if 1 ${I1:-?}, if 2 ${I2:-?}) — a refusal here means the ordering needs a deferred-plug rework (plugged-downlink-connect-RECORD.txt)" | tee -a "$REC" >&2
fi

# step 4: the bind, judged ONLY from the registered netdevs. The staging evb driver's
# probe can return 0 after self-teardown and defers silently, so neither the probe exit
# nor the driver link is the judgment. Expected: one uplink netdev and two downlink
# netdevs under the demux. The fallback below is ONE explicit `restool dprc sync`, a
# visible evidence step (not the silent settle other suites use).
if [ -n "$DEMUX" ]; then
  probe step-4-autorescan.txt cat /sys/bus/fsl-mc/autorescan
  probe step-4-driver-link.txt readlink "/sys/bus/fsl-mc/devices/$DEMUX/driver"
  if poll_netdevs "$DEMUX" step-4-netdevs.txt 20; then
    echo "PASS step 4: $DEMUX registered its netdevs (uplink $UP_N, downlinks $DOWN_N) without a sync — bound, judged from netdevs"
  else
    echo "RECORD step 4: after 20s $DEMUX shows uplink $UP_N / downlinks $DOWN_N netdevs (autorescan $(cat "$RESULTS/step-4-autorescan.txt" 2>/dev/null)) — arbitration fallback: one explicit dprc sync"
    # Arbitration fallback: one explicit bus resync, then one more bounded poll.
    run 4b restool dprc sync
    expect_zero 4b "explicit dprc sync (bind arbitration fallback)"
    if poll_netdevs "$DEMUX" step-4b-netdevs.txt 15; then
      echo "PASS step 4: $DEMUX registered its netdevs (uplink $UP_N, downlinks $DOWN_N) after the explicit sync — bound, judged from netdevs"
    else
      echo "FAIL step 4: $DEMUX shows uplink $UP_N / downlinks $DOWN_N netdevs after the explicit sync — not bound (want 1 + 2; listing in step-4b-netdevs.txt)" >&2
      probe step-4-dmesg-tail.txt sh -c "dmesg | tail -60"
    fi
  fi
fi

# step 5: typed read-back — the status judges the converged root, and the demux's own show
# (dpdmux-typestate task 6.1) reads the converged topology back. Expected: num_ifs 2,
# default_if 0, interface 0 facing dpmac.7, interfaces 1 and 2 each facing a dpni.
run 5 "$DPAA2CTL" --config "$INTENT" intent status
expect_zero 5 "intent status reads the converged topology back"
if [ -n "$DEMUX" ]; then
  "$DPAA2CTL" object dpdmux show "$DEMUX" > "$RESULTS/step-5-demux-row.txt" 2>>"$RESULTS/step-5-err.txt"
  method="$(sed -n 's/^method: //p' "$RESULTS/step-5-demux-row.txt")"
  echo "RECORD step 5: demux cfg method=${method:-<none>}"
  if grep -qE '^num_ifs: 2$' "$RESULTS/step-5-demux-row.txt" && grep -qE '^default_if: 0$' "$RESULTS/step-5-demux-row.txt"; then echo "PASS step 5: demux cfg num_ifs=2 default_if=0"; else echo "FAIL step 5: demux cfg is not num_ifs=2 default_if=0 (step-5-demux-row.txt)" >&2; fi
  if grep -qE '^  dpdmux[.][0-9]+[.]0 +dpmac[.]7 ' "$RESULTS/step-5-demux-row.txt"; then echo "PASS step 5: uplink if 0 reads back dpmac.7"; else echo "FAIL step 5: uplink if 0 does not read back dpmac.7" >&2; fi
  if grep -qE '^  dpdmux[.][0-9]+[.]1 +dpni[.][0-9]+ ' "$RESULTS/step-5-demux-row.txt"; then echo "PASS step 5: downlink if 1 reads back a dpni"; else echo "FAIL step 5: downlink if 1 does not read back a dpni" >&2; fi
  if grep -qE '^  dpdmux[.][0-9]+[.]2 +dpni[.][0-9]+ ' "$RESULTS/step-5-demux-row.txt"; then echo "PASS step 5: downlink if 2 reads back a dpni"; else echo "FAIL step 5: downlink if 2 does not read back a dpni" >&2; fi
fi

# step 6: idempotence. A second apply dispatches nothing and exits 0; the converged
# plan plans zero (a hitless headline, no change). Its checks read a step-6 copy, as the
# vacuity lint and the preflight key a grep by its numeric step.
run 6 "$DPAA2CTL" --config "$INTENT" intent apply --allow disruptive
expect_zero 6 "second intent apply exits 0 (idempotent)"
run 6b "$DPAA2CTL" --config "$INTENT" intent plan
expect_zero 6b "post-converge intent plan exits 0"
cp "$RESULTS/step-6b-out.txt" "$RESULTS/step-6-plan.txt"
if grep -qE '^plan: hitless$' "$RESULTS/step-6-plan.txt" && grep -qE '^changes: none$' "$RESULTS/step-6-plan.txt"; then
  echo "PASS step 6b: the converged plan plans zero transitions"
else
  echo "FAIL step 6b: the converged plan plans transitions (step-6b-out.txt)" >&2
fi

# step 7: teardown through the typed path. The empty intent prunes the demux, the
# kernel downlink dpni and the remote child dprc. Expected: the demux absent from
# dprc.1, both consumer dpnis and the child gone, no demux netdev left.
printf '[intent]\nschema = 1\n' > "$RESULTS/step-7-empty.toml"
run 7 "$DPAA2CTL" --config "$RESULTS/step-7-empty.toml" intent apply --prune --allow disruptive
expect_zero 7 "empty-intent intent apply tears the shared uplink down"
sleep 2
probe step-7-show-dprc1.txt restool dprc show dprc.1
probe step-7-list.txt restool dprc list
pool_capture pool-post.txt
if [ -n "$DEMUX" ]; then
  if awk -v d="$DEMUX" '$1 == d { f = 1 } END { exit !f }' "$RESULTS/step-7-show-dprc1.txt"; then
    echo "FAIL step 7: $DEMUX survives teardown in dprc.1" >&2
  else
    echo "PASS step 7: $DEMUX is gone from dprc.1"
  fi
  count_netdevs "$DEMUX" step-7-netdevs.txt
  if [ "$UP_N" = 0 ] && [ "$DOWN_N" = 0 ] && [ ! -e "/sys/bus/fsl-mc/devices/$DEMUX" ]; then
    echo "PASS step 7: no demux netdev and no $DEMUX device remain"
  else
    echo "FAIL step 7: demux netdevs or the $DEMUX device survive teardown (step-7-netdevs.txt)" >&2
  fi
fi
for d in $I1 $I2; do
  case "$d" in dpni.*) ;; *) continue ;; esac
  if restool dpni info "$d" >/dev/null 2>&1; then echo "FAIL step 7: consumer $d survives teardown" >&2; else echo "PASS step 7: consumer $d is gone"; fi
done
if [ -n "$CHILD" ]; then
  if restool dprc show "$CHILD" >/dev/null 2>&1; then echo "FAIL step 7: child $CHILD survives teardown" >&2; else echo "PASS step 7: child $CHILD is gone"; fi
fi
echo "census diff vs step 0: the container set must match the baseline; the managed root pool plus the grow-only dpio seats remain as reboot-required residue (ADR-0003 §7); the closing reboot restores the DPL baseline"

echo "suite V-DPDMUX-4 shared-uplink convergence + bind + idempotence + teardown complete"
