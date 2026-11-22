# V-FLIP-DPMAC-1 — dpmac flip sitting

This runbook covers only step 1, the MC-recreate disambiguation probe. The
flip sitting's own sections (offline signals, the live differential, the
refusal probe, the observe differential, safety) join after the step-2
ruling on bead dpaa2-controlplane-lah.26.

## Step 1 — the recreate disambiguation probe

**Purpose.** The dpmac flip needs a trace that destroys a boot dpmac and
recreates it. The model forbids a dpmac create (DPMAC-I1: the set of dpmacs
is constant at runtime), and the board has never shown whether the MC agrees.
The bead dpaa2-controlplane-lah.26 rulings keep DPMAC-I1 as it stands and hold
any core recreate action until the board answers. This probe asks the board
once, by hand, under the capture tap.

**Command.** The operator runs it on the board, as root, from the repository
root, with `models/board/harness-lib.sh` one level above the suite directory:

```sh
models/board/V-FLIP-DPMAC-1/V-FLIP-DPMAC-1-recreate-probe.sh results/V-FLIP-DPMAC-1-probe-rev<N>
```

`MAC_ID` picks the dpmac (default 5). The script refuses mac ids 3 and 17
(total-deny) and 7 and 9 (the wired pair) by name (ADR-0003 §4). `BPFTRACE`
overrides the bpftrace binary.

**What it does.** One tap bracket covers every step. The script saves the
root listing and the dpmac's driver link, unbinds the standalone
`fsl_dpaa2_mac` driver, destroys the dpmac, and recreates it with
`--mac-id=<id>`. It then tries `restool dpmac create --mac-id=11`, a mac id no
DPC entry backs, and destroys the object at once if the MC accepts it. Last,
it plugs the dpmac back if it booted plugged, re-binds the driver, and diffs
the final root listing against the first. A byte-equal listing prints
`PROBE PASS`; any difference prints `PROBE FAIL` with the diff, and the exit
code follows. If a step stops the probe, the last lines of `probe.log` name
the restore commands still to run by hand.

**The four questions** the log answers:

1. **(a) MC recreate within the DPC.** Is DPMAC-I1 a runtime constraint the
   MC enforces, or only the DPC's configuration? The step-4 create answers.
2. **(b) Created id equals mac id.** Does `dpmac create --mac-id=N` name
   `dpmac.N`? The typed teardown's rebuild law checks exactly this, and the
   board has not shown it yet. The step-4 printed name answers.
3. **(c) The destroy holder.** With the driver unbound, does the MC still
   refuse the destroy, or was restool's client-side `in_use` guard the only
   holder? The step-3 destroy answers.
4. **(d) The DPC boundary.** What refusal shape does the MC give for a mac id
   no DPC entry backs? The step-5 stderr answers.

The capture holds the first dpmac create and destroy frames the corpus will
have. Once banked, it retires the `("dpmac", "create")` and
`("dpmac", "destroy")` entries of `UNCOVERED` in
`crates/dpaa2-verify/tests/capture_corpus.rs`.

**Artifacts to bring home.** The operator archives the results directory
whole:

- `probe.log` — every command with its stdout, stderr, and exit code, the
  findings, and the verdict.
- `capture-probe-recreate.mc` and its `capture-probe-recreate.err`.
- The root listings: `pre-dprc-show.txt`, `recreated-dprc-show.txt`,
  `post-dprc-show.txt`, and `dprc-show.diff`.
- `pre-driver.txt`, `recreate-stdout.txt`, `git-rev.txt`, and `dmesg.txt`.
