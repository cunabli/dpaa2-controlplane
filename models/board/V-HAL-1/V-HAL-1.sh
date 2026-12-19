#!/bin/sh
# suite: V-HAL-1
# class: object-lifecycle-only  (unwired dpmac.5 only; never asserted link-up)
# HAND-AUTHORED — not emitted by dpaa2-verify. The steps are `dpaa2ctl` invocations
# (intent plan -> intent apply -> observe -> teardown), not model-trace restool verbs, so
# there is no generator to regenerate from. Edit directly.
# rev: 2 (nested-cli task 5.10): the steps call the nested commands (mc objects, intent
# plan, intent apply, intent status, object dpni show); the checks read the plan's
# admission and container tables, the apply's change table and the dpni's show. The
# operand, the hide, the tap and the census are rev 1's, unchanged.
#
# The restool-absent acceptance (tier-c-families task 8.3; mc-backend requirement "The
# not-carried surface at campaign end is exactly the ruled classes", scenario "The engine
# runs with no restool binary"; rulings R-8.3-1..3 on bead dpaa2-controlplane-lvt1.21).
# With the migration ledger holding no restool row, one converge, observe and teardown
# cycle runs over models/board/V-HAL-1/intent.toml with the restool binary moved aside,
# under a system-wide execve tap. The verdict: the tap saw dpaa2ctl run and saw no
# restool exec, attempted or real (ruling R-8.3-3). The script itself runs restool
# nowhere; the restool-self-check below refuses any line that would.
#
# OPERATOR, READ FIRST:
#   - Run as root (docs/baseline/mc-ioctl-policy.md); bpftrace must be present, since the
#     execve tap is the no-spawn witness. BPFTRACE overrides its binary, DPAA2CTL the
#     dpaa2ctl binary (default target/release, then target/debug).
#   - The script moves restool to <path>.v-hal-1-hidden and its EXIT trap moves it back
#     on every exit path. If a kill ever skips the trap, restore it by hand with mv.
#   - dpmac.5 is the unwired, lifecycle-safe port; the suite never asserts link-up.
#   - No staging: admission must admit the intent as the board stands. Any refused
#     budget skips the suite at step 2 (exit 2, a precondition skip, not a FAIL).
#   - REBOOT after only if the closing census reports a RESIDUE line (grow-only objects
#     the teardown hands back to the root, ADR-0020 decision 2; ADR-0003 §7).
#   - Rev 2 is checked offline only (sh -n, shellcheck,
#     crates/dpaa2-cli/tests/suites/hal.rs, crates/dpaa2-verify/tests/restool_absent_preflight.rs).
set -u
RESULTS="${1:?usage: $0 <results-dir>}"
case "$RESULTS" in /*) ;; *) RESULTS="$PWD/$RESULTS" ;; esac
mkdir -p "$RESULTS"

# --- harness library (bead dpaa2-controlplane-bhd): kernel-log window, safety self-check ---
# Sourced before the repo-root cd, so the library's self-check still reads "$0".
# shellcheck disable=SC2034 # KMSG is read by the sourced library
KMSG="dpaa2-verify V-HAL-1 pid $$"
LIB="$(dirname "$0")/../harness-lib.sh"
[ -r "$LIB" ] || { echo "refusing: harness library missing: $LIB (copy models/board/harness-lib.sh with the suite)" >&2; exit 1; }
# shellcheck source=../harness-lib.sh
. "$LIB"

# --- repo-root cd (ADR-0003 §2): the operand is named from the repo root ---
SELF="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
cd "$(dirname "$SELF")/../../.." || { echo "refusing: cannot reach the repo root from $SELF" >&2; exit 1; }
INTENT="models/board/V-HAL-1/intent.toml"
[ -f "$INTENT" ] || { echo "refusing: not the repo root ($INTENT missing); run this script from its checkout" >&2; exit 1; }

# --- the script runs restool nowhere (ruling R-8.3-3) ---
# Every non-comment line naming the binary carries the tag; an untagged one refuses.
if grep -n 'restool' "$SELF" | grep -vE '^[0-9]+:[[:space:]]*#' | grep -v 'restool-self-check'; then
  echo "refusing: an untagged restool line in this script" >&2  # restool-self-check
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

# --- preconditions: root, tools, reference kernel (ADR-0003 §2) ---
# The firmware half of the reference pair rides dpaa2ctl itself: opening the portal runs
# the GET_VERSION assertion, which refuses any firmware but 10.39.0
# (crates/dpaa2-hal/src/core/firmware.rs), so the step-1 object listing refuses on a wrong MC.
[ "$(id -u)" = 0 ] || { echo "refusing: run as root" >&2; exit 1; }
BPFTRACE="${BPFTRACE:-bpftrace}"
command -v "$BPFTRACE" >/dev/null 2>&1 || { echo "refusing: bpftrace ($BPFTRACE) not found; the execve tap is the no-spawn witness (ruling R-8.3-3)" >&2; exit 1; }
kernel="$(uname -r)"
case "$kernel" in 6.6.52*) ;; *) echo "refusing: kernel is not 6.6.52: $kernel" >&2; exit 1 ;; esac

# run N cmd...: echo, execute, capture stdout, stderr and the exit code.
run() { n="$1"; shift; echo "+ $*"; "$@" >"$RESULTS/step-$n-out.txt" 2>"$RESULTS/step-$n-err.txt"; echo $? > "$RESULTS/step-$n-exit.txt"; }
failed=0
# verdict N ok label: PASS iff ok = 0; a FAIL fails the suite.
verdict() { if [ "$2" = 0 ]; then echo "PASS step $1: $3"; else echo "FAIL step $1: $3" >&2; failed=1; fi; }
# expect_zero N label: PASS iff step N exited zero.
expect_zero() { rc=$(cat "$RESULTS/step-$1-exit.txt"); [ "$rc" = 0 ]; verdict "$1" $? "$2 (exit $rc)"; }
# tap_verdict FILE: the no-spawn verdict over an execve capture (ruling R-8.3-3). The
# path match ends at the name, so the hidden rename never reads as restool.
tap_verdict() {
  if grep -qE '(^|[ /])restool( |$)' "$1"; then  # restool-self-check
    echo "FAIL tap: a restool exec in the window"  # restool-self-check
    return 1
  fi
  if ! grep -qE '(^|[ /])dpaa2ctl( |$)' "$1"; then
    echo "FAIL tap: no dpaa2ctl exec captured; the tap saw nothing"
    return 1
  fi
  echo "PASS tap: no restool spawn in the window"  # restool-self-check
}

# --- EXIT trap: the binary goes back FIRST, on every path (ruling R-8.3-3) ---
RESTOOL_BIN=""
TAP_PID=""
CYCLE=0
on_exit() {
  if [ -n "$RESTOOL_BIN" ] && [ -e "$RESTOOL_BIN.v-hal-1-hidden" ]; then
    mv "$RESTOOL_BIN.v-hal-1-hidden" "$RESTOOL_BIN" 2>>"$RESULTS/teardown.log"  # restool-self-check
    echo "restored $RESTOOL_BIN (exit $?)" | tee -a "$RESULTS/teardown.log"
  fi
  [ -n "$TAP_PID" ] && { kill -INT "$TAP_PID" 2>/dev/null; wait "$TAP_PID" 2>/dev/null; }
  # The backstop teardown, only when a converge ran and the step-6 teardown did not.
  if [ "$CYCLE" = 1 ]; then
    printf '[intent]\nschema = 1\n' > "$RESULTS/teardown-empty.toml"
    "$DPAA2CTL" --config "$RESULTS/teardown-empty.toml" intent apply --prune --allow disruptive \
      > "$RESULTS/teardown-apply.txt" 2>>"$RESULTS/teardown.log" || true
  fi
  save_dmesg
}
trap on_exit EXIT

# --- step 0: pre-suite census, read without restool: the closing census diffs against it ---
run 0 env LC_ALL=C ls /sys/bus/fsl-mc/devices
expect_zero 0 "pre-suite sysfs census"
run 1 "$DPAA2CTL" mc objects
[ "$(cat "$RESULTS/step-1-exit.txt")" = 0 ] || { echo "refusing: dpaa2ctl mc objects failed; the portal open or its firmware assertion refused (step-1-err.txt)" >&2; exit 1; }
echo "PASS step 1: dpaa2ctl lists the board's objects over the portal"

# --- hide restool: the cycle runs with no restool on the filesystem path ---
RESTOOL_BIN="$(command -v restool)" || RESTOOL_BIN=""  # restool-self-check
[ -n "$RESTOOL_BIN" ] || { echo "refusing: no restool on PATH before the hide; the restore contract needs a clean start" >&2; exit 1; }  # restool-self-check
[ ! -e "$RESTOOL_BIN.v-hal-1-hidden" ] || { echo "refusing: $RESTOOL_BIN.v-hal-1-hidden already exists; restore it by hand first" >&2; RESTOOL_BIN=""; exit 1; }
mv "$RESTOOL_BIN" "$RESTOOL_BIN.v-hal-1-hidden" || { echo "refusing: cannot hide $RESTOOL_BIN" >&2; RESTOOL_BIN=""; exit 1; }  # restool-self-check
if command -v restool >/dev/null 2>&1; then  # restool-self-check
  echo "refusing: a second restool stays on PATH after the hide" >&2  # restool-self-check
  exit 1
fi
echo "PASS hide: no restool on PATH ($RESTOOL_BIN moved aside)" | tee "$RESULTS/restool-absent.txt"  # restool-self-check

# --- the execve tap, live before the cycle starts (ruling R-8.3-3) ---
TAP="$RESULTS/execve-tap.txt"
"$BPFTRACE" -e 'tracepoint:syscalls:sys_enter_execve, tracepoint:syscalls:sys_enter_execveat { printf("%s %s\n", comm, str(args->filename)); }' > "$TAP" 2>"$RESULTS/execve-tap.err" &
TAP_PID=$!
# bpftrace prints its Attaching banner on stdout or stderr, by version (V-DPDMUX-4 cap_wait_attach).
i=0
while [ "$i" -lt 10 ] && ! grep -q Attaching "$TAP" "$RESULTS/execve-tap.err" 2>/dev/null; do sleep 1; i=$((i + 1)); done
grep -q Attaching "$TAP" "$RESULTS/execve-tap.err" 2>/dev/null || { echo "refusing: the execve tap did not attach" >&2; exit 1; }
echo "PASS tap: the execve tap attached"

# --- step 2: the plan; any refused admission row is a precondition skip ---
# The admission table's rows end in their verdict; a `refused` one is a drawn budget the
# board cannot give.
run 2 "$DPAA2CTL" --config "$INTENT" intent plan
expect_zero 2 "the plan shows the cycle"
REFUSED="$(awk '/^admission: / { a = 1; next } a && !/^  / { a = 0 } a && $NF == "refused"' "$RESULTS/step-2-out.txt")"
if [ -n "$REFUSED" ]; then
  {
    echo "PRECONDITION NOT MET: admission refuses a drawn budget on this board:"
    echo "$REFUSED"
    echo "suite V-HAL-1 not run: the intent must admit without staging (ruling R-8.3-2)"
  } | tee "$RESULTS/step-2-precondition.txt"
  exit 2
fi
grep -qE '^changes: none$' "$RESULTS/step-2-out.txt"; verdict 2 $? "the root draws nothing"
grep -qE '^  dprc/hal +hal +create +disruptive ' "$RESULTS/step-2-out.txt"; verdict 2 $? "the hal child container is planned, a disruptive create"

# --- step 3: converge; the child create is disruptive, so the gate opens to it ---
CYCLE=1
run 3 "$DPAA2CTL" --config "$INTENT" intent apply --allow disruptive
expect_zero 3 "intent apply converges the hal child"
# The change table names what the run made: the child container and the dpni it connected.
MADE_CHILD="$(awk '$1 == "create" && $2 ~ /^dprc[.]/ { print $2; exit }' "$RESULTS/step-3-out.txt")"
DPNI="$(awk '$1 == "connect" && $3 == "dpmac.5" { print $2; exit }' "$RESULTS/step-3-out.txt")"

# --- steps 4-5: observe ---
# The status judges the root; the plan of the converged board carries the child's population,
# and the dpni's own show carries its container and connection.
run 4 "$DPAA2CTL" --config "$INTENT" intent status
expect_zero 4 "intent status reads the converged board"
"$DPAA2CTL" --config "$INTENT" intent plan > "$RESULTS/step-4-plan.txt" 2>>"$RESULTS/step-4-err.txt"
grep -qE '^plan: hitless$' "$RESULTS/step-4-plan.txt" && grep -qE '^changes: none$' "$RESULTS/step-4-plan.txt"; verdict 4 $? "the hal child population reads converged (nothing left to change)"
"$DPAA2CTL" object dpni show "${DPNI:-dpni.none}" > "$RESULTS/step-4-dpni.txt" 2>>"$RESULTS/step-4-err.txt"
home="$(sed -n 's/^container: //p' "$RESULTS/step-4-dpni.txt")"
[ -n "$MADE_CHILD" ] && [ "$home" = "$MADE_CHILD" ] && grep -qE '^connection: connected$' "$RESULTS/step-4-dpni.txt" && grep -qE '^peer: dpmac[.]5$' "$RESULTS/step-4-dpni.txt"
verdict 4 $? "the child dpni ${DPNI:-<none>} is present in ${MADE_CHILD:-<none>} and connected to dpmac.5"
run 5 env LC_ALL=C ls /sys/bus/fsl-mc/devices
"$DPAA2CTL" mc objects > "$RESULTS/step-5-objects.txt" 2>&1
CHILD="$(LC_ALL=C comm -13 "$RESULTS/step-0-out.txt" "$RESULTS/step-5-out.txt" | grep '^dprc[.]' | head -1)"
echo "child dprc: ${CHILD:-<none>}" | tee "$RESULTS/step-5-child.txt"
drv="$(readlink "/sys/bus/fsl-mc/devices/${CHILD:-none}/driver" 2>/dev/null)"
case "$drv" in *vfio-fsl-mc) ok=0 ;; *) ok=1 ;; esac
verdict 5 "$ok" "the new child ${CHILD:-<none>} is bound to vfio-fsl-mc (driver=${drv:-none})"

# --- step 6: teardown over an empty intent (V-MVP-1 teardown pattern) ---
printf '[intent]\nschema = 1\n' > "$RESULTS/step-6-empty.toml"
run 6 "$DPAA2CTL" --config "$RESULTS/step-6-empty.toml" intent apply --prune --allow disruptive
expect_zero 6 "empty-intent apply tears the hal child down"
CYCLE=0
grep -qE '^prune: 1$' "$RESULTS/step-6-out.txt"; verdict 6 $? "the prune names the one hal child"
grep -qE '^  dprc[.][0-9]+ +candidate +destroy$' "$RESULTS/step-6-out.txt"; verdict 6 $? "the prune destroys the child container"

# --- step 7: closing census against step 0 ---
run 7 env LC_ALL=C ls /sys/bus/fsl-mc/devices
LC_ALL=C comm -23 "$RESULTS/step-0-out.txt" "$RESULTS/step-7-out.txt" > "$RESULTS/step-7-gone.txt"
LC_ALL=C comm -13 "$RESULTS/step-0-out.txt" "$RESULTS/step-7-out.txt" > "$RESULTS/step-7-added.txt"
[ ! -s "$RESULTS/step-7-gone.txt" ]; verdict 7 $? "no pre-suite object is gone (step-7-gone.txt)"
! grep -q '^dprc[.]' "$RESULTS/step-7-added.txt"; verdict 7 $? "no child dprc survives the teardown"
# The child's residents return to the root on its destroy; they stay until the reboot.
if [ -s "$RESULTS/step-7-added.txt" ]; then
  echo "RESIDUE step 7: $(wc -l < "$RESULTS/step-7-added.txt") object(s) beyond the step-0 census (step-7-added.txt); REBOOT after the sitting (ADR-0003 §7)"
fi

# --- the no-spawn verdict over the whole window ---
kill -INT "$TAP_PID" 2>/dev/null; wait "$TAP_PID" 2>/dev/null; TAP_PID=""
tap_verdict "$TAP" | tee "$RESULTS/tap-verdict.txt"
grep -q '^PASS' "$RESULTS/tap-verdict.txt" || failed=1

if [ "$failed" = 0 ]; then
  echo "suite V-HAL-1 PASS: a converge, observe and teardown cycle with restool absent"  # restool-self-check
else
  echo "suite V-HAL-1 FAIL" >&2
fi
exit "$failed"
