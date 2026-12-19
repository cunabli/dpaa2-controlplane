#!/bin/sh
# suite: V-SHOW-1
# class: read-only
# HAND-AUTHORED — not emitted by dpaa2-verify. The fit-check emitter judges exits only,
# and this suite also checks the lines each show prints, so there is no generator to
# regenerate from. Edit this file directly.
# rev: 1 (nested-cli task 5.10): `dpaa2ctl object <family> show` on the boot objects of
# the families the tool reads over the wire.
# operator: run as root — the MC portal /dev/dprc.1 is 0600 root:root (V-DPRC-4).
#
# The read-only show probes (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51). Each
# probe shows one DPL-born boot object, once as a table and once as JSON, and checks the
# exit, the lines the table prints, and the JSON's kind and schema_version keys. At boot
# the board holds dprtc.0 and dpseci.0 of these families
# (models/board/baselines/reference.json); dpci, dpdcei and dpdmai have no boot object,
# so they have nothing to show here and are not probed. A census before and after
# (`dpaa2ctl mc objects`) proves the probes changed nothing. Nothing is created, so there
# is no teardown and no reboot after. Checked offline by
# crates/dpaa2-cli/tests/suites/show.rs.
set -u
RESULTS="${1:?usage: $0 <results-dir>}"
# A relative results dir is anchored to the operator's cwd before the cd below.
case "$RESULTS" in /*) ;; *) RESULTS="$PWD/$RESULTS" ;; esac
mkdir -p "$RESULTS"

# --- repo-root cd (ADR-0003 §2) ---
# SELF is resolved absolute BEFORE the cd so the total-deny self-check greps this file.
SELF="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
cd "$(dirname "$SELF")/../../.." || { echo "refusing: cannot reach the repo root from $SELF" >&2; exit 1; }
[ -f models/board/V-SHOW-1/V-SHOW-1.sh ] || { echo "refusing: not the repo root (models/board/V-SHOW-1/V-SHOW-1.sh missing); run this script from its checkout" >&2; exit 1; }

# --- independent safety self-check (ADR-0003 §4) ---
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

# --- kernel-log window (ADR-0008) ---
KMSG="dpaa2-verify V-SHOW-1 pid $$"
echo "$KMSG start" > /dev/kmsg 2>/dev/null || true
save_dmesg() {
  dmesg 2>/dev/null | awk -v m="$KMSG start" 'w || index($0, m) { w = 1 } w' > "$RESULTS/dmesg.txt"
  [ -s "$RESULTS/dmesg.txt" ] || dmesg > "$RESULTS/dmesg.txt" 2>&1 || true
}
# Read-only suite: the only teardown is to save the kernel-log window.
trap save_dmesg EXIT

# --- preconditions: root and the reference kernel (ADR-0003 §2) ---
# The firmware half of the reference pair rides dpaa2ctl itself: opening the portal runs
# the GET_VERSION assertion, so the step-0 census refuses on a wrong MC.
[ "$(id -u)" = 0 ] || { echo "refusing: run as root" >&2; exit 1; }
kernel="$(uname -r)"
case "$kernel" in 6.6.52*) ;; *) echo "refusing: kernel is not 6.6.52: $kernel" >&2; exit 1 ;; esac

# run N cmd...: echo, execute, capture stdout, stderr and the exit code.
run() { n="$1"; shift; echo "+ $*"; "$@" >"$RESULTS/step-$n-out.txt" 2>"$RESULTS/step-$n-err.txt"; echo $? > "$RESULTS/step-$n-exit.txt"; }
failed=0
# verdict N ok label: PASS iff ok = 0; a FAIL fails the suite.
verdict() { if [ "$2" = 0 ]; then echo "PASS step $1: $3"; else echo "FAIL step $1: $3" >&2; failed=1; fi; }
# expect_zero N label: PASS iff step N exited zero.
expect_zero() { rc=$(cat "$RESULTS/step-$1-exit.txt"); [ "$rc" = 0 ]; verdict "$1" $? "$2 (exit $rc)"; }

# --- step 0: pre census; the closing census diffs against it ---
run 0 "$DPAA2CTL" mc objects
[ "$(cat "$RESULTS/step-0-exit.txt")" = 0 ] || { echo "refusing: dpaa2ctl mc objects failed; the portal open or its firmware assertion refused (step-0-err.txt)" >&2; exit 1; }
echo "PASS step 0: dpaa2ctl lists the board's objects over the portal"

# --- step 1: the boot real-time clock as a table ---
run 1 "$DPAA2CTL" object dprtc show dprtc.0
expect_zero 1 "object dprtc show dprtc.0"
grep -qE '^id: dprtc[.]0$' "$RESULTS/step-1-out.txt"; verdict 1 $? "the show names dprtc.0"
grep -qE '^container: dprc[.]1$' "$RESULTS/step-1-out.txt"; verdict 1 $? "dprtc.0 is held by the root"
grep -qE '^label: -$' "$RESULTS/step-1-out.txt"; verdict 1 $? "dprtc.0 is unlabelled (DPL-born)"
grep -qE '^plugged: yes$' "$RESULTS/step-1-out.txt"; verdict 1 $? "dprtc.0 is plugged"
grep -qE '^version: [0-9]+[.][0-9]+$' "$RESULTS/step-1-out.txt"; verdict 1 $? "the API version is read over the wire"

# --- step 2: the same show as JSON ---
run 2 "$DPAA2CTL" --format json object dprtc show dprtc.0
expect_zero 2 "object dprtc show dprtc.0 --format json"
grep -qE '^  "kind": "dprtc",$' "$RESULTS/step-2-out.txt"; verdict 2 $? "the document's kind is dprtc"
grep -qE '^  "schema_version": 1,$' "$RESULTS/step-2-out.txt"; verdict 2 $? "the document's schema_version is 1"

# --- step 3: the boot crypto interface as a table; it stays bound to dpaa2_caam, read only ---
run 3 "$DPAA2CTL" object dpseci show dpseci.0
expect_zero 3 "object dpseci show dpseci.0"
grep -qE '^id: dpseci[.]0$' "$RESULTS/step-3-out.txt"; verdict 3 $? "the show names dpseci.0"
grep -qE '^container: dprc[.]1$' "$RESULTS/step-3-out.txt"; verdict 3 $? "dpseci.0 is held by the root"
grep -qE '^label: -$' "$RESULTS/step-3-out.txt"; verdict 3 $? "dpseci.0 is unlabelled (DPL-born)"
grep -qE '^plugged: yes$' "$RESULTS/step-3-out.txt"; verdict 3 $? "dpseci.0 is plugged"
grep -qE '^num_tx_queues: [0-9]+$' "$RESULTS/step-3-out.txt"; verdict 3 $? "the transmit queue count is read"
grep -qE '^num_rx_queues: [0-9]+$' "$RESULTS/step-3-out.txt"; verdict 3 $? "the receive queue count is read"
grep -qE '^tx_priorities: [0-9]+(,[0-9]+)*$' "$RESULTS/step-3-out.txt"; verdict 3 $? "the per-queue priorities are read"
grep -qE '^options: [-a-z0-9_,]+$' "$RESULTS/step-3-out.txt"; verdict 3 $? "the options are read through the root portal"
grep -qE '^api_version: [0-9]+[.][0-9]+$' "$RESULTS/step-3-out.txt"; verdict 3 $? "the API version is read through the root portal"

# --- step 4: the same show as JSON ---
run 4 "$DPAA2CTL" --format json object dpseci show dpseci.0
expect_zero 4 "object dpseci show dpseci.0 --format json"
grep -qE '^  "kind": "dpseci",$' "$RESULTS/step-4-out.txt"; verdict 4 $? "the document's kind is dpseci"
grep -qE '^  "schema_version": 1,$' "$RESULTS/step-4-out.txt"; verdict 4 $? "the document's schema_version is 1"

# --- step 5: closing census, byte-identical to step 0 ---
run 5 "$DPAA2CTL" mc objects
expect_zero 5 "closing census"
cmp -s "$RESULTS/step-0-out.txt" "$RESULTS/step-5-out.txt"; verdict 5 $? "the census is byte-identical to step 0 (nothing changed)"

if [ "$failed" = 0 ]; then
  echo "suite V-SHOW-1 PASS: the boot dprtc and dpseci show over the portal, board untouched"
else
  echo "suite V-SHOW-1 FAIL" >&2
fi
exit "$failed"
