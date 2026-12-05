# Quint model metrics — baseline on quint 0.32.0 / Apalache 0.56.1

This file records the before-number for campaign quint-lean-models (bead
dpaa2-controlplane-lqs.1.1, ruling R-QLM-3 on bead dpaa2-controlplane-lqs.1).
Every later refactor bead reports its delta against the table below. It is a
recorded table only: nothing in CI reads it and no threshold gates on it.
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
