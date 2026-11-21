# V-FLIP-DPIO-1 — dpio calibration sitting

This sitting gates dpio, the calibration family of the mc-portal-backend
migration campaign (mc-portal-backend design D8). One live differential runs
the V-LIFE-DPIO-1 trace twice: a restool baseline leg, then a candidate leg
with dpio flipped to the MC portal, and the capture tap referees both legs
(mc-portal-backend design D10). Every other family rides restool in both
legs, so any divergence attributes to dpio alone.

**Scheduling.** The observe differential (mc-portal-backend design D19)
confirms the portal's read path for a flipped family. The
portal-carried-surface change delivers it, together with the portal's
composite observe surface per family. This sitting is scheduled only after
that change's dpio slice lands, so the sitting runs complete; until then the
board is not booked for it.

## 1. Offline signals

The offline signals are settled before the board is touched. Each carries an
id the sitting's findings cite.

- **(i) byte-differential.** `crates/dpaa2-verify/tests/capture_corpus.rs`,
  test `the_banked_corpus_conserves_every_frame`, pins the banked corpus at
  clean 90,610 / diverged 0 / undecodable 0 / chatter 8,504 over 99,114
  frames (mc-portal-backend design D15). dpio is among the ten ledger families with zero
  diverged frames.
- **(ii) decode fixtures.** The encode fixtures in
  `crates/dpaa2-hal/src/families/dpio.rs` and the replay in
  `crates/dpaa2-verify/tests/dpio_replay.rs` pin dpio's frames byte for byte
  against the banked restool payloads.
- **(iii) error rows.** `data/dpaa2/lx2160a/errors.cue` holds no dpio rows.
  This signal's honest value is therefore empty: no dpio refusal has a
  recorded status shape to check the portal against, so a dpio refusal seen
  at the sitting is a finding, never a confirmation.
- **(iv) non-vacuity.** `crates/dpaa2-verify/tests/board_artifacts.rs`, test
  `the_dpio_lifecycle_trace_gives_a_dpio_flip_a_portal_step`, proves at least
  one V-LIFE-DPIO-1 wire primitive routes to the portal under the dpio flip,
  so the candidate leg differs from the baseline.

## 2. Sitting protocol

The operator runs every step on the board, as root, from the repository root
(ADR-0003). The results directory is `results/V-FLIP-DPIO-1-rev<N>`
(gitignored), created before step 1. `BPFTRACE` overrides the bpftrace
binary, as for `drive`.

### Step 1 — capture self-test (the tap re-bless)

The recorder preamble runs a capture self-test before each leg touches the
board: it attaches the tap, runs `restool dprc list`, and requires at least
one parsed CMD/RSP pair. This sitting is the first board run of the widened
tap predicate (`comm == "restool" || pid == <harness pid>`) and of the v2
line format, whose `%llu` printf acceptance on board bpftrace v0.23.2 is
unproven offline. A failed self-test aborts the leg with a named error (a
dead tap), and the sitting stops there. No separate command runs this step;
the `livediff` command of step 2 carries it.

### Step 2 — the live differential

```sh
dpaa2-verify livediff \
  --trace models/board/V-LIFE-DPIO-1/vlife_dpio1.itf.json \
  --flip dpio \
  --transcript results/V-FLIP-DPIO-1-rev<N>/transcript.jsonl
```

The trace is referenced, never copied: both legs run the committed
V-LIFE-DPIO-1 trace. The run is unattended; a step that would need an
operator answer ends its leg as a named incomplete. Each leg drives the
trace to completion, settles, observes the census through restool, tears
down what it created, and must settle back to the census anchored before
the first leg (mc-portal-backend design D17). The `"kind": "livediff"`
transcript line carries the differential's verdict: the candidate passes on
`Equal`, or on `SettleWindow` with its findings named.

After each leg, the referee pairs the leg's tap corpus with the attempts the
harness journaled for that leg. Restool frames are foreign-writer frames by
design; every harness frame must pair byte-equal with a journal attempt or
be named bracketing chatter. One `"kind": "referee"` line per completed leg
records the bucket sums; a broken referee law, or a missing or unparsable
capture, is named in that line's `error`. The command then folds the
transcript into a verdict file beside it and exits nonzero unless the
candidate passed, both referee lines are clean, and the observe-bytes line
of step 3 is clean.

### Step 3 — the observe differential

The `livediff` command of step 2 runs this step too, once the anchor census
settles and before the baseline leg (mc-portal-backend design D19). The root
census is read once through restool and once through the portal, each under
its own tap bracket (`capture-observe-restool.mc`,
`capture-observe-portal.mc`), and the two typed readings are compared over
the shared projection: every census column the portal populates. A column
restool populates and the portal leaves empty is a named gap, never
compared. Today's gaps are the dpni MAC and attribute block (until the dpni
observer plug, portal-carried-surface task 3.2) and the child containers
(until the dprc slice, portal-carried-surface task 3.7). The operator checks
that the gaps named are exactly these.

dpio's production path consumes no observation (its readbacks have no
consumer), so its family leg is the recorded absence: an empty `family`
list. One `"kind": "observe-differential"` line names the family list and
the gaps. A reading that differs inside the shared projection fails the
candidate as `Diverged(Observe(..))`. One `"kind": "observe-bytes"` line
then re-renders the portal bracket's frames through the offline
byte-differential (mc-portal-backend design D15); a diverged frame, residue,
or a missing capture is named in its `error` and fails the run.

### Step 4 — the bead dpaa2-controlplane-vum batch

The V-HARVEST-1 corpus holds no GET_API_VERSION frame for dpio, dpcon, or
dpmcp (DPIO_CMD 0xa03, DPCON_CMD 0xa08, DPMCP_CMD 0xa0b). In restool at
d9fbfc6, the `info` verb of each family reads the api version
(`print_dpio_attr_v10`, `print_dpcon_attr_v10`, `print_dpmcp_attr_v10`), so
read-only `info` invocations close the gap. The operator brackets them with
the tap the way `models/board/V-HARVEST-1/V-HARVEST-1.sh` brackets a phase
(its `cap_start` and `cap_stop`, same bpftrace program), one capture file
`capture-phase-vum-api-version.mc` in the results directory:

```sh
for f in dpio dpcon dpmcp; do
  o="$(restool dprc show dprc.1 | grep -oE "^$f\.[0-9]+" | head -n 1)"
  [ -n "$o" ] && restool "$f" info "$o"
done
```

Each family's first resident object answers; `info` mutates nothing. A
family with no resident object is recorded as such, not a failure.

### Step 5 — bring-home artifacts

The operator archives the results directory whole:

- `transcript.jsonl` — every step, observation, teardown, livediff,
  referee, observe-differential, and observe-bytes line.
- The capture files, each with its `.err` sibling: `capture-selftest.mc`
  (the last leg's self-test), `capture-observe-restool.mc` and
  `capture-observe-portal.mc` (step 3), `capture-trace-restool.mc` (baseline leg),
  `capture-trace-ledger--dpio-flipped-to-portal.mc` (candidate leg), and
  `capture-phase-vum-api-version.mc` from step 4.
- `dmesg.txt` — the kernel log from the run's start marker on.
- `transcript.verdict.json` — the verdict folded from the transcript.

## 3. Safety

The trace creates scratch objects only and every leg tears down what it
created; the floor gate fails the run if the board does not settle back to
the anchor. The run class is lifecycle; no step asserts link state or emits
frames. The ADR-0003 §4 total-deny objects are never named here, and the
harness envelope (`crates/dpaa2-verify/src/board/safety.rs`) refuses any
step that would name them.
