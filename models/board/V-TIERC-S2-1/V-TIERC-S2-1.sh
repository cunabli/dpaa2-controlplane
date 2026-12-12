#!/bin/sh
# suite: V-TIERC-S2-1
# class: object-lifecycle-only  (destructive last act; the closing reboot restores the DPL)
# HAND-AUTHORED — not emitted by dpaa2-verify. The steps are `dpaa2-verify livediff` and
# `drive` passes plus the dprtc unbind and read-backs, not model-trace restool verbs, so
# there is no generator to regenerate from. Edit directly.
#
# The tier-c-families S2 sitting (task 7.1; design D5): the refusal and destructive faces.
# Steps 2-3 fire the declared refusal probes (data/dpaa2/lx2160a/operands.cue
# refusal_probes; ruling R-7.1-1 on bead dpaa2-controlplane-lvt1.16) for dpaiop and dprtc,
# each probe leg under its own tap bracket, over the init-only trace (vtiercs2.qnt): the
# legs drive nothing, so the observe differential witnesses the census around the probes.
# Step 3's observe differential also reads dprtc.0's attributes and API version through
# both backends (ruling R-7.1-4 on bead dpaa2-controlplane-lvt1.16).
# The tap banks each refusal's true MC status; it is refereed offline at banking
# (tier-c-families design D6). Steps 4-8 destroy the DPL-born dprtc.0 through the portal
# (V-DPRTC-3 shape): read, unbind the PTP driver, destroy, read back absence.
#
# TWO RULES HOLD FOR THIS SITTING:
#   - ATTENDED (ruling R-7.1-2 on bead dpaa2-controlplane-lvt1.16): the step-7 drive walks
#     a root resident, so it asks the operator to confirm the destroy. The operator answers
#     it live; nothing here scripts the answer.
#   - DESTRUCTIVE-LAST (tier-c-families design D5): the dprtc destroy is the final act.
#     Only its read-back of absence (step 8) and the closing reboot follow it. Any FAIL
#     before step 4 refuses the destructive half, so a kill never costs the dprtc act.
#
# OPERATOR, READ FIRST:
#   - Run as root (docs/baseline/mc-ioctl-policy.md); bpftrace must be present, since
#     livediff runs every leg under the capture tap. BPFTRACE overrides its binary.
#   - Usage: V-TIERC-S2-1.sh <results-dir>, from this checkout. DPAA2_VERIFY overrides
#     the dpaa2-verify binary (default target/release, then target/debug).
#   - The S1 bank gate refuses (exit 1, reason in s1-bank-refusal.txt) unless the S1
#     sitting's rev4 verdicts, transcripts and recreate-probe captures are banked
#     (tier-c-families mbt-harness spec "S2 is gated on banked S1 evidence").
#   - Step 0: a dpaiop anywhere in dprc.1 skips the suite (exit 2); a missing dprtc.0 is a
#     hard refusal (exit 1), since the DPL-born singleton is the probe target. Step 1
#     refuses (exit 1) unless fsl_dpaa2_ptp holds dprtc.0.
#   - REBOOT after step 8, then walk postboot.probes.json (see the closing lines).
#   - Board validation is pending this sitting (tier-c-families task 7.2): the script was
#     checked offline only (sh -n, shellcheck,
#     crates/dpaa2-verify/tests/refusal_probes_preflight.rs).
set -u
RESULTS="${1:?usage: $0 <results-dir>}"
case "$RESULTS" in /*) ;; *) RESULTS="$PWD/$RESULTS" ;; esac
mkdir -p "$RESULTS"

# --- harness library (bead dpaa2-controlplane-bhd): kernel-log window, safety self-check ---
# Sourced before the repo-root cd, so the library's self-check still reads "$0".
# shellcheck disable=SC2034 # KMSG is read by the sourced library
KMSG="dpaa2-verify V-TIERC-S2-1 pid $$"
LIB="$(dirname "$0")/../harness-lib.sh"
[ -r "$LIB" ] || { echo "refusing: harness library missing: $LIB (copy models/board/harness-lib.sh with the suite)" >&2; exit 1; }
# shellcheck source=../harness-lib.sh
. "$LIB"
trap save_dmesg EXIT

# --- repo-root cd (ADR-0003 §2): the traces and the S1 bank are named from the repo root ---
SELF="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
cd "$(dirname "$SELF")/../../.." || { echo "refusing: cannot reach the repo root from $SELF" >&2; exit 1; }
for t in models/board/V-TIERC-S2-1/vtiercs2_probes.itf.json \
  models/board/V-TIERC-S2-1/vtiercs2_dprtc_destroy.itf.json; do
  [ -f "$t" ] || { echo "refusing: not the repo root ($t missing); run this script from its checkout" >&2; exit 1; }
done

# --- S1 bank gate (tier-c-families design D5) ---
# Prints one line per missing piece of the banked S1 evidence, nothing when all is banked.
s1_bank_missing() {
  for fam in dpci dpdcei dpdmai dpdbg; do
    entry="$(grep -A4 "\"V-TIERC-S1-1/$fam\": {" models/board/VERDICTS.json 2>/dev/null)"
    case "$entry" in
      *'"pass": true,'*'"revision": 4,'*) ;;
      *) echo "models/board/VERDICTS.json: no passing rev4 entry V-TIERC-S1-1/$fam" ;;
    esac
    t="models/board/V-TIERC-S1-1/verdicts/rev4-$fam-transcript.jsonl"
    [ -s "$t" ] || echo "$t"
  done
  for leg in portal restool; do
    c="models/board/V-TIERC-S1-1/corpus/capture-recreate-probe-$leg.mc"
    [ -s "$c" ] || echo "$c"
  done
}
missing="$(s1_bank_missing)"
if [ -n "$missing" ]; then
  {
    echo "REFUSED: the S1 evidence is not banked; S2 does not run before it."
    echo "$missing"
  } | tee "$RESULTS/s1-bank-refusal.txt" >&2
  exit 1
fi
echo "PASS gate: the S1 rev4 verdicts, transcripts and recreate-probe captures are banked"

# --- dpaa2-verify from this checkout's build output (ADR-0003 §2) ---
if [ -z "${DPAA2_VERIFY:-}" ]; then
  if [ -x target/release/dpaa2-verify ]; then
    DPAA2_VERIFY=target/release/dpaa2-verify
  elif [ -x target/debug/dpaa2-verify ]; then
    DPAA2_VERIFY=target/debug/dpaa2-verify
  else
    echo "refusing: no dpaa2-verify in target/release or target/debug — run: cargo build -p dpaa2-verify" >&2
    exit 1
  fi
fi
{ echo "$DPAA2_VERIFY"; sha256sum "$DPAA2_VERIFY" 2>/dev/null || ls -l "$DPAA2_VERIFY"; } > "$RESULTS/dpaa2-verify-provenance.txt"
echo "git rev: $(git rev-parse HEAD 2>/dev/null || echo unknown)" > "$RESULTS/git-rev.txt"

# --- preconditions: root, tools, reference pair (ADR-0003 §2) ---
[ "$(id -u)" = 0 ] || { echo "refusing: run as root" >&2; exit 1; }
command -v restool >/dev/null 2>&1 || { echo "refusing: restool not found" >&2; exit 1; }
command -v "${BPFTRACE:-bpftrace}" >/dev/null 2>&1 || { echo "refusing: bpftrace (${BPFTRACE:-bpftrace}) not found (dpsw-typestate design D7)" >&2; exit 1; }
mc="$(restool -m 2>/dev/null || true)"
case "$mc" in *10.39.0*) ;; *) echo "refusing: MC firmware is not 10.39.0: $mc" >&2; exit 1 ;; esac
kernel="$(uname -r)"
case "$kernel" in 6.6.52*) ;; *) echo "refusing: kernel is not 6.6.52: $kernel" >&2; exit 1 ;; esac

# step N: echo, run, tee stdout to step-N-out.txt, keep stderr.
step() { n="$1"; shift; echo "+ $*"; "$@" 2>"$RESULTS/step-$n-err.txt" | tee "$RESULTS/step-$n-out.txt"; }
failed=0
# verdict N ok label: PASS iff ok = 0; a FAIL refuses the destructive half.
verdict() { if [ "$2" = 0 ]; then echo "PASS step $1: $3"; else echo "FAIL step $1: $3" >&2; failed=1; fi; }

# --- step 0: census PRECONDITION (tier-c-families design D5) ---
step 0 restool dprc show dprc.1
[ -s "$RESULTS/step-0-out.txt" ] || { echo "refusing: dprc.1 census unreadable" >&2; exit 1; }
if grep -q '^dpaiop[.]' "$RESULTS/step-0-out.txt"; then
  {
    echo "PRECONDITION NOT MET: dprc.1 holds a dpaiop; the create refusal would not be the AIOP-less one (DPAIOP-I1)."
    echo "suite V-TIERC-S2-1 not run: census not clean"
  } | tee "$RESULTS/step-0-precondition.txt"
  exit 2
fi
grep -q '^dprtc[.]0' "$RESULTS/step-0-out.txt" || { echo "refusing: dprc.1 holds no dprtc.0, the DPL-born probe target; reboot to restore it" >&2; exit 1; }
echo "PASS step 0: no dpaiop in dprc.1 and the DPL-born dprtc.0 stands"

# --- step 1: the kernel PTP driver holds dprtc.0 (V-DPRTC-3 precedent) ---
step 1 readlink /sys/bus/fsl-mc/devices/dprtc.0/driver
grep -q 'fsl_dpaa2_ptp$' "$RESULTS/step-1-out.txt" || { echo "refusing: fsl_dpaa2_ptp does not hold dprtc.0" >&2; exit 1; }
echo "PASS step 1: fsl_dpaa2_ptp holds dprtc.0"

# --- steps 2-3: the declared refusal probes, one livediff pass per family ---
# A pass prints `verdict: Equal; referee: clean; …` (run_livediff in
# crates/dpaa2-verify/src/main.rs). Each pass writes into its own directory, where
# livediff keeps its tap corpora beside the transcript.
livediff() {
  n="$1"; shift
  mkdir -p "$RESULTS/step-$n"
  step "$n" "$DPAA2_VERIFY" livediff --class lifecycle --transcript "$RESULTS/step-$n/transcript.jsonl" "$@"
}
# banked N leg:probe-id...: each declared probe leg's tap bracket landed, the file 7.2
# banks and referees (capture-refusal-probes-<leg>-<probe-id>.mc).
banked() {
  n="$1"; shift; miss=""
  for b in "$@"; do
    f="$RESULTS/step-$n/capture-refusal-probes-${b%%:*}-${b#*:}.mc"
    [ -s "$f" ] || miss="$miss $f"
  done
  [ -z "$miss" ]; verdict "$n" $? "every declared probe bracket banked${miss:+ (missing:$miss)}"
}

livediff 2 --trace models/board/V-TIERC-S2-1/vtiercs2_probes.itf.json --route dpaiop=portal --refusal-probes dpaiop
grep -qE '^verdict: (Equal|SettleWindow); referee: clean;' "$RESULTS/step-2-out.txt"; verdict 2 $? "every dpaiop probe leg refused and the census held"
banked 2 portal:dpaiop-api-version-token0 restool:dpaiop-create portal:dpaiop-create portal:dpaiop-destroy-absent portal:dpaiop-open-absent
livediff 3 --trace models/board/V-TIERC-S2-1/vtiercs2_probes.itf.json --route dprtc=portal --refusal-probes dprtc
grep -qE '^verdict: (Equal|SettleWindow); referee: clean;' "$RESULTS/step-3-out.txt"; verdict 3 $? "both legs refused the second dprtc create and the census held"
banked 3 restool:dprtc-create-second portal:dprtc-create-second

if [ "$failed" != 0 ]; then
  echo "refusing the destructive half: a probe pass failed; dprtc.0 stays (tier-c-families design D5)" | tee "$RESULTS/destructive-refusal.txt" >&2
  exit 1
fi

# --- steps 4-8: the destructive half, dprtc.0 destroyed last (V-DPRTC-3 shape) ---
step 4 restool dprtc info dprtc.0
[ -s "$RESULTS/step-4-out.txt" ]; verdict 4 $? "dprtc.0 attributes read before the destroy"
# The registered driver name carries underscores; the hyphenated module spelling has
# no sysfs directory (V-DPRTC-3 rev 1).
step 5 sh -c 'echo dprtc.0 > /sys/bus/fsl-mc/drivers/fsl_dpaa2_ptp/unbind'
step 6 sh -c 'ls -l /sys/bus/fsl-mc/devices/dprtc.0/driver 2>&1; ls -l /dev/ptp* 2>&1; true'
if [ -e /sys/bus/fsl-mc/devices/dprtc.0/driver ]; then
  echo "FAIL step 6: fsl_dpaa2_ptp still holds dprtc.0; the destroy does not run" >&2
  exit 1
fi
echo "PASS step 6: the driver link is gone"
# The portal destroy: drive asks the operator to confirm it (ruling R-7.1-2).
mkdir -p "$RESULTS/step-7"
step 7 "$DPAA2_VERIFY" drive --trace models/board/V-TIERC-S2-1/vtiercs2_dprtc_destroy.itf.json --southbound-route dprtc=portal --transcript "$RESULTS/step-7/transcript.jsonl" --journal "$RESULTS/step-7/journal.json"
grep -q '^outcome: Completed;' "$RESULTS/step-7-out.txt"; verdict 7 $? "the portal destroyed dprtc.0"
# Nothing but this read-back and the closing reboot follows the destroy.
step 8 restool dprc show dprc.1
if grep -q '^dprtc[.]0' "$RESULTS/step-8-out.txt"; then
  echo "FAIL step 8: dprtc.0 still listed after the destroy" >&2
else
  echo "PASS step 8: dprtc.0 reads back absent"
fi

echo "suite V-TIERC-S2-1 complete"
echo "REBOOT NOW: the closing reboot restores the DPL-born dprtc.0 (V-DPRTC-3's verified recovery direction). After boot, run:"
echo "  $DPAA2_VERIFY drive --probes models/board/V-TIERC-S2-1/postboot.probes.json --transcript $RESULTS/postboot.jsonl"
