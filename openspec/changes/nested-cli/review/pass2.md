# Pass 2 — CLI architecture and library boundary (nested-cli at 40474ea)

All paths are relative to the repository root.

**Tooling limitation:** this pass agent had no shell (Read/Grep/Glob only). Mandate (c) is classified from the current tree, in-code bead/task citations, tasks.md admissions, and the brief's commit naming. The one unattributed crate (dpaa2-config) was resolved by the main loop. See "Main-loop resolution" at the end.

## Verdicts on the mandates

**(a) Modular by outcome (R31, D17): HOLDS, with one guard hole.**
- The module tree mirrors the command tree exactly:
  - intent/{check,plan/,apply/,status}
  - object/families/<family>.rs
  - mc/{version,objects,capacity,backend,wait_ready}
  - systemd/service/{plan,apply}
- Shared modules (report/, error/, board.rs, trace.rs, context.rs, cli.rs) import no command module.
  - A grep over them for `crate::{intent,object,mc,systemd}::` is empty.
  - cli.rs imports the four parents, but only as the root dispatch, which is the design.
- The layout tests exist at `crates/dpaa2-cli/tests/cli/layout.rs`.
  - Self-checks prove that each scan detects a violation: `the_module_walk_names_a_command_without_a_module` and `the_reach_scan_names_another_command`.
  - The swallow scan (5.5.1) and the single-config-default test (4.1.2) sit beside them.
  - The systemd::service → intent allowance and the object-family carve-out are encoded at layout.rs:73-76.
- The guard hole is PASS2-F1.

**(b) Written once (R27, R31): HOLDS.** There is exactly one declarative table per contract:

| Table | Where it is defined | Where it is used or held |
|---|---|---|
| `commands!` | commands.rs:57 | The root at cli.rs:43, plus all four parent levels: intent/mod.rs:23, mc/mod.rs:4, systemd/mod.rs:4, systemd/service/mod.rs:8 |
| `families!` | object/table.rs:17, rows at :72-89 | `ROWS` is exported for the table-against-library test |
| `report!` | report/mod.rs:242 | — |
| `error_codes!` | error/mapping.rs:127 | Held to the library's `ERROR_VARIANTS`/`REFUSAL_VARIANTS` by coverage tests at mapping.rs:416,425 |

- `displayed!` and `details!` are the slot-binding halves of the one catalogue contract, not a second table.
- No hand-written dispatch over commands or families exists.
- Verb dispatch is generic per verb trait: `list::run::<F,P>` and `show::run::<F,P>` in object/dispatch.rs.

**(d) Sans-io and the run function: HOLDS except carry 3.**
- main.rs is the single environment read point (color variables only, D2).
- main.rs calls `dpaa2_cli::run(args, terminal, provider, stdout, stderr) -> Exit` (lib.rs:39).
- Reports go to stdout only, via `Outcome::conclude` (commands.rs:38).
- Diagnostics ride a tracing subscriber bound to the injected stderr through `SharedWriter` (lib.rs:98-110).
- The one breach is the test hold. `engine::test_hold_from_env()` reads the process environment from inside the run (passes.rs:150). `run_test_hold` prints with `eprintln!`, past the injected stderr (engine.rs:2960/2964).

**(e) Carry 4: the step's name is lost at the `?` operator in `passes()` (passes.rs:178-244).**
- Each of the ~15 engine entries propagates a bare `dpaa2_api::core::error::Error`.
- `Run::Failed { error, disposition }` (passes.rs:53-56) carries no step.
- The Recording seam cannot supply the act. `record` is "Called only on a verb that returned Ok" (recording.rs:69-71), and a failed verb appends nothing. That is by spec ("A failed verb leaves no journal row"), tested at recording.rs:585,752.
- The CLI already knows the step: `passes()` has one stage per pass, in engine order.

## Findings

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| PASS2-F1 | `crates/dpaa2-cli/tests/cli/layout.rs:44-82` (`reaches`, blind spots self-declared at :42-43); grouping idiom at `crates/dpaa2-cli/src/intent/apply/passes.rs:31-34` | constraint-hole | — | carries-cost (a grouped import `use crate::{intent::check, …};` evades the chain parser, so the layout test would not fail on it) | fix-in-change: expand `crate::{…}`/`super::{…}` groups in `reaches`, or reject any grouped import whose braces contain a parent name | self-check case `reaches(&["mc","version"], "use crate::{intent::check};") == ["intent::check"]` in `the_reach_scan_names_another_command`; red before, green after |
| CARRY-3 | library: `crates/dpaa2-tools/src/engine.rs:2921-2967` (env read :2948, `eprintln!` :2960/:2964); CLI: `crates/dpaa2-cli/src/intent/apply/passes.rs:150,192-194`; board consumer `models/board/V-ROLLBACK-1/V-ROLLBACK-1.sh:393` | leak + R23 breach | — (library half predates the span: bead dpaa2-controlplane-lah.30; this span rewired its call into passes.rs) | breaks-a-claim | fix-in-change, shape below | `grep -rn 'env::var\|eprintln!' crates/dpaa2-cli/src crates/dpaa2-tools/src` hits only main.rs; `grep -rn 'TEST_HOLD' crates/dpaa2-tools/src` empty; V-ROLLBACK-1 offline preflight green against the witness build |
| CARRY-4 | `crates/dpaa2-api/src/contract/recording.rs:69-71`; `crates/dpaa2-cli/src/intent/apply/passes.rs:53-56`; loss point `passes.rs:178-244` | constraint-hole | — | misleads-a-reader | split: naming the step = fix-in-change (CLI only, inside R27); naming the object being acted on = drop-to object-mutations tasks.md (new line), because the seam's success-only rule is protected (plan-rollback D3/D4) | unit test with a fake that fails the Nth create: the error report names the step; the run-failure catalogue detail gains a `step` slot vetted under `api/error/` |

**CARRY-3 fix shape** (merges PASS1-F1):
1. Delete `test_hold_from_env` and `run_test_hold` from dpaa2-tools. Keep `parse_test_hold` as a pure function, or move it to dpaa2-cli together with its strictness test.
2. dpaa2-cli gains a non-default cargo feature, for example `board-witness`.
   - Under it, main.rs (the one read point) reads `DPAA2CTL_TEST_HOLD_BEFORE_CHILD_POPULATION`.
   - main.rs passes `Option<Duration>` through `run` into `Context`.
   - A malformed value refuses through the catalogue.
3. The banners become `tracing::warn!`, so they reach the injected stderr and tests can capture them.
   - passes.rs keeps the hold at the same ordering point: after containers, before population (the ADR-0024 witness ordering).
4. The board build enables the feature, and V-ROLLBACK-1 step 2 states that it needs the witness build.

Open ruling for the user: the witness might have to live in the identical product binary the sitting proves. If so, drop step 2's feature gate and record an R23 exception instead. Steps 1 and 3 apply under either ruling.

**CARRY-4 fix shape:**
- `passes()` returns `Result<Ending, (Step, Error)>`, with a CLI-side `Step` enum holding one variant per engine entry: grow, ports, containers, population, links, switches, demuxes, container-prune, demux-prune, switch-prune, root-dpni-prune, shrink, pool-read, population-read, observe.
- Each `?` becomes a one-word `.map_err` tag.
- `Run::Failed` gains a `step` field, and the renderer fills the catalogue's `step` slot in plain words.
- No library edit is needed.

## (c) Library-hunk classification

| Crate | Hunk | Class | Admitting ruling/task | Verdict |
|---|---|---|---|---|
| dpaa2-tools | render/ and clap removed, frontend moved; gates answer as typed `Gate` (−6,341) | presentation-only move + typed surfacing | tasks 1.2.1 (bead zkxr.41), 1.3 (D1) | admitted |
| dpaa2-tools | engine.rs test hold (2921-2967) | behavior (test-only switch) | none in nested-cli; from before the span (lah.30) | CARRY-3 |
| dpaa2-tools | operator-string rewording | text-only | task 6.1 | admitted |
| dpaa2-api | typed refusal variants, published variant lists (f448aba, 64a67fe) | typed refusal surfacing, additions only | task 2.3.1 (zkxr.44) | admitted |
| dpaa2-api | counter-row mismatch carried model-first (+EXPECTED) | behavior (library carries more data) | task 5.3.1 (zkxr.49) | admitted |
| dpaa2-api | serde/JSON-contract additions on report inputs | presentation-only | tasks 2.1, 2.3 (D3, D6) | admitted |
| dpaa2-api | intent-check public compile function | — | task 3.1.1 parked (zkxr.45) | not shipped, consistent with the park |
| dpaa2-mc | one-read container listing `observe_objects` (c25b58c) | behavior (new read, addition only) | task 4.1.1 (zkxr.47); Recording forwards it without journaling (recording.rs:357) | admitted |
| dpaa2-mc | VFIO handoff waits for the child's device node, bounded poll + rescan nudge (8bd4a99) | behavior | `kernel.rs:240` cites zkxr.51 (task 5.10, fix what the sitting finds); policy sits in dpaa2-mc | admitted |
| dpaa2-hal | sysfs device-node primitives (+33/−6) | policy-free primitive additions serving 8bd4a99 | zkxr.51 | admitted |
| dpaa2-trace | JSON exporter behind the `json` feature, `SharedExporter`, `CaptureLog::attach` (+248/−7) | behavior (additive, feature-gated) | task 2.5 (D11); residence per ADR-0027 | admitted |
| dpaa2-config | +4/−14 | test-only (see the main-loop resolution) | task 6.2 | admitted |

No unadmitted behavior change was found.

## Architecture impact

| Modified component | Downstream impact | Risk |
|---|---|---|
| dpaa2-cli: new crate with the run seam, 5 macro tables and the layout tests | Uses dpaa2-tools, dpaa2-api, dpaa2-mc and dpaa2-trace only through their existing traits. Packaging and board suites now call `dpaa2ctl`. | Low |
| dpaa2-api `McControl::observe_objects` | Every `McControl` impl must forward it. The hand-written per-verb Recording forwarder makes this a manual checklist for every future verb. | Low now; a recurring cost per new verb |
| dpaa2-mc VFIO node wait (8bd4a99) | Changes the timing of child population. The wait is bounded and fails loud, naming the path. | Low–Medium; proven at the 5.10 sitting |
| dpaa2-tools: render removal, typed `Gate` | The CLI is now the only renderer. | Low |
| dpaa2-tools test hold | A test-only env switch ships in every product build. | High (CARRY-3) |
| `Run::Failed` without the step | The operator cannot tell which pass failed. | Medium (CARRY-4) |
| dpaa2-trace exporter | Used by `--trace` only; feature-gated. | Low |

## Footer

**Read:**
- The brief and pass1.md in full.
- tasks.md in full.
- dpaa2-cli: lib.rs, main.rs, commands.rs, cli.rs (head), object/{dispatch,table}.rs, error/refusal.rs (the macro sections), intent/apply/passes.rs, tests/cli/layout.rs.
- dpaa2-api: contract/recording.rs in full.
- dpaa2-mc: kernel.rs:225-284.
- dpaa2-tools: engine.rs:2917-2967.
- Targeted greps over dpaa2-hal, dpaa2-trace, dpaa2-config, and error/mapping.rs.

**Deliberately not read:**
- Snapshots and trycmd cases.
- The bodies of report/{table,json,cell,color}.rs.
- The bodies of the family modules.
- error/{catalogue,report}.rs (carry 2 belongs to Pass 4).
- Board suites, ADR texts, and object-mutations.

**Open questions:**
1. Carry 3 needs a user ruling: a feature-gated witness build, or a recorded R23 exception.
2. `details!` has a `_ => None` fallback. A new refusal variant would silently get the generic sentence. This is flagged to Pass 4's voice sweep.

## Main-loop resolution (added at save)
- The dpaa2-config span diff is `crates/dpaa2-config/tests/doc_examples.rs` only (+4/−14), in 7644d96 ("docs: the nested commands are what the docs show", task 6.2).
- It is test-only, it is admitted, and it is not a finding.
