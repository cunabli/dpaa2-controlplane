#!/bin/sh
# suite: V-CLI-S1-1
# class: sitting driver  (runs the suites and their staging; never reboots)
# HAND-AUTHORED — not emitted by dpaa2-verify. The slots run other suites' scripts, not
# model-trace restool verbs, so there is no generator to regenerate from. Edit directly.
# rev: 1 (nested-cli task 5.10): every suite that speaks the nested commands, in eight slots.
#
# The nested-CLI S1 sitting (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51): every
# suite that speaks the nested commands, in eight slots placed around the reboots the
# suites' headers ask for. Slot 8 re-runs V-DPDMUX-4 at rev 3 after slot 3's rev 2 failed;
# slots 4 and 6 stage admission because V-DPMAC-3 rev 2 was refused unstaged. The operator
# runs one slot per invocation, as root, from the repo root on the board:
#   sh models/board/V-CLI-S1-1/V-CLI-S1-1.sh <slot>
# A slot runs its staging (models/board/stage-admission.sh) when it has one, then its
# suites in order, each as `sh models/board/<suite>/<suite>.sh results/<suite>-rev<N>`.
# Each act's stdout and stderr also go to results/V-CLI-S1-1-rev1/slot<N>/<act>.log. An act
# fails on a non-zero exit or on any log line starting with FAIL, since several suites print
# FAIL and still exit 0; the slot stops at the first failed act. Every act's exit code, PASS
# and FAIL line counts and results dir go to
# results/V-CLI-S1-1-rev1/slot<N>/record.txt, and a slot that completes leaves
# results/V-CLI-S1-1-rev1/slot<N>/done. A slot refuses to start without the previous slot's
# done marker, refuses to run again once it has its own, and refuses any suite or staging
# results dir that already exists: a re-run of a suite is a new revision. A stopped slot (its
# record dir without done) may run again: the earlier record.txt and act logs move to
# slot<N>/attempt<K>/ (the next free K) and the new attempt writes fresh. The script never
# reboots; it ends by saying what to do next, after slot 8 the archive command naming every
# results dir the slot records list, earlier attempts included.
# The slot table is checked offline by crates/dpaa2-verify/tests/sitting_slots.rs.
set -u

SLOTS=8
# SITTING: the sitting's own results dir, holding one record dir per slot.
SITTING="V-CLI-S1-1-rev1"

# slot_table N: SUITES (each <suite>:<rev>, in run order) and STAGE (the intent and margins
# stage-admission.sh stages after the previous reboot, empty for none) of slot N.
slot_table() {
  case "$1" in
    1) SUITES="V-FIT-1:3 V-SHOW-1:1 V-DPRC-9:2 V-ADMIT-1:2 V-HAL-1:2"; STAGE="" ;;
    2) SUITES="V-ROLLBACK-1:12"; STAGE="models/board/V-ROLLBACK-1/intent-overcommit.toml dpbp=+1 global-dpbp=~2" ;;
    3) SUITES="V-DPDMUX-4:2"; STAGE="models/board/V-DPDMUX-4/intent-shared-uplink.toml" ;;
    4) SUITES="V-DPMAC-3:3"; STAGE="models/board/V-DPMAC-3/intent-a.toml" ;;
    5) SUITES="V-POOL-6:8"; STAGE="models/board/V-POOL-6/intent-a.toml" ;;
    6) SUITES="V-DPSW-5:8"; STAGE="models/board/V-DPSW-5/intent-a.toml" ;;
    7) SUITES="V-MVP-1:8"; STAGE="models/board/V-MVP-1/intent.toml" ;;
    8) SUITES="V-DPDMUX-4:3"; STAGE="models/board/V-DPDMUX-4/intent-shared-uplink.toml" ;;
    *) return 1 ;;
  esac
}

# stage_dir SUITE REV: the staging results dir of the slot's suite (results/stage-admission-vmvp1-rev7 style).
stage_dir() { echo "stage-admission-$(echo "$1" | tr -d - | tr '[:upper:]' '[:lower:]')-rev$2"; }

# slot_dirs N: every results dir name slot N writes, the slot record first.
slot_dirs() {
  slot_table "$1"
  echo "$SITTING/slot$1"
  for entry in $SUITES; do
    [ -z "$STAGE" ] || stage_dir "${entry%%:*}" "${entry#*:}"
    echo "${entry%%:*}-rev${entry#*:}"
  done
}

SLOT="${1:-}"
case "$SLOT" in [1-8]) ;; *) echo "usage: $0 <slot 1-$SLOTS>" >&2; exit 2 ;; esac
[ -d models/board ] || { echo "refusing: run from the repo root (models/board/ missing)" >&2; exit 1; }
[ "$(id -u)" = 0 ] || { echo "refusing: run as root" >&2; exit 1; }

# --- dpaa2ctl from this checkout's build output, as every suite resolves it (ADR-0003 §2) ---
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

PREV="results/$SITTING/slot$((SLOT - 1))/done"
if [ "$SLOT" -gt 1 ] && [ ! -f "$PREV" ]; then
  echo "refusing: slot $((SLOT - 1)) has not completed ($PREV missing); run it first" >&2
  exit 1
fi
[ ! -f "results/$SITTING/slot$SLOT/done" ] || { echo "refusing: slot $SLOT already completed (results/$SITTING/slot$SLOT/done)" >&2; exit 1; }
for d in $(slot_dirs "$SLOT" | tail -n +2); do
  [ ! -e "results/$d" ] || { echo "refusing: results/$d already exists; a re-run of a suite is a new revision" >&2; exit 1; }
done

REC="results/$SITTING/slot$SLOT"
# A stopped slot runs again: its earlier record and act logs move to the next free attempt<K>/.
if [ -e "$REC/record.txt" ]; then
  k=1
  while [ -e "$REC/attempt$k" ]; do k=$((k + 1)); done
  mkdir "$REC/attempt$k" || exit 1
  for f in "$REC/record.txt" "$REC"/*.log; do
    [ ! -e "$f" ] || mv "$f" "$REC/attempt$k/" || exit 1
  done
  echo "slot $SLOT runs again; the earlier attempt is kept in $REC/attempt$k"
fi
mkdir -p "$REC"
{
  echo "slot: $SLOT"
  echo "started: $(date -u +%FT%TZ)"
  echo "git rev: $(git rev-parse HEAD 2>/dev/null || echo unknown)"
  echo "dpaa2ctl: $DPAA2CTL $(sha256sum "$DPAA2CTL" 2>/dev/null | cut -d' ' -f1)"
} > "$REC/record.txt"

# act NAME DIR cmd...: run one act with its stdout and stderr shown and kept in
# $REC/NAME.log (stdin stays on the terminal for V-DPSW-5's prompt), record its exit and
# PASS/FAIL line counts, and stop the slot on a non-zero exit or any FAIL line.
act() {
  act_name="$1"; act_dir="$2"; shift 2
  act_log="$REC/$act_name.log"
  echo "== slot $SLOT: $act_name -> results/$act_dir (log $act_log)"
  # A FIFO keeps the act's own exit code; a pipe into tee would report tee's.
  fifo="$REC/.act.fifo"
  rm -f "$fifo"; mkfifo "$fifo" || exit 1
  tee "$act_log" < "$fifo" &
  tee_pid=$!
  "$@" > "$fifo" 2>&1
  rc=$?
  wait "$tee_pid"
  rm -f "$fifo"
  pass=$(grep -c '^PASS[ :]' "$act_log")
  fail=$(grep -c '^FAIL[ :]' "$act_log")
  echo "$act_name exit $rc pass $pass fail $fail results/$act_dir" >> "$REC/record.txt"
  [ "$rc" = 0 ] && [ "$fail" = 0 ] && return 0
  echo
  if [ "$rc" = 0 ]; then
    echo "Slot $SLOT stopped: $act_name exited 0 but printed $fail FAIL line(s) ($act_log)."
  else
    echo "Slot $SLOT stopped: $act_name exited $rc."
  fi
  echo "Stop the sitting here. Do not run slot $((SLOT + 1)). Keep the board as it is and bring back"
  echo "results/$act_dir and $REC for triage."
  exit 1
}

slot_table "$SLOT"
if [ "$SLOT" = 6 ]; then
  echo "V-DPSW-5 needs you at this terminal: at its traffic step it asks you to send the"
  echo "peer's broadcast burst on dpmac.7, then press enter."
fi
HAL_DIR=""
for entry in $SUITES; do
  suite="${entry%%:*}"; rev="${entry#*:}"; dir="$suite-rev$rev"
  if [ -n "$STAGE" ]; then
    sdir="$(stage_dir "$suite" "$rev")"
    # shellcheck disable=SC2086 # STAGE is the intent then its margins, one word each
    act stage-admission "$sdir" sh models/board/stage-admission.sh "results/$sdir" $STAGE
  fi
  act "$suite" "$dir" sh "models/board/$suite/$suite.sh" "results/$dir"
  [ "$suite" != V-HAL-1 ] || HAL_DIR="results/$dir"
done
if [ "$SLOT" = 1 ]; then
  if [ -s "$HAL_DIR/step-7-added.txt" ]; then
    echo "residue: yes ($HAL_DIR/step-7-added.txt)" >> "$REC/record.txt"
  else
    echo "residue: no" >> "$REC/record.txt"
  fi
fi
echo "finished: $(date -u +%FT%TZ)" >> "$REC/record.txt"
: > "$REC/done"

echo
echo "Slot $SLOT complete; record in $REC/record.txt."
if [ "$SLOT" = 6 ]; then
  echo "Look at V-DPSW-5's step-2 admission table in results/V-DPSW-5-rev8/step-2-out.txt."
fi
if [ "$SLOT" = 1 ]; then
  if grep -q '^residue: yes' "$REC/record.txt"; then
    echo "V-HAL-1 reported RESIDUE. Reboot the board, then run: sh $0 2"
  else
    echo "No reboot needed. Next run: sh $0 2"
  fi
elif [ "$SLOT" -lt "$SLOTS" ]; then
  echo "Reboot the board, then run: sh $0 $((SLOT + 1))"
else
  # Every results dir an act recorded, earlier attempts' failed dirs included.
  ALL=" $SITTING"
  n=1
  while [ "$n" -le "$SLOTS" ]; do
    for d in $(cat "results/$SITTING/slot$n"/attempt*/record.txt "results/$SITTING/slot$n/record.txt" 2>/dev/null |
      awk '/ exit / && $NF ~ /^results\// { sub(/^results\//, "", $NF); print $NF }'); do
      case " $ALL " in *" $d "*) ;; *) ALL="$ALL $d" ;; esac
    done
    n=$((n + 1))
  done
  echo "The sitting is complete. Reboot the board, then archive the evidence from the repo root:"
  echo "  scripts/archive-board-evidence.sh nested-cli-s1$ALL"
fi
