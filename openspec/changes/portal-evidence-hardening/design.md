# Design

## Context

See proposal.md — Why. All four items were ruled in the 2026-11-29 grilling (recorded on epic bead dpaa2-controlplane-lah's close-out comment); this document carries those rulings as decisions so parcels execute them without re-opening them. Constraints that shape the approach: dpaa2-hal is policy-free by charter (retry belongs to dpaa2-mc); the shared retry bounds today live in `restool.rs` (`PORTAL_OPEN_ATTEMPTS`/`PORTAL_OPEN_BACKOFF`) and are consumed by three hand-written loops (`Retrying::carry`, `open_retrying`, the restool runner loop); restool is scheduled for eventual deletion, so the surviving backend must own the policy; mc-portal-backend archives before this change is implemented, so this change's `mc-backend` MODIFIED delta resolves against the then-synced base spec.

## Goals / Non-Goals

**Goals:**

- Exactly one retry loop in the codebase, owned by a seam restool merely consumes.
- Each review finding lands as a mechanism (lint, lane, stamp check, test) that makes its defect class unrepresentable, not as prose.
- Every acceptance criterion is mechanically checkable (exit code, named test, lint refusal) and written at bead-filing time.

**Non-Goals:**

- No archive-gate work: F-A/F-B/F-C/F-J ride beads lah.33–.36 inside mc-portal-backend.
- No B7 work: ruled moot 2026-11-29 — at HEAD `PLAN_DRIFT = ["V-LINK-5"]` only, V-DPCI-1/V-DPRC-1 regenerate byte-identical, and the allowlist test forces a fresh user call if drift returns. No tree references exist to clean (verified by sweep).
- No base-spec validate work: ruled moot 2026-11-29 — `openspec validate --all` passes 17/17 at HEAD; the review's failures did not reproduce.
- No retry behavior change on the restool leg beyond consuming the shared seam.
- No VFIO/ioctl-portal transport work; no pacing strategies beyond the fixed shared bounds.

## Decisions

**D1 — The retry seam is a trait that owns the loop and reports attempts-ran.** A `RetryPolicy` trait in a small `dpaa2-mc` module runs a caller-supplied operation under a caller-supplied retryable-predicate and returns the outcome with the count of attempts made. Alternatives rejected: a parameters-only trait (`attempts()`/`backoff()`) keeps three loops alive, and two independently written loops composing is exactly how review finding F-F happened — the loop must exist once; an external crate (survey 2026-11-29: `backoff` unmaintained, `tokio-retry`/`tryhard`/`again` async-shaped, `backon` wraps its own sleeper abstraction, `retry` dormant and the same ~15 lines) adds a pinned dependency for one bounded fixed-pace loop, and library jitter/exponential defaults drift from the restool-parity pacing D9 requires; a circuit breaker protects sustained call volume in services, which a one-shot CLI convergence run does not have. Revisit trigger: a second transport that needs non-fixed pacing.

**D2 — Two implementations, both already demanded.** The production implementation holds the shared bounds (5 attempts × 20ms) and is the `Default`; a no-sleep test implementation replaces the hand-built pauseless test carriers. Entry points take the policy generically with the default, so existing callers do not change.

**D3 — The bounds move out of `restool.rs`; the hoist deletes the inner loop.** The constants relocate to the retry module; `restool.rs` imports them for as long as it lives (the surviving backend owns the bound, the dying one borrows). `ReopeningPortal::carry` stops looping — the first open collision maps to the busy refusal — and the outer `Retrying` layer owns the whole budget: at most the shared bound of opens per command, parity in composition with restool's loop. The standalone probe open in `PortalMc::open` consumes the same seam. `PortalBusy.attempts` is populated from the seam's attempts-ran count, never from the constant. HAL is untouched.

**D4 — The compound-bound test drives the full production stack.** One unit test under `Retrying<Teed<ReopeningPortal>>`-shaped composition counts total open attempts against a never-freeing fake and asserts the shared bound and the refusal's honest count; a twin asserts the restool leg exhausts after the same total. This is the F-F regression pin.

**D5 — The B2 lint is a floor script lane, not a cargo test.** A `scripts/checks/` lane extracts every `include_str!`/`include_bytes!` target from tracked sources, resolves each against its crate root, and fails naming any target `git ls-files` does not know. Rationale: the defect is machine-local state, so the check must not itself depend on a compiled test binary embedding the files — a plain tree-vs-index comparison catches the class before any compile.

**D6 — The vacuity lint discovers suites by convention, and the floor executes it.** The lint enumerates every rendered suite carrying a preflight (glob over the board models tree, no per-suite registration) and asserts its recorded reach, so a suite dropping out of reach is itself a refusal; the floor gains a lane that runs the lint test binary (scoped to that test, not the whole suite tree) so the verdict gates every seal.

**D7 — Evidence durability is stamp + fixture + replay, per the existing conventions.** The campaign raw-evidence tarball lands in `~/dpaa2-board-evidence` (surface ruled 2026-11-29; the one out-of-workspace write in this change). The unstamped campaign-era `VERDICTS.json` banks receive archive stamps per the ADR-0011 stamping convention, scoped to campaign-era banks — pre-campaign nulls stay as prior reviews left them. ADR-0024:85 and ADR-0011:61-63 re-point to stable bank ids (ADRs cite stable ids, never paths or hashes). The V-MVP-1 rev-7 transcript becomes a committed fixture re-derived by a dedicated `dpaa2-verify` cargo test, the same pattern as the rev-10 rollback pins; the bead names the exact test.

**D8 — Scope is closed; surprises exit the change.** Every item above was re-derived live at HEAD on 2026-11-29 before inclusion. A mid-implementation discovery that is not one of the four items files a bead outside this change for main-loop triage; riders do not attach to parcels.

## Risks / Trade-offs

- [Trait generics ripple through `PortalMc`/runner type signatures] → entry points take the policy as a defaulted generic; constructors keep their arity; the parcel spec bounds the diff to the retry module, the three loop sites, and the constants' residence.
- [Refactor creep into the restool leg while making it a consumer] → parcel acceptance includes behavior-identical restool tests green and a diff bounded to the loop swap.
- [Floor lanes grow floor runtime] → the B2 lane is pure text/git (fast); the vacuity lane compiles one named test binary only.
- [Stamping scope creep into pre-campaign banks] → D7 scopes stamps to campaign-era banks explicitly; pre-campaign nulls are out of scope by name.
- [`~/dpaa2-board-evidence` write surprises a future session] → the write is named in the proposal's Impact, the bead, and the operator script that performs it (operator actions are scripted).

## Migration Plan

Implementation starts only after mc-portal-backend archives (its `mc-backend` delta is this change's MODIFIED base; `openspec validate --all` reports the dependency as an archive-order refusal until then, which is expected and dissolves at that archive). Beads are worked one at a time to acceptance (B6 → B2 → B5 → B4 suggested; B6 first while the review context is freshest, evidence work last since it touches no code). Rollback is per-parcel git revert; no persisted state changes shape.
