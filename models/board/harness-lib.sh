echo "$KMSG start" > /dev/kmsg 2>/dev/null || true
save_dmesg() {
  dmesg 2>/dev/null | awk -v m="$KMSG start" 'w || index($0, m) { w = 1 } w' > "$RESULTS/dmesg.txt"
  [ -s "$RESULTS/dmesg.txt" ] || dmesg > "$RESULTS/dmesg.txt" 2>&1 || true
}

# --- independent safety self-check (ADR-0003 §4) ---
# The execution side refuses total-deny references even if a script was
# hand-edited after generation.
if grep -nE 'dpmac[.]3([^0-9]|$)|dpmac[.]17([^0-9]|$)|dpni[.]0([^0-9]|$)' "$0" | grep -v safety-self-check; then
  echo "refusing: total-deny object referenced in this script" >&2  # safety-self-check
  exit 1
fi

# --- helpers ---
# Exit status stays auxiliary evidence only; conformance is judged on
# read-back (DPNI-I6, DPMAC-I8). stderr is where restool prints the MC
# status text (e.g. `No privilege (status 0x4)`), which until now lived
# only in ADR prose, so it is kept per step in step-N-err.txt.
# keep_err N: append the last command's stderr to step-N-err.txt and still show it
keep_err() { tee -a "$RESULTS/step-$1-err.txt" < "$RESULTS/.err" >&2; }
# run N cmd...: echo, execute, append the exit code to step-N-exit.txt.
run() { n="$1"; shift; echo "+ $*"; "$@" 2>"$RESULTS/.err"; rc=$?; keep_err "$n"; echo $rc >> "$RESULTS/step-$n-exit.txt"; }
# run_create N cmd...: like run, but prints the created object's name.
run_create() { n="$1"; shift; echo "+ $*" >&2; out="$("$@" 2>"$RESULTS/.err")"; rc=$?; keep_err "$n"; echo $rc >> "$RESULTS/step-$n-exit.txt"; echo "$out"; }
# sysfs_write N path value
sysfs_write() { n="$1"; echo "+ echo $3 > $2"; sh -c "echo $3 > $2" 2>"$RESULTS/.err"; rc=$?; keep_err "$n"; echo $rc >> "$RESULTS/step-$n-exit.txt"; }
# probe N M cmd...: capture read-back output, never fail the script.
probe() { n="$1"; m="$2"; shift 2; echo "+ (probe) $*"; "$@" > "$RESULTS/step-$n-probe-$m.txt" 2>"$RESULTS/.err" || true; keep_err "$n"; }
# probe_link N M path: capture a sysfs driver link (empty = unbound).
probe_link() { n="$1"; m="$2"; readlink "$3" > "$RESULTS/step-$n-probe-$m.txt" 2>/dev/null || true; }
# bind_settle path name: a kernel bind lands only on a bus event. Wait up
# to 10s, then ask the bus to attach the device (drivers_probe, which an
# admin-unbound device needs since dprc sync re-fires only deferred probes,
# wait 5s), then the softer dprc sync (wait 10s). Settling, not evidence.
bind_settle() { p="$1"; d="$2"; i=0; while [ "$i" -lt 10 ]; do readlink "$p" >/dev/null 2>&1 && return 0; sleep 1; i=$((i+1)); done; echo "+ (settle) bind deferred — asking the bus to probe: echo $d > drivers_probe" >&2; echo "$d" > /sys/bus/fsl-mc/drivers_probe 2>/dev/null || true; i=0; while [ "$i" -lt 5 ]; do readlink "$p" >/dev/null 2>&1 && return 0; sleep 1; i=$((i+1)); done; echo "+ (settle) still deferred — kicking the bus: restool dprc sync" >&2; restool dprc sync 1>&2 || true; i=0; while [ "$i" -lt 10 ]; do readlink "$p" >/dev/null 2>&1 && return 0; sleep 1; i=$((i+1)); done; echo "+ (settle) bind still deferred after kick" >&2; }

# --- teardown rows (bead dpaa2-controlplane-bhd) ---
# Everything above is the plumbing the generator used to inline into every
# suite, moved verbatim. Below, the teardown ladder each suite now calls once
# per created object, newest first, from its EXIT trap. Teardown stderr is
# evidence, not noise: a refused unplug is exactly how a leaked object goes
# unnoticed, so it lands in teardown.log beside the command that drew it.
# teardown_log cmd...: record the command in teardown.log, then run it best-effort.
teardown_log() { echo "+ $*" >> "$RESULTS/teardown.log"; "$@" 2>>"$RESULTS/teardown.log" || true; }
# teardown_obj FAM OBJ PARENT UNBIND SEVER: tear one created object down.
# An empty OBJ is a create that never ran, so nothing happens. SEVER names
# the root to disconnect a kernel-bound, dpmac-connected dpni at before its
# unbind (ADR-0008 §8), or `-`. UNBIND 1 releases a root resident's driver
# before the unplug, since restool refuses --plugged=0 on a bound object.
# PARENT is the container to unplug in, or `-` for a container itself. A
# dpdbg destroy names no object (restool destroys id 0 by definition). The
# 2s settle after every destroy lets the bus finish re-walking the container
# before the next event (ADR-0008 §4).
teardown_obj() {
  f="$1"; o="$2"; p="$3"; u="$4"; s="$5"
  [ -n "$o" ] || return 0
  [ "$s" = - ] || teardown_log restool dprc disconnect "$s" --endpoint="$o"
  if [ "$u" = 1 ] && [ -e "/sys/bus/fsl-mc/devices/$o/driver" ]; then
    echo "+ echo $o > /sys/bus/fsl-mc/devices/$o/driver/unbind" >> "$RESULTS/teardown.log"
    echo "$o" > "/sys/bus/fsl-mc/devices/$o/driver/unbind" 2>>"$RESULTS/teardown.log" || true
  fi
  [ "$p" = - ] || teardown_log restool dprc assign "$p" --object="$o" --plugged=0
  if [ "$f" = dpdbg ]; then
    teardown_log restool dpdbg destroy
  else
    teardown_log restool "$f" destroy "$o"
  fi
  sleep 2
}
# teardown_reconnect ROOT A B: restore a boot edge the suite severed.
teardown_reconnect() { teardown_log restool dprc connect "$1" --endpoint1="$2" --endpoint2="$3"; sleep 2; }
