# Tasks

## 1. B6 — one retry seam (design D1–D4)

- [x] 1.1 Write the compound-bound test first, red at today's behavior: a
      never-freeing fake portal under the full production composition
      (`Retrying<Teed<ReopeningPortal>>` shape) counts total open attempts
      and asserts the shared bound and an honest `PortalBusy.attempts`;
      verify it fails against the current compound (25 opens, attempts: 5).
- [x] 1.2 Add the retry module in dpaa2-mc: the `RetryPolicy` trait (runs an
      operation under a retryable-predicate, returns outcome plus
      attempts-ran), the shared-bounds `Default` implementation holding the
      relocated `PORTAL_OPEN_ATTEMPTS`/`PORTAL_OPEN_BACKOFF`, and the
      no-sleep test implementation; `restool.rs` imports the constants from
      the new home; verify `cargo build` and the module's unit tests green.
- [x] 1.3 Collapse the three loops into seam consumers: `ReopeningPortal::carry`
      stops looping (first collision maps to the busy refusal), the outer
      `Retrying` layer and the `PortalMc::open` probe consume the policy,
      the restool runner consumes the same seam behavior-identically, and
      `PortalBusy.attempts` is populated from attempts-ran; verify 1.1 turns
      green, the no-sleep impl replaces the hand-built pauseless test
      carriers, and all existing dpaa2-mc tests pass unchanged.
- [x] 1.4 Add the restool-exhaustion twin: the same held-portal condition
      driven through the restool leg exhausts after the same total attempts
      with the same typed refusal; verify both twins green and
      `scripts/checks/quality-floor.sh` passes.

## 2. B2 — embedded-input floor lane (design D5)

- [x] 2.1 Add the `scripts/checks/` lane that extracts every `include_str!`/
      `include_bytes!` target from tracked sources, resolves each against
      its crate root, and exits non-zero naming any target `git ls-files`
      does not track; wire it into `quality-floor.sh`; verify the lane is
      green at HEAD (the lah.34 fixtures are tracked by then) and red when
      pointed at a scratch tree with one deliberately untracked target.

## 3. B5 — vacuity lint reach (design D6)

- [x] 3.1 Generalize the vacuity lint from the V-ROLLBACK-1 reading to
      convention-based discovery: every rendered suite carrying a preflight
      is read, both mutation directions stay refusing, and the lint asserts
      its recorded reach so a suite dropping out is itself a failure;
      verify the lint names every preflighted suite in the board models
      tree and stays red on a vacuous-preflight fixture.
- [x] 3.2 Add the floor lane that executes the lint's test binary (scoped to
      that test) and align the board README's "every suite" sentence with
      the mechanism that now makes it true; verify `quality-floor.sh` runs
      the lane and the README cites it.

## 4. B4 — evidence durability (design D7)

- [x] 4.1 Commit the operator script that tars the campaign raw evidence
      into `~/dpaa2-board-evidence` and archives its own run record into
      the run's results dir (the one out-of-workspace write, ruled
      2026-11-29); verify by executing it and committing the record.
- [x] 4.2 Stamp the campaign-era `VERDICTS.json` banks with archive stamps
      per the ADR-0011 convention (pre-campaign nulls stay untouched) and
      add the bank-time refusal for unstamped entries; verify the check is
      red on an unstamped fixture and green over the stamped banks.
- [x] 4.3 Commit the V-MVP-1 rev-7 transcript as a fixture re-derived by a
      dedicated dpaa2-verify test (the rev-10 rollback-pin pattern); verify
      the named test re-derives the banked verdict offline, board-free.
- [x] 4.4 Re-point ADR-0024:85 and ADR-0011:61-63 from machine-local
      `results/` paths to stable bank ids; verify no `results/` citation
      remains in either ADR.

## 5. Integration close

- [x] 5.1 Full close: `quality-floor.sh` green end to end with the two new
      lanes, `openspec validate portal-evidence-hardening` passes, and the
      ROADMAP row for this change records its state.

## Workflow follow-up

- Implementation starts only after mc-portal-backend archives: this
  change's `mc-backend` MODIFIED delta resolves against the base spec that
  archive syncs, and `openspec validate --all` shows the dependency as an
  archive-order note until then (expected; it dissolves at that archive).
- This change closes through its own epic review before `/opsx:archive`,
  per the standing review-before-archive gate. [SUPERSEDED — the
  no-review-of-a-review ruling (2026-10-09, reaffirmed 2026-11-29): this
  change IS the mc-portal-backend review's follow-ups, so it archives
  directly with no epic review of its own.]
- A mid-implementation discovery outside B6/B2/B5/B4 files a bead outside
  this change for main-loop triage (design D8).
