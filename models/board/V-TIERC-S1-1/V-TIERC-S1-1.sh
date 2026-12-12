#!/bin/sh
# suite: V-TIERC-S1-1
# class: object-lifecycle-only  (no reboot; the suite closes census-clean)
# HAND-AUTHORED — not emitted by dpaa2-verify. The steps are `dpaa2-verify livediff`
# passes, not model-trace restool verbs, so there is no generator to regenerate from.
# Edit directly.
#
# The tier-c-families S1 sitting (task 6.1; design D5): one live differential per
# lifecycle-class tier-C family, restool baseline against the portal candidate, every
# driven create carrying its CUE-pinned operands (--shaped-create;
# data/dpaa2/lx2160a/operands.cue). The dpdbg pass adds the recreate probe: after each
# leg's walk, a second dpdbg create through that leg's own backend must refuse while the
# leg's singleton is alive. The tap banks whatever MC status it refuses with; nothing
# here pins it (tier-c-families design D6: the 0x8 calibration the sitting owes
# tier-c-families task 6.3).
#
# The dpdbg trace is create-only (models/board/V-TIERC-S1-1/vtiercs1_dpdbg.qnt): the
# recreate probe needs the singleton alive at walk end, and an unattended walk aborts on
# any later step naming the dpdbg. Each leg's teardown destroys it.
#
# OPERATOR, READ FIRST:
#   - Run as root (docs/baseline/mc-ioctl-policy.md); bpftrace must be present, since
#     livediff runs every leg under the capture tap. BPFTRACE overrides its binary.
#   - Usage: V-TIERC-S1-1.sh <results-dir>, from this checkout. DPAA2_VERIFY overrides
#     the dpaa2-verify binary (default target/release, then target/debug).
#   - Step 0 is a census-clean PRECONDITION: a dpci, dpdcei, dpdmai or dpdbg already in
#     dprc.1 stops the suite with exit 2 (a skip, distinct from a FAIL). A stray
#     ls-debug-era dpdbg.0 would alias the second-create refusal
#     (tier-c-families design D5); destroy the stray and re-run.
#   - No reboot anywhere. Step 5 re-reads dprc.1 and must find none of the four
#     families.
#   - Board validation is pending this sitting (tier-c-families task 6.2): the script
#     was checked offline only (sh -n, shellcheck,
#     crates/dpaa2-verify/tests/lifecycle_families_preflight.rs).
set -u
RESULTS="${1:?usage: $0 <results-dir>}"
case "$RESULTS" in /*) ;; *) RESULTS="$PWD/$RESULTS" ;; esac
mkdir -p "$RESULTS"

# --- harness library (bead dpaa2-controlplane-bhd): kernel-log window, safety self-check ---
# Sourced before the repo-root cd, so the library's self-check still reads "$0".
# shellcheck disable=SC2034 # KMSG is read by the sourced library
KMSG="dpaa2-verify V-TIERC-S1-1 pid $$"
LIB="$(dirname "$0")/../harness-lib.sh"
[ -r "$LIB" ] || { echo "refusing: harness library missing: $LIB (copy models/board/harness-lib.sh with the suite)" >&2; exit 1; }
# shellcheck source=../harness-lib.sh
. "$LIB"
trap save_dmesg EXIT

# --- repo-root cd (ADR-0003 §2): the livediff traces are named from the repo root ---
SELF="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
cd "$(dirname "$SELF")/../../.." || { echo "refusing: cannot reach the repo root from $SELF" >&2; exit 1; }
for t in models/board/V-DPCI-1/vdpci1.itf.json \
  models/board/V-LIFE-DPDCEI-1/vlife_dpdcei1.itf.json \
  models/board/V-LIFE-DPDMAI-1/vlife_dpdmai1.itf.json \
  models/board/V-TIERC-S1-1/vtiercs1_dpdbg.itf.json; do
  [ -f "$t" ] || { echo "refusing: not the repo root ($t missing); run this script from its checkout" >&2; exit 1; }
done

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

# step N: echo, run, tee stdout to step-N-out.txt, keep stderr and the exit code.
step() { n="$1"; shift; echo "+ $*"; "$@" 2>"$RESULTS/step-$n-err.txt" | tee "$RESULTS/step-$n-out.txt"; }

# --- step 0: census-clean PRECONDITION (tier-c-families design D5) ---
step 0 restool dprc show dprc.1
[ -s "$RESULTS/step-0-out.txt" ] || { echo "refusing: dprc.1 census unreadable" >&2; exit 1; }
stray=""
if grep -q '^dpci[.]' "$RESULTS/step-0-out.txt"; then stray="$stray dpci"; fi
if grep -q '^dpdcei[.]' "$RESULTS/step-0-out.txt"; then stray="$stray dpdcei"; fi
if grep -q '^dpdmai[.]' "$RESULTS/step-0-out.txt"; then stray="$stray dpdmai"; fi
if grep -q '^dpdbg[.]' "$RESULTS/step-0-out.txt"; then stray="$stray dpdbg"; fi
if [ -n "$stray" ]; then
  {
    echo "PRECONDITION NOT MET: dprc.1 already holds tier-C residue:$stray"
    echo "A stray dpdbg.0 would alias the recreate probe's refusal (tier-c-families design D5). Destroy the residue and re-run."
    echo "suite V-TIERC-S1-1 not run: census not clean"
  } | tee "$RESULTS/step-0-precondition.txt"
  exit 2
fi
echo "PASS step 0: dprc.1 holds no dpci, dpdcei, dpdmai or dpdbg"

# --- steps 1-4: one live differential per family ---
# A pass prints `verdict: Equal; referee: clean; …` or `verdict: SettleWindow; referee:
# clean; …` (run_livediff in crates/dpaa2-verify/src/main.rs). Each pass writes into its
# own directory, since livediff keeps its tap corpora and dmesg beside the transcript.
livediff() {
  n="$1"; shift
  mkdir -p "$RESULTS/step-$n"
  step "$n" "$DPAA2_VERIFY" livediff --class lifecycle --transcript "$RESULTS/step-$n/transcript.jsonl" "$@"
}
failed=0
# verdict N ok label: PASS iff the step's verdict grep matched (ok = 0); a FAIL fails the suite.
verdict() { if [ "$2" = 0 ]; then echo "PASS step $1: $3"; else echo "FAIL step $1: $3" >&2; failed=1; fi; }

livediff 1 --trace models/board/V-DPCI-1/vdpci1.itf.json --route dpci=portal --shaped-create dpci
grep -qE '^verdict: (Equal|SettleWindow); referee: clean;' "$RESULTS/step-1-out.txt"; verdict 1 $? "dpci restool and portal legs agree"
livediff 2 --trace models/board/V-LIFE-DPDCEI-1/vlife_dpdcei1.itf.json --route dpdcei=portal --shaped-create dpdcei
grep -qE '^verdict: (Equal|SettleWindow); referee: clean;' "$RESULTS/step-2-out.txt"; verdict 2 $? "dpdcei restool and portal legs agree"
livediff 3 --trace models/board/V-LIFE-DPDMAI-1/vlife_dpdmai1.itf.json --route dpdmai=portal --shaped-create dpdmai
grep -qE '^verdict: (Equal|SettleWindow); referee: clean;' "$RESULTS/step-3-out.txt"; verdict 3 $? "dpdmai restool and portal legs agree"
livediff 4 --trace models/board/V-TIERC-S1-1/vtiercs1_dpdbg.itf.json --route dpdbg=portal --shaped-create dpdbg --recreate-probe dpdbg
grep -qE '^verdict: (Equal|SettleWindow); referee: clean;' "$RESULTS/step-4-out.txt"; verdict 4 $? "dpdbg legs agree and both refuse the second create"

# --- step 5: closing census, the suite leaves dprc.1 as it found it ---
step 5 restool dprc show dprc.1
left=""
if grep -q '^dpci[.]' "$RESULTS/step-5-out.txt"; then left="$left dpci"; fi
if grep -q '^dpdcei[.]' "$RESULTS/step-5-out.txt"; then left="$left dpdcei"; fi
if grep -q '^dpdmai[.]' "$RESULTS/step-5-out.txt"; then left="$left dpdmai"; fi
if grep -q '^dpdbg[.]' "$RESULTS/step-5-out.txt"; then left="$left dpdbg"; fi
if [ -n "$left" ]; then
  echo "FAIL step 5: dprc.1 keeps tier-C residue:$left" >&2
  failed=1
else
  echo "PASS step 5: dprc.1 census clean of the four families"
fi

echo "suite V-TIERC-S1-1 complete"
exit "$failed"
