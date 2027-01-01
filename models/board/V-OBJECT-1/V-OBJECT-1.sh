#!/bin/sh
# suite: V-OBJECT-1
# class: object-lifecycle-only  (unwired dpmac.4, dpmac.5 and dpmac.6 only; never asserted link-up)
# HAND-AUTHORED — not emitted by dpaa2-verify. The steps are `dpaa2ctl object <family> <verb>`
# invocations, not model-trace restool verbs, so there is no generator to regenerate from.
# Edit directly.
# rev: 1 (object-mutations task 4.1.1)
#
# The object verbs on an LX2160A board (object-mutations task 4.1.1, bead
# dpaa2-controlplane-zkxr.78). Part 1 builds a scratch child container and creates, labels,
# plugs, connects and destroys one object of each leaf family in it, with the first board
# show of a dpdcei and a dpdmai. Root work runs from Part 2 on, after the child work
# (ADR-0003 section 6). Part 2 moves a buffer pool born in the root through a second child and
# back, hands that child to each driver, then destroys both. Part 3 stays in the root: the
# refusals of the kernel's boot-only drivers, a dpni, a dpsw and a dpdmux on the unwired ports,
# the debug object, one command portal, and the clock last of all. Every step is one command,
# judged by its exit code and a read-back that must agree. The board mutates only through
# dpaa2ctl. Checked offline by crates/dpaa2-cli/tests/suites/object.rs.
# Step N is item x 100 + the command's ordinal in its item; steps 1-3 run before the items,
# steps 1601-1602 after; each writes step-N-out.txt, step-N-err.txt and step-N-exit.txt.
#
# OPERATOR, READ FIRST:
#   - Run as root, from a fresh boot (the MC portal /dev/dprc.1 is 0600 root:root, V-DPRC-4).
#     DPAA2CTL overrides the binary (default target/release, then target/debug).
#   - REBOOT after the run: the destroyed command portal returns to the MC only at boot, and
#     the clock step unbinds, destroys and recreates the boot clock.
#   - Ports: dpmac.6 carries one dpni connect, dpmac.5 one switch connect and dpmac.4 one
#     demux connect; all three are unwired, and each edge is broken again.
#   - A RECORD line is a step whose board answer is not on record yet: it passes when the exit
#     code and the read-back agree, and says which of the two answers the board gave. It fails
#     only when they disagree.
#   - A NOTE line records an observation that no step judges; it never fails the suite.
set -u
RESULTS="${1:?usage: $0 <results-dir>}"
case "$RESULTS" in /*) ;; *) RESULTS="$PWD/$RESULTS" ;; esac
mkdir -p "$RESULTS"

# --- harness library (bead dpaa2-controlplane-bhd): kernel-log window, safety self-check ---
# Sourced before the repo-root cd, so the library's self-check still reads "$0".
# shellcheck disable=SC2034 # KMSG is read by the sourced library
KMSG="dpaa2-verify V-OBJECT-1 pid $$"
LIB="$(dirname "$0")/../harness-lib.sh"
[ -r "$LIB" ] || { echo "refusing: harness library missing: $LIB (copy models/board/harness-lib.sh with the suite)" >&2; exit 1; }
# shellcheck source=../harness-lib.sh
. "$LIB"

# --- repo-root cd (ADR-0003 section 2) ---
SELF="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
cd "$(dirname "$SELF")/../../.." || { echo "refusing: cannot reach the repo root from $SELF" >&2; exit 1; }
[ -f models/board/V-OBJECT-1/V-OBJECT-1.sh ] || { echo "refusing: not the repo root (models/board/V-OBJECT-1/V-OBJECT-1.sh missing); run this script from its checkout" >&2; exit 1; }
# shellcheck source=../residents.sh
. models/board/residents.sh

# --- dpaa2ctl from this checkout's build output (ADR-0003 section 2) ---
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

# --- preconditions: root and the reference kernel (ADR-0003 section 2) ---
# The firmware half of the reference pair rides dpaa2ctl itself: opening the portal runs
# the GET_VERSION assertion, so the step-1 object listing refuses on a wrong MC.
[ "$(id -u)" = 0 ] || { echo "refusing: run as root" >&2; exit 1; }
kernel="$(uname -r)"
case "$kernel" in 6.6.52*) ;; *) echo "refusing: kernel is not 6.6.52: $kernel" >&2; exit 1 ;; esac

# This run replaces the harness library's, because this suite captures stdout per step.
# run N cmd...: echo, execute, capture stdout, stderr and the exit code.
run() { n="$1"; shift; echo "+ $*"; "$@" >"$RESULTS/step-$n-out.txt" 2>"$RESULTS/step-$n-err.txt"; echo $? > "$RESULTS/step-$n-exit.txt"; }
failed=0
# verdict N ok label: PASS iff ok = 0; a FAIL fails the suite.
verdict() { if [ "$2" = 0 ]; then echo "PASS step $1: $3"; else echo "FAIL step $1: $3" >&2; failed=1; fi; }
# code N: the exit code step N recorded.
code() { cat "$RESULTS/step-$1-exit.txt"; }
# expect N code label: PASS iff step N exited with that code.
expect() { rc=$(code "$1"); [ "$rc" = "$2" ]; verdict "$1" $? "$3 (exit $rc)"; }
# record N ok what: a RECORD step passes when its exit and its read-back agree (ok = 0).
record() { if [ "$2" = 0 ]; then echo "RECORD step $1: $3"; else echo "FAIL step $1: the exit and the read-back disagree: $3" >&2; failed=1; fi; }
# show N family id: the read-back of step N, the object's show, to step-N-show.txt.
show() { "$DPAA2CTL" object "$2" show "$3" > "$RESULTS/step-$1-show.txt" 2>&1; }
# list N family tag: a family's root listing, to step-N-<tag>.txt.
list() { "$DPAA2CTL" object "$2" list > "$RESULTS/step-$1-$3.txt" 2>&1; }
# reads N key value: whether step N's show reads that value on that key.
reads() { [ "$(sed -n "s/^$2: //p" "$RESULTS/step-$1-show.txt")" = "$3" ]; }
# created N: the id the create of step N answers in its JSON document.
created() { sed -n 's/^  "id": "\([^"]*\)",$/\1/p' "$RESULTS/step-$1-out.txt"; }

# --- EXIT trap: whatever still stands goes, newest first, through dpaa2ctl (ADR-0003 section 6) ---
# Each create puts its id in front of CREATED; each destroy that exits zero takes it out.
CREATED=""
keep() { [ -z "$1" ] || CREATED="$1 $CREATED"; }
forget() { rest=""; for o in $CREATED; do [ "$o" = "$1" ] || rest="$rest $o"; done; CREATED="$rest"; }
# gone N id: step N destroyed the object when it exited zero.
gone() { [ "$(code "$1")" != 0 ] || forget "$2"; }
on_exit() {
  for o in $CREATED; do
    f="${o%%.*}"
    # A connected, bound dpni is severed before its unbind (ADR-0008 section 8).
    [ "$f" != dpni ] || teardown_log "$DPAA2CTL" object dpni disconnect "$o"
    case "$f" in dpni | dpsw | dpdmux | dprtc | dprc) teardown_log "$DPAA2CTL" object "$f" unbind "$o" ;; esac
    # The unplug rung of harness-lib's teardown_obj: a plugged root object may be refused its destroy.
    [ "$f" = dprc ] || teardown_log "$DPAA2CTL" object dprc assign "$o" --plugged false
    teardown_log "$DPAA2CTL" object "$f" destroy "$o"
    sleep 2
  done
  save_dmesg
}
trap on_exit EXIT

# --- steps 1-3: the portal and its firmware, the residents, the census ---
run 1 "$DPAA2CTL" mc objects
[ "$(code 1)" = 0 ] || { echo "refusing: dpaa2ctl mc objects failed; the portal open or its firmware assertion refused (step-1-err.txt)" >&2; exit 1; }
echo "PASS step 1: dpaa2ctl lists the board's objects over the portal"
residents_pre || { echo "refusing: a boot resident is off its reference driver (residents-pre.txt); reboot first" >&2; exit 1; }
echo "PASS step 2: every boot resident sits on its reference driver"
run 3 env LC_ALL=C ls /sys/bus/fsl-mc/devices
expect 3 0 "pre-suite sysfs census"

# ===== PART 1: a scratch child container =====

# --- item 1: the child ---
run 101 "$DPAA2CTL" --format json object dprc create --label vobj1
expect 101 0 "the child is created"
CHILD="$(created 101)"; keep "$CHILD"
show 101 dprc "$CHILD"
grep -qE '^label: vobj1$' "$RESULTS/step-101-show.txt"; verdict 101 $? "${CHILD:-<none>} reads its label"

# --- item 2: one leaf of each family in the child, labelled then plugged ---
run 201 "$DPAA2CTL" --format json object dpbp create --label vobj1-bp --container "$CHILD"
expect 201 0 "a dpbp is created in the child"
BP="$(created 201)"; keep "$BP"
show 201 dpbp "$BP"
grep -qE '^label: vobj1-bp$' "$RESULTS/step-201-show.txt"; verdict 201 $? "${BP:-<none>} reads its label"
grep -qE '^plugged: yes$' "$RESULTS/step-201-show.txt"; verdict 201 $? "${BP:-<none>} reads plugged"
reads 201 container "$CHILD"; verdict 201 $? "${BP:-<none>} is held by the child"

run 202 "$DPAA2CTL" --format json object dpcon create --label vobj1-con --container "$CHILD"
expect 202 0 "a dpcon is created in the child"
CON="$(created 202)"; keep "$CON"
show 202 dpcon "$CON"
grep -qE '^label: vobj1-con$' "$RESULTS/step-202-show.txt"; verdict 202 $? "${CON:-<none>} reads its label"
grep -qE '^plugged: yes$' "$RESULTS/step-202-show.txt"; verdict 202 $? "${CON:-<none>} reads plugged"
reads 202 container "$CHILD"; verdict 202 $? "${CON:-<none>} is held by the child"

run 203 "$DPAA2CTL" --format json object dpio create --label vobj1-io --container "$CHILD"
expect 203 0 "a dpio is created in the child"
IO="$(created 203)"; keep "$IO"
show 203 dpio "$IO"
grep -qE '^label: vobj1-io$' "$RESULTS/step-203-show.txt"; verdict 203 $? "${IO:-<none>} reads its label"
grep -qE '^plugged: yes$' "$RESULTS/step-203-show.txt"; verdict 203 $? "${IO:-<none>} reads plugged"
reads 203 container "$CHILD"; verdict 203 $? "${IO:-<none>} is held by the child"

# Two queues at priorities 2,4, the pair V-LIFE-DPSECI-1 rev 2 created.
run 204 "$DPAA2CTL" --format json object dpseci create --label vobj1-sec --container "$CHILD" --num-queues 2 --tx-priorities 2,4
expect 204 0 "a dpseci is created in the child"
SEC="$(created 204)"; keep "$SEC"
show 204 dpseci "$SEC"
grep -qE '^label: vobj1-sec$' "$RESULTS/step-204-show.txt"; verdict 204 $? "${SEC:-<none>} reads its label"
grep -qE '^plugged: yes$' "$RESULTS/step-204-show.txt"; verdict 204 $? "${SEC:-<none>} reads plugged"
reads 204 container "$CHILD"; verdict 204 $? "${SEC:-<none>} is held by the child"

# A decompression engine at priority 1, the shape V-LIFE-DPDCEI-1 rev 2 created.
run 205 "$DPAA2CTL" --format json object dpdcei create --label vobj1-dce --container "$CHILD" --engine decompression --priority 1
expect 205 0 "a dpdcei is created in the child"
DCE="$(created 205)"; keep "$DCE"
show 205 dpdcei "$DCE"
grep -qE '^label: vobj1-dce$' "$RESULTS/step-205-show.txt"; verdict 205 $? "${DCE:-<none>} reads its label"
grep -qE '^plugged: yes$' "$RESULTS/step-205-show.txt"; verdict 205 $? "${DCE:-<none>} reads plugged"
reads 205 container "$CHILD"; verdict 205 $? "${DCE:-<none>} is held by the child"

# One queue; the two priorities are the count the tool takes, the lowest two levels.
run 206 "$DPAA2CTL" --format json object dpdmai create --label vobj1-dma --container "$CHILD" --num-queues 1 --priorities 1,2
expect 206 0 "a dpdmai is created in the child"
DMA="$(created 206)"; keep "$DMA"
show 206 dpdmai "$DMA"
grep -qE '^label: vobj1-dma$' "$RESULTS/step-206-show.txt"; verdict 206 $? "${DMA:-<none>} reads its label"
grep -qE '^plugged: yes$' "$RESULTS/step-206-show.txt"; verdict 206 $? "${DMA:-<none>} reads plugged"
reads 206 container "$CHILD"; verdict 206 $? "${DMA:-<none>} is held by the child"

# --- item 3: a dpbp created unplugged, then plugged ---
run 301 "$DPAA2CTL" --format json object dpbp create --label vobj1-bp2 --container "$CHILD" --plug false
expect 301 0 "an unplugged dpbp is created in the child"
BP2="$(created 301)"; keep "$BP2"
show 301 dpbp "$BP2"
grep -qE '^plugged: no$' "$RESULTS/step-301-show.txt"; verdict 301 $? "${BP2:-<none>} reads unplugged"
run 302 "$DPAA2CTL" object dprc assign "$BP2" --plugged true
expect 302 0 "the assign plugs ${BP2:-<none>}"
show 302 dpbp "$BP2"
grep -qE '^plugged: yes$' "$RESULTS/step-302-show.txt"; verdict 302 $? "${BP2:-<none>} reads plugged"

# --- item 4: a dpio off the defaults ---
# Two priority levels, the count V-CEIL-1 creates a dpcon with, against the default of 8.
run 401 "$DPAA2CTL" --format json object dpio create --label vobj1-io2 --container "$CHILD" --channel-mode no-channel --num-priorities 2
expect 401 0 "a no-channel dpio of two priorities is created in the child"
IO2="$(created 401)"; keep "$IO2"
show 401 dpio "$IO2"
grep -qE '^label: vobj1-io2$' "$RESULTS/step-401-show.txt"; verdict 401 $? "${IO2:-<none>} reads its label"
grep -qE '^plugged: yes$' "$RESULTS/step-401-show.txt"; verdict 401 $? "${IO2:-<none>} reads plugged"

# --- item 5: a dpni in the child, its label and MAC set from the root ---
run 501 "$DPAA2CTL" --format json object dpni create --label vobj1-ni --container "$CHILD"
expect 501 0 "a dpni is created in the child"
NI="$(created 501)"; keep "$NI"
show 501 dpni "$NI"
grep -qE '^label: vobj1-ni$' "$RESULTS/step-501-show.txt"; verdict 501 $? "${NI:-<none>} reads its label"
grep -qE '^plugged: no$' "$RESULTS/step-501-show.txt"; verdict 501 $? "${NI:-<none>} reads unplugged"
reads 501 container "$CHILD"; verdict 501 $? "${NI:-<none>} is held by the child"
run 502 "$DPAA2CTL" object dpni config "$NI" --label vobj1-ni2 --mac 00:00:5e:00:53:01
show 502 dpni "$NI"
if [ "$(code 502)" = 0 ]; then
  grep -qE '^label: vobj1-ni2$' "$RESULTS/step-502-show.txt"; record 502 $? "the board took the label and the MAC of a child dpni from the root"
else
  grep -qE '^label: vobj1-ni$' "$RESULTS/step-502-show.txt"; record 502 $? "the board refused the config of a child dpni from the root (exit $(code 502)); the label stands"
fi

# --- item 6: two dpci of equal priority counts, connected and parted; a third refused ---
run 601 "$DPAA2CTL" --format json object dpci create --label vobj1-ci1 --container "$CHILD" --num-priorities 2
expect 601 0 "a dpci of two priorities is created in the child"
CI1="$(created 601)"; keep "$CI1"
show 601 dpci "$CI1"
grep -qE '^label: vobj1-ci1$' "$RESULTS/step-601-show.txt"; verdict 601 $? "${CI1:-<none>} reads its label"
run 602 "$DPAA2CTL" --format json object dpci create --label vobj1-ci2 --container "$CHILD" --num-priorities 2
expect 602 0 "a second dpci of two priorities is created in the child"
CI2="$(created 602)"; keep "$CI2"
show 602 dpci "$CI2"
grep -qE '^label: vobj1-ci2$' "$RESULTS/step-602-show.txt"; verdict 602 $? "${CI2:-<none>} reads its label"
run 603 "$DPAA2CTL" object dpci connect "$CI1" "$CI2"
expect 603 0 "the two dpci connect"
grep -qE '^connection: connected$' "$RESULTS/step-603-out.txt"; verdict 603 $? "the connect answers ${CI1:-<none>} connected"
# The read-back is the other end's show, so both peers are read.
show 603 dpci "$CI2"
grep -qE '^connection: connected$' "$RESULTS/step-603-show.txt"; verdict 603 $? "${CI2:-<none>} reads connected"
reads 603 peer "$CI1"; verdict 603 $? "${CI2:-<none>} faces ${CI1:-<none>}"
run 604 "$DPAA2CTL" object dpci disconnect "$CI1"
show 604 dpci "$CI1"
if [ "$(code 604)" = 0 ]; then
  grep -qE '^connection: disconnected$' "$RESULTS/step-604-show.txt"; record 604 $? "the two dpci part"
else
  grep -qE '^connection: connected$' "$RESULTS/step-604-show.txt"; record 604 $? "the board refused the disconnect (exit $(code 604)); the two dpci stay connected"
fi
run 605 "$DPAA2CTL" --format json object dpci create --label vobj1-ci3 --container "$CHILD" --num-priorities 1
expect 605 0 "a dpci of one priority is created in the child"
CI3="$(created 605)"; keep "$CI3"
run 606 "$DPAA2CTL" object dpci connect "$CI1" "$CI3"
expect 606 3 "the connect of unequal priority counts is refused before acting"
grep -qE '^error\[E0429\]: ' "$RESULTS/step-606-err.txt"; verdict 606 $? "the refusal is E0429"
show 606 dpci "$CI3"
grep -qE '^connection: disconnected$' "$RESULTS/step-606-show.txt"; verdict 606 $? "${CI3:-<none>} stays disconnected"

# --- item 7: every object goes, newest first, then the child ---
run 701 "$DPAA2CTL" object dpci destroy "$CI3"
expect 701 0 "${CI3:-<none>} is destroyed"; gone 701 "$CI3"
show 701 dpci "$CI3"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-701-show.txt"; verdict 701 $? "${CI3:-<none>} no longer shows"
run 702 "$DPAA2CTL" object dpci destroy "$CI2"
expect 702 0 "${CI2:-<none>} is destroyed"; gone 702 "$CI2"
show 702 dpci "$CI2"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-702-show.txt"; verdict 702 $? "${CI2:-<none>} no longer shows"
run 703 "$DPAA2CTL" object dpci destroy "$CI1"
expect 703 0 "${CI1:-<none>} is destroyed"; gone 703 "$CI1"
show 703 dpci "$CI1"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-703-show.txt"; verdict 703 $? "${CI1:-<none>} no longer shows"
run 704 "$DPAA2CTL" object dpni destroy "$NI"
expect 704 0 "${NI:-<none>} is destroyed"; gone 704 "$NI"
show 704 dpni "$NI"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-704-show.txt"; verdict 704 $? "${NI:-<none>} no longer shows"
run 705 "$DPAA2CTL" object dpio destroy "$IO2"
expect 705 0 "${IO2:-<none>} is destroyed"; gone 705 "$IO2"
show 705 dpio "$IO2"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-705-show.txt"; verdict 705 $? "${IO2:-<none>} no longer shows"
run 706 "$DPAA2CTL" object dpbp destroy "$BP2"
expect 706 0 "${BP2:-<none>} is destroyed"; gone 706 "$BP2"
show 706 dpbp "$BP2"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-706-show.txt"; verdict 706 $? "${BP2:-<none>} no longer shows"
run 707 "$DPAA2CTL" object dpdmai destroy "$DMA"
expect 707 0 "${DMA:-<none>} is destroyed"; gone 707 "$DMA"
show 707 dpdmai "$DMA"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-707-show.txt"; verdict 707 $? "${DMA:-<none>} no longer shows"
run 708 "$DPAA2CTL" object dpdcei destroy "$DCE"
expect 708 0 "${DCE:-<none>} is destroyed"; gone 708 "$DCE"
show 708 dpdcei "$DCE"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-708-show.txt"; verdict 708 $? "${DCE:-<none>} no longer shows"
run 709 "$DPAA2CTL" object dpseci destroy "$SEC"
expect 709 0 "${SEC:-<none>} is destroyed"; gone 709 "$SEC"
show 709 dpseci "$SEC"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-709-show.txt"; verdict 709 $? "${SEC:-<none>} no longer shows"
run 710 "$DPAA2CTL" object dpio destroy "$IO"
expect 710 0 "${IO:-<none>} is destroyed"; gone 710 "$IO"
show 710 dpio "$IO"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-710-show.txt"; verdict 710 $? "${IO:-<none>} no longer shows"
run 711 "$DPAA2CTL" object dpcon destroy "$CON"
expect 711 0 "${CON:-<none>} is destroyed"; gone 711 "$CON"
show 711 dpcon "$CON"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-711-show.txt"; verdict 711 $? "${CON:-<none>} no longer shows"
run 712 "$DPAA2CTL" object dpbp destroy "$BP"
expect 712 0 "${BP:-<none>} is destroyed"; gone 712 "$BP"
show 712 dpbp "$BP"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-712-show.txt"; verdict 712 $? "${BP:-<none>} no longer shows"
# The child is a root object, so its destroy is spaced (ADR-0008 section 4).
run 713 "$DPAA2CTL" object dprc destroy "$CHILD"
expect 713 0 "the child ${CHILD:-<none>} is destroyed"; gone 713 "$CHILD"
sleep 2
show 713 dprc "$CHILD"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-713-show.txt"; verdict 713 $? "${CHILD:-<none>} no longer shows"

# ===== PART 2: a second child, the moves and the drivers; root work starts here (ADR-0003 section 6) =====

# --- item 8 ---
run 801 "$DPAA2CTL" --format json object dprc create --label vobj1-c2
expect 801 0 "a second child is created"
CHILD2="$(created 801)"; keep "$CHILD2"
show 801 dprc "$CHILD2"
grep -qE '^label: vobj1-c2$' "$RESULTS/step-801-show.txt"; verdict 801 $? "${CHILD2:-<none>} reads its label"
# An assign moves a root object down, so the pool is born in the root, unplugged: no driver
# takes an unplugged object.
run 802 "$DPAA2CTL" --format json object dpbp create --label vobj1-pb --plug false
expect 802 0 "an unplugged dpbp is created in the root"
PB="$(created 802)"; keep "$PB"
show 802 dpbp "$PB"
grep -qE '^plugged: no$' "$RESULTS/step-802-show.txt"; verdict 802 $? "${PB:-<none>} reads unplugged"
run 803 "$DPAA2CTL" object dprc assign "$PB" --to "$CHILD2"
expect 803 0 "${PB:-<none>} is assigned to ${CHILD2:-<none>}"
show 803 dpbp "$PB"
reads 803 container "$CHILD2"; verdict 803 $? "${PB:-<none>} is held by ${CHILD2:-<none>}"
run 804 "$DPAA2CTL" object dprc unassign "$PB" --from "$CHILD2"
expect 804 0 "${PB:-<none>} is unassigned from ${CHILD2:-<none>}"
show 804 dpbp "$PB"
grep -qE '^container: dprc[.]1$' "$RESULTS/step-804-show.txt"; verdict 804 $? "${PB:-<none>} is back in the root"
# No backend reads the lock back, so the exit alone judges it.
run 805 "$DPAA2CTL" object dprc config "$CHILD2" --locked true
expect 805 0 "${CHILD2:-<none>} takes the lock"
run 806 "$DPAA2CTL" object dprc bind "$CHILD2" --driver vfio
expect 806 0 "${CHILD2:-<none>} is bound to VFIO"
show 806 dprc "$CHILD2"
grep -qE '^driver: vfio-fsl-mc$' "$RESULTS/step-806-show.txt"; verdict 806 $? "${CHILD2:-<none>} reads vfio-fsl-mc"
run 807 "$DPAA2CTL" object dprc unbind "$CHILD2"
expect 807 0 "${CHILD2:-<none>} is unbound"
show 807 dprc "$CHILD2"
grep -qE '^driver: -$' "$RESULTS/step-807-show.txt"; verdict 807 $? "${CHILD2:-<none>} reads no driver"
run 808 "$DPAA2CTL" object dprc bind "$CHILD2" --driver kernel
expect 808 0 "${CHILD2:-<none>} is bound to the kernel's container driver"
show 808 dprc "$CHILD2"
grep -qE '^driver: fsl_mc_dprc$' "$RESULTS/step-808-show.txt"; verdict 808 $? "${CHILD2:-<none>} reads fsl_mc_dprc"
run 809 "$DPAA2CTL" object dprc unbind "$CHILD2"
expect 809 0 "${CHILD2:-<none>} is unbound"
show 809 dprc "$CHILD2"
grep -qE '^driver: -$' "$RESULTS/step-809-show.txt"; verdict 809 $? "${CHILD2:-<none>} reads no driver"
run 810 "$DPAA2CTL" object dprc destroy "$CHILD2"
expect 810 0 "${CHILD2:-<none>} is destroyed"; gone 810 "$CHILD2"
sleep 2
show 810 dprc "$CHILD2"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-810-show.txt"; verdict 810 $? "${CHILD2:-<none>} no longer shows"
run 811 "$DPAA2CTL" object dpbp destroy "$PB"
expect 811 0 "${PB:-<none>} is destroyed"; gone 811 "$PB"
sleep 2
show 811 dpbp "$PB"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-811-show.txt"; verdict 811 $? "${PB:-<none>} no longer shows"

# ===== PART 3: the root container =====

# --- item 9: the boot-only drivers refuse a plugged second object ---
list 901 dpseci before
run 901 "$DPAA2CTL" object dpseci create --label vobj1-rsec --num-queues 2 --tx-priorities 2,4
expect 901 3 "a plugged root dpseci is refused before acting"
grep -qE '^error\[E0430\]: ' "$RESULTS/step-901-err.txt"; verdict 901 $? "the refusal is E0430"
list 901 dpseci after
cmp -s "$RESULTS/step-901-before.txt" "$RESULTS/step-901-after.txt"; verdict 901 $? "the dpseci listing is unchanged"
list 902 dpio before
run 902 "$DPAA2CTL" object dpio create --label vobj1-rio
expect 902 3 "a plugged root dpio is refused before acting"
grep -qE '^error\[E0430\]: ' "$RESULTS/step-902-err.txt"; verdict 902 $? "the refusal is E0430"
list 902 dpio after
cmp -s "$RESULTS/step-902-before.txt" "$RESULTS/step-902-after.txt"; verdict 902 $? "the dpio listing is unchanged"
run 903 "$DPAA2CTL" --format json object dpseci create --label vobj1-rsec --num-queues 2 --tx-priorities 2,4 --plug false
expect 903 0 "an unplugged root dpseci is created"
RSEC="$(created 903)"; keep "$RSEC"
show 903 dpseci "$RSEC"
grep -qE '^plugged: no$' "$RESULTS/step-903-show.txt"; verdict 903 $? "${RSEC:-<none>} reads unplugged"
run 904 "$DPAA2CTL" object dprc assign "$RSEC" --plugged true
expect 904 3 "the plug of ${RSEC:-<none>} is refused before acting"
grep -qE '^error\[E0430\]: ' "$RESULTS/step-904-err.txt"; verdict 904 $? "the refusal is E0430"
show 904 dpseci "$RSEC"
grep -qE '^plugged: no$' "$RESULTS/step-904-show.txt"; verdict 904 $? "${RSEC:-<none>} stays unplugged"
run 905 "$DPAA2CTL" object dpseci destroy "$RSEC"
expect 905 0 "${RSEC:-<none>} is destroyed"; gone 905 "$RSEC"
sleep 2
show 905 dpseci "$RSEC"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-905-show.txt"; verdict 905 $? "${RSEC:-<none>} no longer shows"

# --- item 10: a root dpni on dpmac.6 ---
run 1001 "$DPAA2CTL" --format json object dpni create --label vobj1-rni
expect 1001 0 "a root dpni is created"
RNI="$(created 1001)"; keep "$RNI"
show 1001 dpni "$RNI"
grep -qE '^label: vobj1-rni$' "$RESULTS/step-1001-show.txt"; verdict 1001 $? "${RNI:-<none>} reads its label"
run 1002 "$DPAA2CTL" object dpni connect "$RNI" dpmac.6
expect 1002 0 "${RNI:-<none>} connects to dpmac.6"
show 1002 dpni "$RNI"
grep -qE '^peer: dpmac[.]6$' "$RESULTS/step-1002-show.txt"; verdict 1002 $? "${RNI:-<none>} faces dpmac.6"
run 1003 "$DPAA2CTL" object dpni bind "$RNI"
show 1003 dpni "$RNI"
if [ "$(code 1003)" = 0 ]; then
  grep -qE '^driver: fsl_dpaa2_eth$' "$RESULTS/step-1003-show.txt"; record 1003 $? "the kernel's interface driver holds ${RNI:-<none>}"
else
  grep -qE '^driver: -$' "$RESULTS/step-1003-show.txt"; record 1003 $? "the kernel did not take ${RNI:-<none>} (exit $(code 1003))"
fi
run 1004 "$DPAA2CTL" object dpni config "$RNI" --mac 00:00:5e:00:53:02
expect 1004 0 "${RNI:-<none>} takes a MAC"
show 1004 dpni "$RNI"
grep -qE '^mac: 00:00:5e:00:53:02$' "$RESULTS/step-1004-show.txt"; verdict 1004 $? "${RNI:-<none>} reads the MAC"
# Sever before unbind, so the port's own driver takes dpmac.6 back (ADR-0008 section 8).
run 1005 "$DPAA2CTL" object dpni disconnect "$RNI"
expect 1005 0 "${RNI:-<none>} parts from dpmac.6"
show 1005 dpni "$RNI"
grep -qE '^connection: disconnected$' "$RESULTS/step-1005-show.txt"; verdict 1005 $? "${RNI:-<none>} reads disconnected"
run 1006 "$DPAA2CTL" object dpni unbind "$RNI"
expect 1006 0 "${RNI:-<none>} is unbound"
show 1006 dpni "$RNI"
grep -qE '^driver: -$' "$RESULTS/step-1006-show.txt"; verdict 1006 $? "${RNI:-<none>} reads no driver"
run 1007 "$DPAA2CTL" object dpni destroy "$RNI"
expect 1007 0 "${RNI:-<none>} is destroyed"; gone 1007 "$RNI"
sleep 2
show 1007 dpni "$RNI"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-1007-show.txt"; verdict 1007 $? "${RNI:-<none>} no longer shows"

# --- item 11: a switch on dpmac.5 and an unplugged dpni ---
# Two interfaces, V-DPSW-1's count; the tool's defaults carry the per-FDB shape the driver takes.
run 1101 "$DPAA2CTL" --format json object dpsw create --label vobj1-sw --num-ifs 2
expect 1101 0 "a root dpsw is created"
SW="$(created 1101)"; keep "$SW"
show 1101 dpsw "$SW"
grep -qE '^label: vobj1-sw$' "$RESULTS/step-1101-show.txt"; verdict 1101 $? "${SW:-<none>} reads its label"
grep -qE '^plugged: no$' "$RESULTS/step-1101-show.txt"; verdict 1101 $? "${SW:-<none>} reads unplugged"
run 1102 "$DPAA2CTL" --format json object dpni create --label vobj1-swni
expect 1102 0 "a root dpni is created for the switch"
SWNI="$(created 1102)"; keep "$SWNI"
show 1102 dpni "$SWNI"
grep -qE '^label: vobj1-swni$' "$RESULTS/step-1102-show.txt"; verdict 1102 $? "${SWNI:-<none>} reads its label"
run 1103 "$DPAA2CTL" object dpsw connect "$SW.0" dpmac.5
expect 1103 0 "interface 0 of ${SW:-<none>} connects to dpmac.5"
show 1103 dpsw "$SW"
grep -qE '^  dpsw[.][0-9]+[.]0 +dpmac[.]5 ' "$RESULTS/step-1103-show.txt"; verdict 1103 $? "interface 0 faces dpmac.5"
run 1104 "$DPAA2CTL" object dpsw connect "$SW.1" "$SWNI" --plug false
expect 1104 0 "interface 1 of ${SW:-<none>} connects to ${SWNI:-<none>}"
show 1104 dpni "$SWNI"
grep -qE '^plugged: no$' "$RESULTS/step-1104-show.txt"; verdict 1104 $? "${SWNI:-<none>} stays unplugged"
run 1105 "$DPAA2CTL" object dpsw show "$SW"
expect 1105 0 "the switch shows its peers"
grep -qE '^  dpsw[.][0-9]+[.]0 +dpmac[.]5 ' "$RESULTS/step-1105-out.txt"; verdict 1105 $? "interface 0 faces dpmac.5"
grep -qE '^  dpsw[.][0-9]+[.]1 +dpni[.][0-9]+ ' "$RESULTS/step-1105-out.txt"; verdict 1105 $? "interface 1 faces a dpni"
run 1106 "$DPAA2CTL" object dpsw disconnect "$SW.0"
show 1106 dpsw "$SW"
if [ "$(code 1106)" = 0 ]; then
  grep -qE '^  dpsw[.][0-9]+[.]0 +- ' "$RESULTS/step-1106-show.txt"; record 1106 $? "interface 0 parts from dpmac.5"
else
  grep -qE '^  dpsw[.][0-9]+[.]0 +dpmac[.]5 ' "$RESULTS/step-1106-show.txt"; record 1106 $? "the board refused the disconnect of interface 0 (exit $(code 1106))"
fi
run 1107 "$DPAA2CTL" object dpsw disconnect "$SW.1"
show 1107 dpsw "$SW"
if [ "$(code 1107)" = 0 ]; then
  grep -qE '^  dpsw[.][0-9]+[.]1 +- ' "$RESULTS/step-1107-show.txt"; record 1107 $? "interface 1 parts from its dpni"
else
  grep -qE '^  dpsw[.][0-9]+[.]1 +dpni[.][0-9]+ ' "$RESULTS/step-1107-show.txt"; record 1107 $? "the board refused the disconnect of interface 1 (exit $(code 1107))"
fi
run 1108 "$DPAA2CTL" object dprc assign "$SW" --plugged true
expect 1108 0 "${SW:-<none>} is plugged"
show 1108 dpsw "$SW"
grep -qE '^plugged: yes$' "$RESULTS/step-1108-show.txt"; verdict 1108 $? "${SW:-<none>} reads plugged"
# The kernel binds a plugged object on a bus event; the wait is bind_settle's first (harness-lib.sh).
i=0
while [ "$i" -lt 10 ] && [ ! -e "/sys/bus/fsl-mc/devices/$SW/driver" ]; do sleep 1; i=$((i + 1)); done
run 1109 "$DPAA2CTL" object dpsw show "$SW"
SW_DRIVER="$(readlink "/sys/bus/fsl-mc/devices/$SW/driver" 2>/dev/null)"
if [ -n "$SW_DRIVER" ]; then
  grep -qE '^driver: fsl_dpaa2_switch$' "$RESULTS/step-1109-out.txt"; record 1109 $? "sysfs links ${SW:-<none>} to ${SW_DRIVER##*/}"
else
  grep -qE '^driver: -$' "$RESULTS/step-1109-out.txt"; record 1109 $? "no driver took ${SW:-<none>}"
fi
if [ -n "$SW_DRIVER" ]; then
  run 1110 "$DPAA2CTL" object dpsw destroy "$SW"
  expect 1110 3 "the destroy of a bound switch is refused"
  grep -qE '^error\[E0401\]: ' "$RESULTS/step-1110-err.txt"; verdict 1110 $? "the refusal is E0401"
  show 1110 dpsw "$SW"
  grep -qE '^plugged: yes$' "$RESULTS/step-1110-show.txt"; verdict 1110 $? "${SW:-<none>} still shows"
else
  echo "RECORD step 1110: not asked; no driver holds ${SW:-<none>}, so there is no bound destroy to refuse"
fi
run 1111 "$DPAA2CTL" object dpsw unbind "$SW"
expect 1111 0 "${SW:-<none>} is unbound"
show 1111 dpsw "$SW"
grep -qE '^driver: -$' "$RESULTS/step-1111-show.txt"; verdict 1111 $? "${SW:-<none>} reads no driver"
run 1112 "$DPAA2CTL" object dpsw destroy "$SW"
expect 1112 0 "${SW:-<none>} is destroyed"; gone 1112 "$SW"
sleep 2
show 1112 dpsw "$SW"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-1112-show.txt"; verdict 1112 $? "${SW:-<none>} no longer shows"
run 1113 "$DPAA2CTL" object dpni destroy "$SWNI"
expect 1113 0 "${SWNI:-<none>} is destroyed"; gone 1113 "$SWNI"
sleep 2
show 1113 dpni "$SWNI"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-1113-show.txt"; verdict 1113 $? "${SWNI:-<none>} no longer shows"

# --- item 12: a demux on dpmac.4 and a dpni ---
# One downlink by restool's default method, the shape V-DPDMUX-1 rev 2 bound.
run 1201 "$DPAA2CTL" --format json object dpdmux create --label vobj1-mux --method c-vlan-mac --num-ifs 1
expect 1201 0 "a root dpdmux is created"
MUX="$(created 1201)"; keep "$MUX"
show 1201 dpdmux "$MUX"
grep -qE '^label: vobj1-mux$' "$RESULTS/step-1201-show.txt"; verdict 1201 $? "${MUX:-<none>} reads its label"
run 1202 "$DPAA2CTL" --format json object dpni create --label vobj1-muxni
expect 1202 0 "a root dpni is created for the demux"
MUXNI="$(created 1202)"; keep "$MUXNI"
show 1202 dpni "$MUXNI"
grep -qE '^label: vobj1-muxni$' "$RESULTS/step-1202-show.txt"; verdict 1202 $? "${MUXNI:-<none>} reads its label"
run 1203 "$DPAA2CTL" object dpdmux connect "$MUX.0" dpmac.4
expect 1203 0 "the uplink of ${MUX:-<none>} connects to dpmac.4"
show 1203 dpdmux "$MUX"
grep -qE '^  dpdmux[.][0-9]+[.]0 +dpmac[.]4 ' "$RESULTS/step-1203-show.txt"; verdict 1203 $? "interface 0 faces dpmac.4"
# The dpni stays unplugged, as item 11's does: a plugged root dpni is the kernel's, and a
# destroy of an object a driver holds is refused.
run 1204 "$DPAA2CTL" object dpdmux connect "$MUX.1" "$MUXNI" --plug false
expect 1204 0 "the downlink of ${MUX:-<none>} connects to ${MUXNI:-<none>}"
show 1204 dpdmux "$MUX"
grep -qE '^  dpdmux[.][0-9]+[.]1 +dpni[.][0-9]+ ' "$RESULTS/step-1204-show.txt"; verdict 1204 $? "interface 1 faces a dpni"
run 1205 "$DPAA2CTL" object dpdmux connect "$MUX.0" "$MUXNI"
expect 1205 2 "a dpni on the uplink is a usage error"
grep -qE '^error: interface 0 of a demux takes only a dpmac' "$RESULTS/step-1205-err.txt"; verdict 1205 $? "the usage error names the pairing"
show 1205 dpdmux "$MUX"
grep -qE '^  dpdmux[.][0-9]+[.]0 +dpmac[.]4 ' "$RESULTS/step-1205-show.txt"; verdict 1205 $? "interface 0 still faces dpmac.4"
run 1206 "$DPAA2CTL" object dpdmux disconnect "$MUX.1"
expect 1206 3 "the downlink disconnect is refused before acting"
grep -qE '^error\[E0427\]: ' "$RESULTS/step-1206-err.txt"; verdict 1206 $? "the refusal is E0427"
show 1206 dpdmux "$MUX"
grep -qE '^  dpdmux[.][0-9]+[.]1 +dpni[.][0-9]+ ' "$RESULTS/step-1206-show.txt"; verdict 1206 $? "interface 1 still faces its dpni"
run 1207 "$DPAA2CTL" object dpdmux disconnect "$MUX.0"
show 1207 dpdmux "$MUX"
if [ "$(code 1207)" = 0 ]; then
  grep -qE '^  dpdmux[.][0-9]+[.]0 +- ' "$RESULTS/step-1207-show.txt"; record 1207 $? "the uplink parts from dpmac.4"
else
  grep -qE '^  dpdmux[.][0-9]+[.]0 +dpmac[.]4 ' "$RESULTS/step-1207-show.txt"; record 1207 $? "the board refused the uplink disconnect (exit $(code 1207))"
fi
run 1208 "$DPAA2CTL" object dprc assign "$MUX" --plugged true
expect 1208 0 "${MUX:-<none>} is plugged"
show 1208 dpdmux "$MUX"
grep -qE '^plugged: yes$' "$RESULTS/step-1208-show.txt"; verdict 1208 $? "${MUX:-<none>} reads plugged"
i=0
while [ "$i" -lt 10 ] && [ ! -e "/sys/bus/fsl-mc/devices/$MUX/driver" ]; do sleep 1; i=$((i + 1)); done
run 1209 "$DPAA2CTL" object dpdmux show "$MUX"
MUX_DRIVER="$(readlink "/sys/bus/fsl-mc/devices/$MUX/driver" 2>/dev/null)"
if [ -n "$MUX_DRIVER" ]; then
  # The board-facts pin reads a word ending in evb$ as a netdev name, so this grep has no end anchor.
  grep -qE '^driver: dpaa2_evb' "$RESULTS/step-1209-out.txt"; record 1209 $? "sysfs links ${MUX:-<none>} to ${MUX_DRIVER##*/}"
else
  grep -qE '^driver: -$' "$RESULTS/step-1209-out.txt"; record 1209 $? "no driver took ${MUX:-<none>}"
fi
run 1210 "$DPAA2CTL" object dpdmux unbind "$MUX"
expect 1210 0 "${MUX:-<none>} is unbound"
show 1210 dpdmux "$MUX"
grep -qE '^driver: -$' "$RESULTS/step-1210-show.txt"; verdict 1210 $? "${MUX:-<none>} reads no driver"
run 1211 "$DPAA2CTL" object dpdmux destroy "$MUX"
expect 1211 0 "${MUX:-<none>} is destroyed"; gone 1211 "$MUX"
sleep 2
show 1211 dpdmux "$MUX"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-1211-show.txt"; verdict 1211 $? "${MUX:-<none>} no longer shows"
run 1212 "$DPAA2CTL" object dpni destroy "$MUXNI"
expect 1212 0 "${MUXNI:-<none>} is destroyed"; gone 1212 "$MUXNI"
sleep 2
show 1212 dpni "$MUXNI"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-1212-show.txt"; verdict 1212 $? "${MUXNI:-<none>} no longer shows"

# --- item 13: the debug object, one per board ---
run 1301 "$DPAA2CTL" --format json object dpdbg create --label vobj1-dbg
expect 1301 0 "the debug object is created"
DBG="$(created 1301)"; keep "$DBG"
run 1302 "$DPAA2CTL" object dpdbg show "$DBG"
expect 1302 0 "the debug object shows"
grep -qE '^label: vobj1-dbg$' "$RESULTS/step-1302-out.txt"; verdict 1302 $? "${DBG:-<none>} reads its label"
grep -qE '^plugged: yes$' "$RESULTS/step-1302-out.txt"; verdict 1302 $? "${DBG:-<none>} reads plugged"
run 1303 "$DPAA2CTL" object dpdbg create --label vobj1-dbg2
expect 1303 3 "a second debug object is refused before acting"
grep -qE '^error\[E0428\]: ' "$RESULTS/step-1303-err.txt"; verdict 1303 $? "the refusal is E0428"
show 1303 dpdbg "$DBG"
grep -qE '^label: vobj1-dbg$' "$RESULTS/step-1303-show.txt"; verdict 1303 $? "${DBG:-<none>} is unchanged"
run 1304 "$DPAA2CTL" object dpdbg destroy "$DBG"
expect 1304 0 "${DBG:-<none>} is destroyed"; gone 1304 "$DBG"
sleep 2
show 1304 dpdbg "$DBG"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-1304-show.txt"; verdict 1304 $? "${DBG:-<none>} no longer shows"

# --- item 14: the root pool objects ---
# Asked: whether the tool can take back a plugged root dpbp, which the kernel's allocator holds.
run 1401 "$DPAA2CTL" --format json object dpbp create --label vobj1-rbp
expect 1401 0 "a plugged root dpbp is created"
RBP="$(created 1401)"; keep "$RBP"
show 1401 dpbp "$RBP"
grep -qE '^label: vobj1-rbp$' "$RESULTS/step-1401-show.txt"; verdict 1401 $? "${RBP:-<none>} reads its label"
grep -qE '^plugged: yes$' "$RESULTS/step-1401-show.txt"; verdict 1401 $? "${RBP:-<none>} reads plugged"
# The dpbp show has no driver key, so the driver is read from sysfs after the switch step's wait.
i=0
while [ "$i" -lt 10 ] && [ ! -e "/sys/bus/fsl-mc/devices/$RBP/driver" ]; do sleep 1; i=$((i + 1)); done
RBP_DRIVER="$(readlink "/sys/bus/fsl-mc/devices/$RBP/driver" 2>/dev/null)"
RBP_DRIVER="${RBP_DRIVER##*/}"
echo "NOTE step 1401: sysfs links ${RBP:-<none>} to ${RBP_DRIVER:-no driver}"
run 1402 "$DPAA2CTL" object dpbp destroy "$RBP"
show 1402 dpbp "$RBP"
if [ "$(code 1402)" = 0 ]; then
  grep -qE '^error\[E0415\]: ' "$RESULTS/step-1402-show.txt"; record 1402 $? "the tool destroyed ${RBP:-<none>} while plugged"
  gone 1402 "$RBP"
  sleep 2
  echo "RECORD step 1403: not asked; ${RBP:-<none>} is gone"
  echo "RECORD step 1404: not asked; ${RBP:-<none>} is gone"
else
  grep -qE '^label: vobj1-rbp$' "$RESULTS/step-1402-show.txt"; record 1402 $? "the destroy of ${RBP:-<none>} while plugged was refused (exit $(code 1402)); it stands"
  run 1403 "$DPAA2CTL" object dprc assign "$RBP" --plugged false
  show 1403 dpbp "$RBP"
  if [ "$(code 1403)" = 0 ]; then
    grep -qE '^plugged: no$' "$RESULTS/step-1403-show.txt"; record 1403 $? "${RBP:-<none>} is unplugged"
  else
    grep -qE '^plugged: yes$' "$RESULTS/step-1403-show.txt"; record 1403 $? "the unplug of ${RBP:-<none>} was refused (exit $(code 1403)); it stays plugged"
  fi
  run 1404 "$DPAA2CTL" object dpbp destroy "$RBP"
  show 1404 dpbp "$RBP"
  if [ "$(code 1404)" = 0 ]; then
    grep -qE '^error\[E0415\]: ' "$RESULTS/step-1404-show.txt"; record 1404 $? "${RBP:-<none>} is destroyed"
    gone 1404 "$RBP"
    sleep 2
  else
    grep -qE '^label: vobj1-rbp$' "$RESULTS/step-1404-show.txt"; record 1404 $? "the destroy of ${RBP:-<none>} was refused (exit $(code 1404)); it still shows"
    echo "RECORD step 1404: ${RBP:-<none>} stays for the reboot"
  fi
fi

# One command portal; its destroy loses the portal until the reboot.
# Unplugged, so the kernel's allocator never holds it and its destroy is not refused.
run 1405 "$DPAA2CTL" --format json object dpmcp create --label vobj1-mcp --plug false
expect 1405 0 "a root dpmcp is created"
MCP="$(created 1405)"; keep "$MCP"
show 1405 dpmcp "$MCP"
grep -qE '^label: vobj1-mcp$' "$RESULTS/step-1405-show.txt"; verdict 1405 $? "${MCP:-<none>} reads its label"
run 1406 "$DPAA2CTL" object dpmcp destroy "$MCP"
expect 1406 0 "${MCP:-<none>} is destroyed"; gone 1406 "$MCP"
sleep 2
show 1406 dpmcp "$MCP"
grep -qE '^error\[E0415\]: ' "$RESULTS/step-1406-show.txt"; verdict 1406 $? "${MCP:-<none>} no longer shows"

# --- item 15: the clock, last of all ---
run 1501 "$DPAA2CTL" object dprtc create --label vobj1-rtc2
expect 1501 3 "a second clock is refused before acting"
grep -qE '^error\[E0428\]: ' "$RESULTS/step-1501-err.txt"; verdict 1501 $? "the refusal is E0428"
show 1501 dprtc dprtc.0
grep -qE '^label: -$' "$RESULTS/step-1501-show.txt"; verdict 1501 $? "the boot clock is unchanged"
run 1502 "$DPAA2CTL" object dprtc config dprtc.0 --label vobj1-rtc
expect 1502 0 "the boot clock takes a label"
show 1502 dprtc dprtc.0
grep -qE '^label: vobj1-rtc$' "$RESULTS/step-1502-show.txt"; verdict 1502 $? "the boot clock reads its label"
# The destructive acts run only on a clean run (models/board/README.md Sitting vacuity, rule 5).
if [ "$failed" != 0 ]; then
  echo "SKIPPED steps 1503-1506: an earlier step failed, so the clock is not unbound, destroyed or created" >&2
else
  run 1503 "$DPAA2CTL" object dprtc unbind dprtc.0
  expect 1503 0 "the boot clock is unbound"
  show 1503 dprtc dprtc.0
  grep -qE '^driver: -$' "$RESULTS/step-1503-show.txt"; verdict 1503 $? "the boot clock reads no driver"
  run 1504 "$DPAA2CTL" object dprtc destroy dprtc.0
  expect 1504 0 "the boot clock is destroyed"
  sleep 2
  show 1504 dprtc dprtc.0
  grep -qE '^error\[E0415\]: ' "$RESULTS/step-1504-show.txt"; verdict 1504 $? "the boot clock no longer shows"
  run 1505 "$DPAA2CTL" --format json object dprtc create --label vobj1-rtc
  # The new clock stays for the reboot, so the EXIT trap does not hold it.
  CLOCK="$(created 1505)"
  list 1505 dprtc after
  if [ "$(code 1505)" = 0 ]; then
    grep -qE '^dprtc[.][0-9]+ +vobj1-rtc +' "$RESULTS/step-1505-after.txt"; record 1505 $? "the board made a new clock, ${CLOCK:-<none>}"
  else
    ! grep -qE '^dprtc[.][0-9]+ ' "$RESULTS/step-1505-after.txt"; record 1505 $? "the board refused a new clock (exit $(code 1505)); none is listed"
  fi
  if [ -n "${CLOCK:-}" ]; then
    run 1506 "$DPAA2CTL" object dprtc show "$CLOCK"
    expect 1506 0 "the new clock shows"
    grep -qE '^label: vobj1-rtc$' "$RESULTS/step-1506-out.txt"; verdict 1506 $? "${CLOCK:-<none>} reads its label"
    grep -qE '^plugged: yes$' "$RESULTS/step-1506-out.txt"; verdict 1506 $? "${CLOCK:-<none>} reads plugged"
  else
    echo "RECORD step 1506: not asked; there is no new clock to show"
  fi
  # The clock goes on purpose, so the residents check records its driver, not judges it (ADR-0003 section 6).
  # The pair the sed removes is the clock's row of REF_DRIVERS in models/board/residents.sh.
  echo "NOTE step 1601: dprtc.0 reads driver $(resident_driver dprtc.0) after the clock steps; left out of the residents check"
  REF_DRIVERS="$(echo "$REF_DRIVERS" | sed 's/dprtc[.]0 fsl_dpaa2_ptp//')"
fi

# --- steps 1601-1602: the residents and the census against steps 2-3 ---
residents_post; verdict 1601 $? "every boot resident sits on its reference driver (residents-post.txt)"
run 1602 env LC_ALL=C ls /sys/bus/fsl-mc/devices
expect 1602 0 "closing sysfs census"
LC_ALL=C comm -23 "$RESULTS/step-3-out.txt" "$RESULTS/step-1602-out.txt" | sed '/^dprtc[.]/d' > "$RESULTS/step-1602-gone.txt"
LC_ALL=C comm -13 "$RESULTS/step-3-out.txt" "$RESULTS/step-1602-out.txt" > "$RESULTS/step-1602-added.txt"
[ ! -s "$RESULTS/step-1602-gone.txt" ]; verdict 1602 $? "no pre-suite object is gone but the clock (step-1602-gone.txt)"
! grep -qE '^dprc[.]' "$RESULTS/step-1602-added.txt"; verdict 1602 $? "no child dprc survives"
if [ -s "$RESULTS/step-1602-added.txt" ]; then
  echo "RESIDUE step 1602: $(wc -l < "$RESULTS/step-1602-added.txt") object(s) beyond the step-3 census (step-1602-added.txt)"
fi

echo "REBOOT now: this boot lost one command portal and its boot clock; both return only at boot (ADR-0003 section 6)."
if [ "$failed" = 0 ]; then
  echo "suite V-OBJECT-1 PASS: the object verbs on every family, judged on exit and read-back"
else
  echo "suite V-OBJECT-1 FAIL" >&2
fi
exit "$failed"
