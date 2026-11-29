# Proposal

## Why

The mc-portal-backend epic review (banked e203734, synthesis 2026-11-29) confirmed the campaign's substance but left four mechanization gaps that either let a confirmed defect class recur (machine-local green, silently compounding retry bounds, a vacuity lint that covers one suite while the README claims all) or leave banked verdicts without durable raw evidence. This change carries all of them in one closed scope so the review's findings land as mechanisms, not prose; its scope was fixed by the 2026-11-29 grilling and every item was re-derived live at HEAD before inclusion (B7 and the base-spec validate failures reproduced as moot and are excluded).

## What Changes

- **B6 — one retry policy, trait-shaped (ruled 2026-11-29).** A `RetryPolicy` trait in dpaa2-mc owns the single bounded busy-retry loop and reports attempts-ran; the shared bounds (5 attempts × 20ms, relocated out of `restool.rs`) become its `Default` implementation and a no-sleep test implementation replaces the hand-built pauseless carriers. `ReopeningPortal` loses its inner open loop, collapsing the compound 25-open worst case to the 5 restool parity implies; the restool runner and the probe open become consumers of the same trait. `PortalBusy.attempts` reports what actually ran. No external retry crate; no circuit breaker; nothing sinks into dpaa2-hal (policy-free charter).
- **B2 — floor lint: embedded test inputs are git-tracked.** A quality-floor lane fails when any `include_str!`/`include_bytes!` target is not tracked by git, making the F-B defect class (fresh-clone build breakage hidden by machine-local state) unrepresentable.
- **B5 — vacuity lint reach matches its claim.** The suite vacuity lint generalizes from the single V-ROLLBACK-1 reading to every preflighted suite, and the floor gains a lane that executes it, making the board README's "every suite" sentence true by mechanism.
- **B4 — banked evidence is durable.** The campaign raw-evidence tarball lands in `~/dpaa2-board-evidence` (ruled 2026-11-29); the unstamped campaign-era `VERDICTS.json` banks receive archive stamps per the ADR-0011 convention; ADR-0024:85 and ADR-0011:61-63 re-point from machine-local `results/` paths to stable bank ids; the V-MVP-1 rev-7 transcript is committed and offline-re-derivable by a named command.
- **Ruled moot, excluded by name (re-derived at HEAD 2026-11-29):** B7 semantic PLAN_DRIFT re-blesses (`PLAN_DRIFT = ["V-LINK-5"]` only, regeneration byte-identical); the three base-spec validate failures (`openspec validate --all` passes 17/17). Any mid-implementation discovery outside the four items files a bead outside this change.

## Capabilities

### New Capabilities

- `quality-floor`: the repository's mechanized offline gate floor — which lanes must run, what each lane refuses, and the floor's claim that green is reproducible from a fresh clone. Owns the B2 include-target lint and the B5 floor lane.

### Modified Capabilities

- `mc-backend`: "Retry and tolerance policy carries to the portal path" tightens from per-layer equivalence to composed equivalence — one injected retry policy bounds total open attempts across the stack, and the typed refusal reports the attempts that ran. (This requirement enters the base spec when mc-portal-backend archives; this change archives after it, per the locked ordering.)
- `mbt-harness`: ADDED requirements — every preflighted suite passes the vacuity lint (B5 suite side), and banked verdicts cite durable raw evidence (archive stamps, stable bank ids, committed re-derivable transcripts) (B4).

## Impact

- **Code:** `crates/dpaa2-mc/src/{restool.rs,portal_backend.rs}` plus a new small `retry.rs` (B6); `crates/dpaa2-tools/tests/` lint generalization (B5); a new floor check script under `scripts/checks/` wired into `quality-floor.sh` (B2, B5 lane).
- **Data/docs:** `models/board/VERDICTS.json` archive stamps, committed V-MVP-1 rev-7 transcript, `docs/adr/0011`/`0024` citation re-points (B4).
- **Out-of-workspace:** one evidence tarball written to `~/dpaa2-board-evidence` (explicitly ruled 2026-11-29).
- **Behavior:** portal worst-case open count drops 25 → 5 under a held portal; `PortalBusy.attempts` becomes honest. No restool-leg behavior change beyond consuming the shared trait.
- **Dependencies:** none added.
- **Sequencing:** proposal lands first so review beads have their home; implementation runs after mc-portal-backend archives (its `mc-backend` delta is this change's MODIFIED base).
