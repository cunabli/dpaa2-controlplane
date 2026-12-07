# Quint model metrics — baseline on quint 0.32.0 / Apalache 0.56.1, final on quint 0.35.0 / Apalache 0.62.4

This file records the before-number for campaign quint-lean-models (bead
dpaa2-controlplane-lqs.1.1, ruling R-QLM-3 on bead dpaa2-controlplane-lqs.1).
Every later refactor bead reports its delta against the table below. It is a
recorded table only: nothing in CI reads it and no threshold gates on it.
The sections up to Deltas describe the baseline run; the last section holds
the final table on the bumped pins (bead dpaa2-controlplane-qhb).
Vocabulary follows `docs/upstream/quint-apalache-rpc-payload.md`.

## Toolchain

- quint 0.32.0 (`pnpm exec quint`), Apalache 0.56.1 from
  `~/.quint/apalache-dist-0.56.1`, default heap `-Xmx4096m`
- OpenJDK 25, node 26.13.1, pnpm 12.23.0, Python 3.14.10
- graphviz 14.1.4 (`dot`, `tred`, `sccmap`, `ccomps`, `/usr/bin/gc`)
- Linux 7.3.6 (Fedora 44), 20 cores, 62 GiB RAM; runs were serial on an
  otherwise idle host. Measured 2026-12-02.

## Reproduce

```sh
python3 -I models/helpers/quint-metrics.py --self-check
python3 -I models/helpers/quint-metrics.py --cost > tmp/quint-lean-models/baseline/cost-run.txt 2>&1
```

Without `--cost` the helper prints only the IR columns and the graph numbers
(about 2 minutes); two runs produce identical rows and byte-identical
`imports.dot`, `imports.svg`, and `sccs.dot`. With `--cost` it adds one
depth-1 Apalache run per target (about 12 minutes in total). All captures land
under `tmp/quint-lean-models/baseline/` (untracked): per target
`<target>/ir.json`, `compile.log`, and `apalache/{verify.log,server.log,
client.time,server.time,server/<run>/intermediate/}`; the graph as
`imports.dot`, `imports.svg`, `sccs.dot`. The baseline run's output is
`cost-run.txt`; the IR-only determinism run is `ir-run1.txt`.

### What the helper measures

- **IR.** Targets are every `model:verify:*` script in `package.json` plus the
  intent alphabet `compileLaws` target. For each, the helper runs
  `quint compile <file> --main=<m> --invariant=<inv> --target=json` and keeps
  **stdout**. That stdout is the same JSON `quint verify` submits as
  `source.content`: the one flattened main module plus the `table`, `types`,
  and `effects` maps. `quint compile --out` is a different shape on 0.32.0: it
  writes the 36 unflattened modules next to the flattened maps. `quint parse
  --out` has no `types` or `effects` at all. Evidence for dpio:
  `probe/ir-variants.txt`.
- **IR MB** is the file size. Per-key sizes are compact re-serializations.
  "distinct" counts distinct JSON values, as the payload doc does.
- **defs** counts `def` declarations in the flattened main module.
- **closure** counts the modules reachable from the main module in the import
  graph.
- **variants used/present**: "present" means sum-type labels that occur in any
  type in the `types` map. "Used" means the subset that the flattened module
  constructs (`variant`) or matches (`matchVariant`).
- **rec fields used/present** works the same way for record field names.
  "Used" means fields read by `field`, updated by `with`, or built by `Rec`.
- **Cost.** The helper starts its own Apalache 0.56.1 server on port 8823 under
  `/usr/bin/time -v` with `WRITE_INTERMEDIATE=true` and `OUT_DIR` set. It then
  runs `quint verify ... --max-steps=1 --server-endpoint=localhost:8823` under
  `/usr/bin/time -v` and a 600 s `timeout`. The **wall** column is the client's
  wall time, which covers quint's own compile plus the Apalache check.
  **Apalache RSS** is the server JVM's peak, including Z3's native memory. The
  verdict counts only when the log has an `[ok]` line; exit 0 without one is
  reported as FAIL. **inline .tla** is the size of the last
  `*_OutInlinePass.tla` (pass #6). The intent target runs with `-Xmx16g`.

### How the intermediate output was obtained on 0.56.1

`quint verify --apalache-config <file>` with
`{"common": {"write-intermediate": true, "out-dir": "<abs>"}}` (the 0.56.1
`Config$Common` field names) returns `[ok]`, but it writes no files: no out-dir
and no run directory appear (`probe/apalache.json`, `probe/hello.log`). The
server ignores the `common` section of the RPC config. The env-var route works.
Start `apalache-mc server` yourself with `WRITE_INTERMEDIATE=true
OUT_DIR=<dir>`, and quint connects to it instead of spawning its own. The
server then writes `server/<run>/intermediate/NN_Out<Pass>.{tla,json}` for
every pass (`probe/server.log`, `probe/envout/`). The helper uses that route.

## How to read the tables

Both tables (baseline and final) use the same columns. "Better" says which
direction is an improvement; "neutral" means the number describes the model
and is not a score. No column has a pass mark except `verdict`.

| column | what it is | better |
|---|---|---|
| target | The verify target: a `model:verify:*` script, or the intent alphabet with `compileLaws`. | - |
| IR MB | Size of the JSON that quint sends to Apalache for this target. | lower |
| modules | Part of the IR: the flattened model text itself, in MB. | lower |
| table | Part of the IR: the map from every name use to its definition, in MB. | lower |
| types | Part of the IR: the inferred type of every expression, in MB. | lower |
| effects | Part of the IR: the inferred effect of every expression, in MB. | lower |
| types n / distinct | Entries in the `types` map, then how many are distinct values, with the share in percent. | n lower; percent higher |
| table n / distinct | The same for the `table` map. | n lower; percent higher |
| defs | `def` declarations in the flattened main module. | neutral |
| closure | Modules reachable from the target's main module through imports. | lower |
| variants used/present | Sum-type labels the model constructs or matches, over the labels its types carry. | present lower; ratio nearer 1 |
| rec fields used/present | Record fields the model reads, updates or builds, over the fields its types carry. | present lower; ratio nearer 1 |
| wall | Wall time of `quint verify` at depth 1: quint's compile plus the Apalache check. | lower |
| quint RSS GiB | Peak memory of the quint process. | lower |
| Apalache RSS GiB | Peak memory of the Apalache server, Z3's native memory included. | lower |
| inline .tla MB | Size of the TLA+ text after Apalache's inlining pass. | lower |
| verdict | `ok (N ms)` when Apalache printed an `[ok]` line; N is the check alone. Anything else is `FAIL`, an exit 0 with no verdict line included. | only `ok` is good |

Reading notes:

- **IR MB is a cost on the quint side, not a predictor of check time.**
  Between the baseline and the final table main's IR fell 58%, its wall time
  11% and the check itself 8%; the two tables differ by the layout change of
  bead dpaa2-controlplane-irx and by the toolchain bump together.
- **modules against the rest.** `modules` is the model; `table`, `types` and
  `effects` are bookkeeping quint adds. A low distinct percent means quint
  writes the same value many times; that share is quint's to fix, not the
  models'.
- **defs is not a score.** A drop that no change intended means something was
  lost.
- **used/present.** "Used" is what the model needs. "Present" above "used" is
  vocabulary the target loads and never touches; a smaller closure lowers it.
- **Apalache RSS against the heap.** The server runs with a 4 GiB heap by
  default (16 GiB for the intent target). RSS can pass the heap because Z3's
  memory sits outside it. A target at or above 4 GiB has no room left at the
  default heap.
- **inline .tla against modules.** Below 1x, inlining shrinks the model.
  Several times `modules` marks a target where inlining multiplies the text.
  `none` means the pass did not finish.
- **wall has a ceiling.** The helper stops a target after 600 s.

## Baseline table

MB = 10^6 bytes; RSS in GiB. Ratios in parentheses are distinct/entries.

| target | IR MB | modules | table | types | effects | types n / distinct | table n / distinct | defs | closure | variants used/present | rec fields used/present | wall | quint RSS GiB | Apalache RSS GiB | inline .tla MB | verdict |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| main | 157.17 | 1.65 | 60.18 | 89.72 | 5.61 | 32,160 / 1,828 (5.7%) | 12,134 / 3,829 (31.6%) | 323 | 28 | 30/224 | 43/154 | 5:46.03 | 1.53 | 6.15 | 0.66 | ok (321528ms) |
| dprc | 3.78 | 0.17 | 1.46 | 1.80 | 0.35 | 2,061 / 221 (10.7%) | 731 / 252 (34.5%) | 89 | 1 | 20/49 | 19/32 | 0:04.97 | 0.21 | 0.78 | 0.02 | ok (3940ms) |
| dpni | 4.62 | 0.17 | 1.58 | 2.47 | 0.40 | 2,676 / 397 (14.8%) | 956 / 454 (47.5%) | 101 | 4 | 42/100 | 16/53 | 0:08.22 | 0.23 | 2.26 | 0.32 | ok (6513ms) |
| dpmac | 3.57 | 0.10 | 1.46 | 1.78 | 0.22 | 1,415 / 204 (14.4%) | 569 / 248 (43.6%) | 85 | 3 | 33/58 | 20/55 | 0:03.31 | 0.20 | 0.74 | 0.01 | ok (2282ms) |
| link | 116.64 | 0.48 | 44.51 | 67.53 | 4.11 | 23,996 / 1,667 (6.9%) | 9,224 / 3,125 (33.9%) | 113 | 21 | 36/232 | 41/152 | 0:34.23 | 1.19 | 1.72 | 0.06 | ok (15601ms) |
| dpbp | 104.95 | 0.89 | 40.13 | 60.06 | 3.88 | 22,717 / 1,584 (7.0%) | 8,710 / 2,941 (33.8%) | 122 | 24 | 28/223 | 38/147 | 0:45.66 | 1.16 | 2.39 | 0.40 | ok (29326ms) |
| dpio | 105.33 | 0.59 | 40.46 | 60.39 | 3.89 | 22,717 / 1,584 (7.0%) | 8,710 / 2,994 (34.4%) | 108 | 23 | 32/223 | 39/147 | 0:33.73 | 1.19 | 2.13 | 0.19 | ok (17086ms) |
| dpsw | 3.84 | 0.32 | 1.24 | 2.05 | 0.24 | 1,568 / 212 (13.5%) | 593 / 270 (45.5%) | 91 | 3 | 29/58 | 33/33 | 0:23.65 | 0.25 | 3.86 | 2.36 | ok (22669ms) |
| dpdmux | 5.08 | 0.36 | 1.68 | 2.71 | 0.33 | 2,164 / 350 (16.2%) | 871 / 375 (43.1%) | 136 | 3 | 57/83 | 37/39 | 0:23.75 | 0.24 | 3.96 | 2.21 | ok (22537ms) |
| orchestration | 12.40 | 1.10 | 4.47 | 5.91 | 0.91 | 3,095 / 258 (8.3%) | 1,554 / 414 (26.6%) | 137 | 2 | 40/58 | 14/14 | 0:33.71 | 0.31 | 2.38 | 1.65 | ok (31903ms) |
| intent_alphabet (`compileLaws`) | compile fail | - | - | - | - | - | - | - | 14 | - | - | 0:19.21 | 0.89 | 0.26 | none | FAIL: exit 1, no verdict text |

The dpio row is 105.33 MB of `source.content`. The payload doc measured
~96.78 MB on quint 0.33.0 for the same spec; its ~117 MB figure is the whole
`config` string, not `source.content`.

## Import graph

Nodes are the 125 modules under `models/`. Edges come from the `import` and
`export` lines, with instance imports (`import machine(...)`) counted as edges.

- 125 nodes, 368 edges (`gc -n -e`); 221 edges remain after transitive
  reduction (`tred | gc -e`).
- 0 non-trivial strongly connected components (`sccmap -s`): the graph is
  acyclic.
- 2 weakly connected components (`ccomps -s -v`). `dprc_lifecycle` is the
  isolated one, with no imports, so its closure is 1.
- Fan-in, top 15: types 113, params 64, machine 61, intent_types 19,
  intent_refuse 10, intent_derive 9, dpni 8, intent_inventory 8, connect 7,
  intent_invariants 7, create_allocate 5, containment 4, dpseci 4,
  companions 3, dpdmux 3.
- Closure per target: see the table's `closure` column. Full member lists for
  the large targets are in `closures.txt`. `params` alone has a closure of
  19 modules because it imports all 16 family modules plus `types`.
- Rendering: `imports.svg`.

## Hotspots (ranked, facts only)

1. **main — wall time and Apalache RSS.** It takes 5:46 wall and 6.15 GiB
   server RSS, the highest on both. The BoundedChecker pass takes about 282 s
   of it, and Snowcat type checking about 28 s (`main/apalache/server.log`
   timestamps). Its IR is also the largest: 157.17 MB, 89.72 MB of it `types`.
2. **IR bytes — the `params` closure.** main, link, dpio, and dpbp exceed
   100 MB of IR. All four, and only these four, have `params` in their closure
   (closure 21–28). Every other measured target has a closure of 4 or fewer and an IR
   of 12.4 MB or less.
3. **Type-universe drag in the same four targets.** They carry 223–232
   sum-type labels and use 28–36 of them (13–16%). They carry 147–154 record
   fields and use 38–43. The small-closure targets use 41–69% of their
   variants.
4. **Inline output in dpsw and dpdmux.** Their post-inline TLA+ is the largest
   (2.36 MB and 2.21 MB), 7.3x and 6.1x their flattened `modules` bytes. Their
   server RSS (3.86 and 3.96 GiB) is the closest to the 4 GiB heap cap.
   orchestration comes next, with 1.65 MB of inline output, 1.5x its modules.
   In contrast, main inlines to 0.66 MB (0.40x) and dpio to 0.19 MB (0.32x).
5. **IR duplication.** `types` values are 5.7–16.2% distinct (main 5.7%), and
   `table` values 26.6–47.5%. The `types` map is the largest IR key for every
   target.
6. **Module fan-in.** `types` (113), `params` (64), and `machine` (61) are
   imported by most of the corpus. `machine` fan-in comes from the board
   scenario instances, which are off the verify path.
7. **intent_alphabet `compileLaws`.** This target cannot be measured on 0.32.0
   (see below).

## Could not measure

- **intent_alphabet `compileLaws`: IR, inline .tla, and Apalache verdict.**
  `quint compile` and `quint verify` both stop in the 0.32.0 flattener with
  `Internal error while flattening [QNT404] Name 'comp::companionDraw' not
  found` (`intent_alphabet/compile.log`, `intent_alphabet/apalache/verify.log`).
  Apalache never receives a request, so the 0.26 GiB server RSS is the idle
  server. `models/README.md` describes an InlinePass OOM for this target (bead
  dpaa2-controlplane-gqf.26). On today's tree, with 0.32.0, the run fails
  before Apalache. On a flattener error quint prints the unflattened source to
  stdout, which is why `intent_alphabet/ir.json` holds Quint text, not JSON.
- **write-intermediate through `--apalache-config`** is ignored on 0.56.1, as
  described above. The metric was taken through the env-var route instead, so
  it is not missing.

## Deltas

| bead | change | IR MB main / link / dpio / dpbp (before → after) |
|---|---|---|
| dpaa2-controlplane-1if | core record `ContainerState` renamed `DprcAttributes`; the dprc lifecycle sum keeps its name | 157.17 / 116.64 / 105.33 / 104.95 → 157.17 / 116.64 / 105.33 / 104.95 |
| dpaa2-controlplane-irx | each family machine moves to its own file (`families/<f>_lifecycle.qnt`, `dpni_scenario.qnt`, `dpni_rebuild.qnt`), so importing `params` loads no machine | 157.17 / 116.64 / 105.33 / 104.95 → 66.45 / 14.45 / 16.08 / 42.92 |
| dpaa2-controlplane-qhb | toolchain moves to quint 0.35.0 / Apalache 0.62.4; no model change | 66.45 / 14.45 / 16.08 / 42.92 → 66.51 / 14.47 / 16.10 / 42.95 |

### Recorded attempts (bead dpaa2-controlplane-t799.8)

A machine gains a record of the attempt behind a refused step: either a
state variable written by an announce step before it, or a field of the world
written by the refused step itself. Each machine is measured with the helper at depth 1 on
quint 0.35.0 / Apalache 0.62.4, before and after its change.

| machine | IR MB | wall | check ms | Apalache RSS GB | verdict |
|---|---|---|---|---|---|
| link | 14.47 → 15.53 | 0:14.57 → 0:15.46 | 11340 → 12106 | 1.34 → 1.03 | ok → ok |
| link, coded blockers | 15.49 → 16.20 | 0:15.36 → 0:18.68 | 12064 → 15263 | 1.33 → 1.53 | ok → ok |
| orchestration | 15.52 → 20.83 | 0:44.35 → 1:08.54 | 42107 → 65663 | 3.03 → 3.59 | ok → ok |
| dprc | 3.61 → 4.37 | 0:04.35 → 0:05.52 | 3488 → 4558 | 0.77 → 0.90 | ok → ok |
| dpdmux lifecycle | 5.09 → 5.97 | 0:23.05 → 0:27.26 | 21846 → 25970 | 4.23 → 3.83 | ok → ok |
| dpsw | 3.85 → 4.44 | 0:25.97 → 0:23.61 | 25004 → 22598 | 2.83 → 4.50 | ok → ok |
| main (connect blockers in core/connect) | 66.51 → 67.04 | 4:54.78 → 4:15.73 | 284334 → 245316 | 5.92 → 5.92 | ok → ok |
| link (blockers read from core/connect) | 16.20 → 16.12 | 0:18.89 → 0:17.77 | 15463 → 14327 | 1.51 → 1.61 | ok → ok |

The orchestration row also carries the set of families whose undo the
environment refuses, and the invariant `BLOCKERS_EXACT`, which ranges over
every pass. With the two variables alone the check took 44110 ms and the IR
was 19.13 MB; the invariant adds the rest.

The "link, coded blockers" row is bead dpaa2-controlplane-t799.8.1: the
attempt also carries the claimed `ConnectBlocker` set, and the invariant
`BLOCKERS_EXACT` ranges over every pair of the three ends. Its before is the
tree with the first link row applied.

The dprc line is bead dpaa2-controlplane-t799.8.3: the world record gains a
field that names the verb each refused step tried, with no new variable.

The dpdmux lifecycle line is bead dpaa2-controlplane-t799.8.4: the world
record gains a field that holds the request of a refused create and the
intent of every drift judgment, accepted or refused.

The dpsw line is bead dpaa2-controlplane-t799.8.6: the refused create
records its cfg. Each figure is one sample. The Apalache RSS rose from 2.83
to 4.50 GB while the check time fell from 25004 to 22598 ms.

The dpseci lifecycle has no line: bead dpaa2-controlplane-t799.8.5 gives its
world record a field that holds the cfg of a refused create, but the machine
has no `model:verify` script and no Apalache target, so the helper measures
nothing for it.

The dpni scenario module has no line for the same reason: bead dpaa2-controlplane-t799.8.7
gives its world record a field that holds the input of a refused create, but
the module has no `model:verify` script, so the helper measures nothing for it.

The main and the second link lines are bead dpaa2-controlplane-t799.8.8. The
three refused dpdmux edge runs moved to `families/dpdmux_scenario.qnt`, which
declares the attempt variable, so the core machine is unchanged. The connect
blockers moved to `core/connect.qnt`. Each figure is one sample. The scenario
module is not a helper target. `pnpm model:verify:dpdmux` checks its
`BLOCKERS_EXACT` by Apalache at depth 1 with the module's own init and step,
after the lifecycle machine: verdict NoError, check 153087 ms, wall 2:41 in
one sample. It was also checked by simulation, 200 samples of 40 steps, with
no violation.

## Final table on quint 0.35.0 / Apalache 0.62.4

Bead dpaa2-controlplane-qhb re-ran the helper on the bumped pins, with the
model tree of bead dpaa2-controlplane-irx. The columns and units are those of
the baseline table.

Toolchain: quint 0.35.0 (`pnpm exec quint`), Apalache 0.62.4 from
`~/.quint/apalache-dist-0.62.4`, default heap `-Xmx4096m` (the 0.62.4
launcher keeps that default); OpenJDK 25, node 26.13.1, pnpm 12.23.0,
Python 3.14.10. Same host, serial runs on an otherwise idle host. Measured
2026-12-05.

```sh
python3 -I models/helpers/quint-metrics.py --cost --out-dir <absolute-dir>
```

The run took 18:32 wall. Two `--only dprc` runs agree on every IR column and
on the import graph.
`--out-dir` must be absolute: the helper starts the Apalache server with the
run directory as its working directory, so a relative path breaks the
server's `/usr/bin/time -o` file and quint spawns its own server instead.

The helper reads the Apalache version from `package.json`
`config.apalache_version`; before bead dpaa2-controlplane-qhb it named the
0.56.1 install directly. No other helper change was needed: 0.35.0's
`quint compile --target=json` stdout parses with the same keys.

The columns are explained in "How to read the tables" above.

| target | IR MB | modules | table | types | effects | types n / distinct | table n / distinct | defs | closure | variants used/present | rec fields used/present | wall | quint RSS GiB | Apalache RSS GiB | inline .tla MB | verdict |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| main | 66.51 | 1.65 | 24.31 | 38.34 | 2.21 | 12,257 / 679 (5.5%) | 4,260 / 1,289 (30.3%) | 323 | 28 | 30/85 | 43/77 | 5:07.41 | 0.90 | 6.10 | 0.67 | ok (297066ms) |
| dprc | 3.61 | 0.17 | 1.40 | 1.70 | 0.34 | 1,893 / 184 (9.7%) | 681 / 202 (29.7%) | 89 | 1 | 20/20 | 19/19 | 0:04.33 | 0.20 | 0.87 | 0.02 | ok (3467ms) |
| dpni | 2.78 | 0.17 | 0.91 | 1.42 | 0.27 | 1,931 / 333 (17.2%) | 671 / 371 (55.3%) | 101 | 4 | 42/97 | 16/49 | 0:07.30 | 0.21 | 1.72 | 0.32 | ok (6229ms) |
| dpmac | 3.56 | 0.10 | 1.46 | 1.77 | 0.23 | 1,387 / 202 (14.6%) | 567 / 246 (43.4%) | 85 | 3 | 33/58 | 20/55 | 0:03.13 | 0.21 | 0.76 | 0.01 | ok (2154ms) |
| link | 14.47 | 0.48 | 5.09 | 8.41 | 0.48 | 3,114 / 386 (12.4%) | 999 / 434 (43.4%) | 113 | 21 | 36/94 | 41/76 | 0:14.47 | 0.34 | 1.33 | 0.06 | ok (11310ms) |
| dpbp | 42.95 | 0.89 | 15.98 | 24.87 | 1.20 | 6,879 / 439 (6.4%) | 2,517 / 852 (33.8%) | 122 | 24 | 28/86 | 38/75 | 0:31.75 | 0.55 | 2.43 | 0.40 | ok (25592ms) |
| dpio | 16.10 | 0.59 | 5.28 | 9.71 | 0.52 | 3,106 / 428 (13.8%) | 1,028 / 496 (48.2%) | 108 | 23 | 32/84 | 39/73 | 0:19.67 | 0.38 | 1.83 | 0.19 | ok (15494ms) |
| dpsw | 3.85 | 0.32 | 1.24 | 2.04 | 0.25 | 1,568 / 212 (13.5%) | 593 / 270 (45.5%) | 91 | 3 | 29/58 | 33/33 | 0:24.43 | 0.26 | 3.89 | 2.36 | ok (23489ms) |
| dpdmux | 5.09 | 0.36 | 1.67 | 2.70 | 0.35 | 2,164 / 350 (16.2%) | 871 / 375 (43.1%) | 136 | 3 | 57/83 | 37/39 | 0:21.53 | 0.25 | 4.14 | 2.21 | ok (20346ms) |
| orchestration | 12.41 | 1.10 | 4.47 | 5.91 | 0.93 | 3,095 / 258 (8.3%) | 1,554 / 414 (26.6%) | 137 | 2 | 40/58 | 14/14 | 0:33.04 | 0.31 | 2.41 | 1.68 | ok (31288ms) |
| intent_alphabet (`compileLaws`) | 62.15 | 2.18 | 14.23 | 43.00 | 2.74 | 15,418 / 2,589 (16.8%) | 5,105 / 2,024 (39.6%) | 415 | 14 | 128/204 | 138/153 | 9:25.51 | 1.31 | 16.80 | none | FAIL exit=1 error: Ran out of heap memory: Java heap space |

The dpmac IR columns above no longer hold: one sample of
`quint-metrics.py --only dpmac` reads 4.21 MB (modules 0.10, table 1.80,
types 2.05, effects 0.25; variants present 66).

Facts the table shows:

- Every `model:verify` target ends in an Apalache `[ok]` verdict at depth 1.
  main stays the costliest: 5:07 wall and 6.10 GiB server RSS; quint reports
  297 s for the check itself.
- main, link, dpio and dpbp move by at most 0.03 MB of IR against the irx
  Deltas entry. Against the baseline table, dprc shrinks 3.78 → 3.61 MB and
  dpni 4.62 → 2.78 MB; dpmac, dpsw, dpdmux and orchestration stay within
  0.01 MB.
- "variants present" and "rec fields present" fall for most targets against
  the baseline table (main 224 → 85 labels, dprc 49 → 20). The `types` map
  holds fewer entries (main 32,160 → 12,257). This run does not separate the
  share of the irx file split from the share of quint 0.35.0.
- The import graph is unchanged: 125 nodes, 368 edges, 221 after transitive
  reduction, acyclic, 2 weakly connected components, the same fan-in top 15.
- **intent_alphabet `compileLaws` now compiles** (62.15 MB IR, 415 defs) and
  reaches Apalache. Under `-Xmx16g` the server passes SanyParser,
  TypeCheckerSnowcat, ConfigurationPass and DesugarerPass, enters InlinePass
  and runs out of heap after 8:21 in it: `Ran out of heap memory (max JVM
  memory: 17179869184)`. quint exits 1 with `error: Ran out of heap memory:
  Java heap space`; wall 9:25.51, server peak RSS 16.80 GiB, no
  `*_OutInlinePass.tla` written. This is the InlinePass heap wall of bead
  dpaa2-controlplane-gqf.26; the restructure is bead dpaa2-controlplane-yvc.

## Depth above 1 on quint 0.35.0 / Apalache 0.62.4

Every `model:verify` script checks depth 1: the initial state and one step.
This table shows what depth 2 and depth 3 cost on the same pins. Each run is a
plain `quint verify --max-steps=N`, one target at a time, with the default
4 GiB heap, a 600 s limit, and the server's peak RSS sampled every 2 s. main
is not in the table: it takes 5 minutes at depth 1 and was not tried deeper.

| target | state it carries | transitions | depth 2 wall / RSS GiB | depth 3 wall / RSS GiB | enabled at the last step |
|---|---|---|---|---|---|
| dprc | its own record | 29 | 0:06 / 0.69 | 0:07 / 0.73 | 23 |
| dpni | its own record | 7 | 0:07 / 0.77 | 0:07 / 0.79 | 7 |
| dpmac | its own record | 6 | 0:05 / 0.78 | 0:05 / 0.73 | 6 |
| link | its own record | 8 | 0:17 / 0.90 | 0:17 / 1.05 | 7 |
| dpsw | its own record | 10 | 0:10 / 0.78 | 0:10 / 1.13 | 10 |
| dpdmux | its own record | 14 | 0:10 / 0.95 | 0:11 / 0.98 | 9 |
| orchestration | its own variables | 19 | 0:44 / 1.91 | 1:14 / 2.25 | 11 |
| dpio | the whole board | 6 | 0:34 / 2.80 | 1:03 / 4.20 | 5 |
| dpbp | the whole board | 12 | 1:52 / 3.62 | no verdict in 600 s / 4.78 | 9 (at step 2) |

Facts the table shows:

- Every run that ends has the verdict `NoError`.
- The deeper runs are not empty. "Enabled at the last step" is the number of
  transitions Apalache picks from at that step; dprc still has 23 of its 29.
- Cost under depth follows the state a machine carries, not the size of its
  domain. The six family machines with a record of their own stay within 17 s
  and 1.2 GiB at depth 3, dprc with its 29 transitions included. dpio has 6
  transitions and 2 invariants and is the second most expensive: its state is
  `CoreState`, the map of every object of every family, and each step makes
  that map larger. dpbp is the shared pool machine, which dpmcp and dpcon
  instantiate too; it carries the same state and gets no verdict at depth 3
  within the limit.
- dpsw and dpdmux use about 1 GiB here and 3.9 and 4.1 GiB in the final table.
  The final table's runs also make Apalache write its intermediate output;
  these runs do not. The difference is not broken down further.

## Recommendation: where the next gains are

### What the layout work gave, and what it did not

Bead dpaa2-controlplane-irx moved each family machine to its own file.

- For: main's IR fell 58%, and link's and dpio's about 86%. Importing
  `params` loads no machine. The quint side of a verify run is lighter.
- Against: between the baseline and the final table main's wall time fell 11%
  and the check itself 8%, and that is the layout change and the toolchain
  bump together. Peak server memory did not move (6.15 to 6.10 GiB). The
  inlined TLA+ did not shrink. One file move reached about 640 citations of
  model files in Rust comments and docs.
- So: further layout work returns less on check time than it did on size.
  Most of the IR that remains is repetition in how quint writes it (the
  `types` map of main is 5.5% distinct).

### What is upstream's and what is ours

- Upstream: sharing of repeated values in the IR; the memory of Apalache's
  inlining pass on a deep call tree.
- Ours: what the frozen traces cover, how deep the checks go, the state a
  machine carries, and the call shape of the compile laws.

### Where to focus instead

Two questions decide how much the models are worth. Fidelity: does the code
follow the model? Confidence: does the model itself hold? Fidelity comes
first, because a model checked deeper says nothing about code that does not
follow it.

| focus | question | gain | cost | bead |
|---|---|---|---|---|
| Every refusal and option token reaches a frozen trace | fidelity | The replay checks the code on paths no trace holds today: 63 of 111 tokens reach none | New traces and a coverage test to keep | dpaa2-controlplane-t799.1 |
| The engine performs a declared rename | fidelity | A behaviour the model has and the code lacks stops passing unseen; replay cannot see what no trace contains | An engine change with its own proposal | dpaa2-controlplane-fchi |
| Readers stop assuming what the model guarantees | fidelity | 56 places where a reader or test would accept a wrong trace | Rust-only work across thirteen readers | dpaa2-controlplane-dla.3 |
| Each trace keeps its own reach | fidelity | A sampler or toolchain change cannot thin one trace behind the others; done for the key traces, weak for the edit sweeps | One expectation table per trace family | dpaa2-controlplane-t799.6 |
| Depth above 1 where the state is compact | confidence | Depth 3 costs seconds for six family machines and about a minute for orchestration | Longer ladder; a depth to choose and justify per machine | dpaa2-controlplane-lqs.5 |
| A compact state for the pool machine and dpio | confidence | Depth for four more families from two changes; the dpio code has no per-object identity, so the model would sit closer to it | The state shape changes, so their frozen traces are re-frozen; the tie to the core operations must be kept another way | dpaa2-controlplane-lqs.5 |
| Witnesses on the family machines | confidence | The random walks of `model:simulate` get a reach count; today nothing says what they visit | Witness definitions per machine | dpaa2-controlplane-lqs.5 |
| The compile laws under Apalache | confidence | A symbolic verdict for the three laws of the planner | Cheapest first: one law per run, then one compile per law, then a wrapper that holds the plan in state | dpaa2-controlplane-yvc |

### What not to spend on

- More file splits for size alone.
- Removing star imports: no IR gain was measured.
- A symbolic run at smaller bounds as a replacement for the full one. It
  checks a smaller model and can only be an extra rung.
