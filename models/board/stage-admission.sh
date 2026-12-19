#!/bin/sh
# script: stage-admission
# class: mutating-staging  (creates bare root spares only; the closing reboot reclaims them)
# HAND-AUTHORED — not emitted by dpaa2-verify. Edit this file directly.
#
# Admission staging for drawing intents on the tight reference board (mc-portal-backend
# task 8.2, bead dpaa2-controlplane-lah.30). The reference board's census free headroom
# sits below what the suite intents draw (V-MVP-1: dpbp draw=2 vs free=1, dpcon draw=32
# vs free=16), so admission refuses them at planning time. The script reads the admission
# table of the intent's `intent plan` and, for each refused row, creates exactly
# draw-headroom bare unlabeled spares in the root container, then re-reads the plan to
# prove admission now admits every drawn budget. The table's rows are
# `<scope> <family> <needed> <free> <verdict>`: a root row (scope dprc.1) is the census, the
# board row (scope board) the MC-global ledger; a row's needed is its draw and its free its
# headroom. The plan captures keep their dry-run-<tag> file names. It scripts the manual
# OPERATOR PREREQUISITE paragraph in models/board/V-ROLLBACK-1/V-ROLLBACK-1.sh's header,
# its predecessor.
#
# Under the one-label law a bare (unlabeled) root object is foreign, so prune never
# touches these spares. The script mutates the root container only, issues creates only,
# never a destroy, and never touches a labeled or child object.
#
# NO teardown trap and NO cleanup, on purpose: the spares must outlive this script for
# the suite run that follows. The sitting's closing reboot reclaims them through the
# DPL restore (ADR-0020).
#
# Stageable families and their create invocations:
#   dpbp  -> restool dpbp create
#   dpcon -> restool dpcon create --num-priorities=2  (a bare dpcon create refuses; V-CEIL-1)
#   dpmcp -> restool dpmcp create
# Any other refused row (a board-wide row, a child container's row, an unknown family)
# stops the script before any create.
#
# Margins (optional `family=+N` arguments) raise a stageable family's target from draw to
# draw+N, refused row or not, because V-ROLLBACK-1's drain writer needs free headroom
# strictly above the draw (the OPERATOR PREREQUISITE in V-ROLLBACK-1.sh's header).
#
# Global tightening (optional `global-dpbp=~N`, N in 1..8, "tighten to") brings the
# MC-global bp row DOWN to just above the draw. V-ROLLBACK-1's writer must drain
# NEEDED = global free - draw inside the run window, so that row has to sit only a
# handful above the draw; rev 5 proved 34 drains coverable and 59 not
# (results/V-ROLLBACK-1-rev5, bead dpaa2-controlplane-lah.30). After the census staging
# and margins, a mid plan reads the board-wide dpbp row (draw D, headroom H) and the script
# creates H-(D+N) more bare root dpbp spares; each draws one global bp unit (V-CEIL-1,
# V-DPRC-7). The final plan must read the global headroom in draw+1..draw+N. These
# spares lift the census dpbp row far above its draw, which is harmless: admission
# refuses a shortfall, never a surplus. Only `global-dpbp` is supported.
#
# OPERATOR, READ FIRST:
#   - Run as root (restool and dpaa2ctl both need the MC portal; docs/baseline/mc-ioctl-policy.md).
#   - Usage: stage-admission.sh <results-dir> <intent.toml> [family=+N ...] [global-dpbp=~N]
#     e.g.   stage-admission.sh results/stage-vrollback intent-overcommit.toml dpbp=+1 global-dpbp=~2
#   - Run it from the checkout root so target/{release,debug}/dpaa2ctl resolves, or
#     pre-set DPAA2CTL.
#   - Exit 0: admission admits every drawn budget and every margin target is met
#     (already, or after staging), and a requested tightening reads in range. Exit 1: an
#     unstageable refused row or margin, a margin family with no admission row, a
#     shortfall that survives staging, or a global row outside draw+1..draw+N.
#   - Board-validated: it ran as the archived staging leg of the V-MVP-1 rev-7 sitting
#     (2026-11-28, record results/stage-admission-vmvp1-rev7; verdict row in
#     models/board/README.md V-MVP-1). The nested-command rewrite (nested-cli task 5.10)
#     is checked offline only (sh -n, shellcheck, crates/dpaa2-cli/tests/suites/staging.rs).
set -eu
USAGE="usage: $0 <results-dir> <intent.toml> [family=+N ...] [global-dpbp=~N]"
RESULTS="${1:?$USAGE}"
INTENT="${2:?$USAGE}"
shift 2
case "$RESULTS" in /*) ;; *) RESULTS="$PWD/$RESULTS" ;; esac
mkdir -p "$RESULTS"
LOG="$RESULTS/staging.log"
: > "$LOG"

# The cap bounds the creates per family so a parse bug can never spin (V-DPCON-2's cap).
CAP=64

# Margins: validated before anything touches the board.
MARGINS=""
TIGHT=""
for arg in "$@"; do
  case "$arg" in
    global-dpbp=~*)
      TIGHT=${arg#global-dpbp=~}
      case "$TIGHT" in ''|*[!0-9]*) echo "cannot stage this margin: $arg" | tee -a "$LOG" >&2; exit 1 ;; esac
      [ "$TIGHT" -ge 1 ] && [ "$TIGHT" -le 8 ] || { echo "cannot stage this margin: $arg" | tee -a "$LOG" >&2; exit 1; }
      continue ;;
  esac
  n=${arg#*=+}
  case "$arg" in dpbp=+*|dpcon=+*|dpmcp=+*) ;; *) n="" ;; esac
  case "$n" in ''|*[!0-9]*) echo "cannot stage this margin: $arg" | tee -a "$LOG" >&2; exit 1 ;; esac
  [ "$n" -ge 1 ] && [ "$n" -le "$CAP" ] || { echo "cannot stage this margin: $arg" | tee -a "$LOG" >&2; exit 1; }
  MARGINS="$MARGINS ${arg%%=*}=$n"
done
# margin <family>: the family's margin N, 0 when none was given.
margin() {
  for kv in $MARGINS; do case "$kv" in "$1="*) echo "${kv#*=}"; return ;; esac; done
  echo 0
}

[ "$(id -u)" = 0 ] || { echo "refusing: run as root" >&2; exit 1; }
command -v restool >/dev/null 2>&1 || { echo "refusing: restool not found" >&2; exit 1; }
[ -r "$INTENT" ] || { echo "refusing: intent not readable: $INTENT" >&2; exit 1; }

# --- dpaa2ctl from this checkout's build output (ADR-0003 §2) ---
# Same resolution as the suites (models/board/V-ROLLBACK-1/V-ROLLBACK-1.sh).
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

# dry_run <tag>: save the plan's stdout, stderr, and exit code as dry-run-<tag>.*
dry_run() {
  rc=0
  "$DPAA2CTL" --config "$INTENT" intent plan > "$RESULTS/dry-run-$1.out" 2> "$RESULTS/dry-run-$1.err" || rc=$?
  echo "$rc" > "$RESULTS/dry-run-$1.exit"
}

# refused <file>: the refused rows of the plan's admission table (a row's last field is
# its verdict), the precondition gate of models/board/V-HAL-1/V-HAL-1.sh.
refused() {
  awk '/^admission: / { a = 1; next } a && !/^  / { a = 0 } a && $NF == "refused"' "$1"
}

# row_of <file> <family>: the family's root census row, any verdict (same table bounds).
row_of() {
  awk -v f="$2" '/^admission: / { a = 1; next } a && !/^  / { a = 0 } a && $1 == "dprc.1" && $2 == f { print; exit }' "$1"
}

# global_row <file>: the board-wide dpbp admission row.
global_row() {
  awk '/^admission: / { a = 1; next } a && !/^  / { a = 0 } a && $1 == "board" && $2 == "dpbp" { print; exit }' "$1"
}

# fields <row>: set fam/draw/head from a `<scope> <family> <needed> <free> <verdict>` row,
# or fail when a count is not a number (an `unknown` free).
fields() {
  # shellcheck disable=SC2086 # split the row into its fields
  set -- $1
  [ "$#" -eq 5 ] || return 1
  fam=$2; draw=$3; head=$4
  case "$draw$head" in ''|*[!0-9]*) return 1 ;; esac
}

dry_run before
REFUSED="$(refused "$RESULTS/dry-run-before.out")"

# Validate every refused row before the first create: one unstageable row stages nothing.
BAD=0
while IFS= read -r row; do
  [ -n "$row" ] || continue
  # shellcheck disable=SC2086 # split the row into its fields
  set -- $row
  case "$1 $2" in "dprc.1 dpbp"|"dprc.1 dpcon"|"dprc.1 dpmcp") fields "$row" && continue ;; esac
  echo "cannot stage this row: $row" | tee -a "$LOG" >&2; BAD=1
done <<EOF
$REFUSED
EOF
[ "$BAD" = 0 ] || exit 1

# Plan: per family, target = draw + margin, for every refused or margined family.
PLAN=""
for f in dpbp dpcon dpmcp; do
  m=$(margin "$f")
  is_refused=0
  printf '%s\n' "$REFUSED" | awk -v f="$f" '$1 == "dprc.1" && $2 == f { found = 1 } END { exit !found }' && is_refused=1
  [ "$is_refused" = 1 ] || [ "$m" -gt 0 ] || continue
  row="$(row_of "$RESULTS/dry-run-before.out" "$f")"
  [ -n "$row" ] || { echo "refusing: margin family $f has no admission row in dry-run-before.out" | tee -a "$LOG" >&2; exit 1; }
  fields "$row" || { echo "cannot stage this row: $row" | tee -a "$LOG" >&2; exit 1; }
  target=$((draw + m)); need=$((target - head))
  [ "$m" = 0 ] || echo "margin target: $f draw=$draw +$m -> $target (headroom=$head)" >> "$LOG"
  [ "$need" -gt 0 ] || continue
  [ "$need" -le "$CAP" ] || { echo "refusing: $f needs $need spares, above the cap of $CAP: $row" | tee -a "$LOG" >&2; exit 1; }
  PLAN="$PLAN $f:$need:$head:$target"
done

if [ -z "$PLAN" ] && [ -z "$TIGHT" ]; then
  echo "already staged: admission admits every drawn budget${MARGINS:+ and every margin target is met}" | tee -a "$LOG"
  exit 0
fi

# Create the planned bare root spares, one restool call at a time.
SUMMARY=""
for p in $PLAN; do
  IFS=: read -r fam need head target <<EOF
$p
EOF
  case "$fam" in dpcon) opts="--num-priorities=2" ;; *) opts="" ;; esac
  i=0
  while [ "$i" -lt "$need" ]; do
    echo "+ restool $fam create $opts" >> "$LOG"
    # shellcheck disable=SC2086 # opts is empty or one flag
    restool "$fam" create $opts >> "$LOG" 2>&1 || { echo "refusing: restool $fam create failed (see $LOG)" >&2; exit 1; }
    i=$((i + 1))
  done
  SUMMARY="${SUMMARY:+$SUMMARY, }$fam +$need ($head->$target)"
done

# Global tightening, read from the mid render so the census creates above are counted.
if [ -n "$TIGHT" ]; then
  dry_run mid
  row="$(global_row "$RESULTS/dry-run-mid.out")"
  fields "$row" || { echo "refusing: no parsable board-wide dpbp row in dry-run-mid.out: $row" | tee -a "$LOG" >&2; exit 1; }
  MID_HEAD=$head
  need=$((head - draw - TIGHT))
  echo "tighten target: mc-global dpbp draw=$draw +$TIGHT -> $((draw + TIGHT)) (headroom=$head)" >> "$LOG"
  if [ "$need" -gt 0 ]; then
    [ "$need" -le "$CAP" ] || { echo "refusing: mc-global dpbp needs $need spares, above the cap of $CAP: $row" | tee -a "$LOG" >&2; exit 1; }
    i=0
    while [ "$i" -lt "$need" ]; do
      echo "+ restool dpbp create" >> "$LOG"
      restool dpbp create >> "$LOG" 2>&1 || { echo "refusing: restool dpbp create failed (see $LOG)" >&2; exit 1; }
      i=$((i + 1))
    done
  fi
fi

dry_run after
LEFT="$(refused "$RESULTS/dry-run-after.out")"
if [ -n "$LEFT" ]; then
  { echo "staging incomplete: admission still refuses:"; echo "$LEFT"; } | tee -a "$LOG" >&2
  exit 1
fi
for kv in $MARGINS; do
  f=${kv%%=*}; m=${kv#*=}
  row="$(row_of "$RESULTS/dry-run-after.out" "$f")"
  [ -n "$row" ] || { echo "refusing: margin family $f has no admission row in dry-run-after.out" | tee -a "$LOG" >&2; exit 1; }
  fields "$row" || { echo "refusing: margin family $f row unparsable: $row" | tee -a "$LOG" >&2; exit 1; }
  [ "$head" -ge $((draw + m)) ] || { echo "staging incomplete: $f headroom=$head below draw+$m=$((draw + m))" | tee -a "$LOG" >&2; exit 1; }
done
VERDICT="${SUMMARY:+staged: $SUMMARY}"
if [ -n "$TIGHT" ]; then
  row="$(global_row "$RESULTS/dry-run-after.out")"
  fields "$row" || { echo "refusing: no parsable board-wide dpbp row in dry-run-after.out: $row" | tee -a "$LOG" >&2; exit 1; }
  # Strictly above the draw: the writer must still have something to take. Nothing is destroyed.
  [ "$head" -ge $((draw + 1)) ] || { echo "REFUSING: mc-global dpbp headroom=$head not above draw=$draw; the writer has nothing to take (spares left standing)" | tee -a "$LOG" >&2; exit 1; }
  [ "$head" -le $((draw + TIGHT)) ] || { echo "staging incomplete: mc-global dpbp headroom=$head above draw+$TIGHT=$((draw + TIGHT))" | tee -a "$LOG" >&2; exit 1; }
  VERDICT="${VERDICT:+$VERDICT; }tightened: mc-global dpbp $MID_HEAD->$head (draw=$draw +$TIGHT)"
fi
echo "$VERDICT" | tee -a "$LOG"
