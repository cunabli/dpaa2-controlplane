# Proposal

## Why

The portal campaign (#10 mc-portal-backend, #17 portal-carried-surface)
flipped all ten gated families, leaving exactly 37 migration-ledger rows
that still read restool as production backend: the six tier-C families
(dpaiop 8, dpci 8, dpdcei 6, dpdmai 6, dprtc 6, dpdbg 2) plus
`dpmng.get_version`. This change empties that column — the last
family-porting change — so the production engine can converge, observe,
and tear down the board with restool absent from the filesystem.
restool remains the verify-side oracle forever (standing rule). The
complete user-confirmed scoping record is bead
`dpaa2-controlplane-xf6b` (2026-11-29); this proposal reifies it and
does not reopen its decisions.

## What Changes

- Six new `dpaa2-hal` family sum modules (dpaiop, dpci, dpdcei, dpdmai,
  dprtc, dpdbg) beside the existing ten, with trace/tap decode
  vocabulary growing in step. All 36 tier-C verbs are already
  kernel-ioctl-allowlist ACCEPTED, so the whitelist-parity fence
  (ADR-0004 §8) holds with no VFIO consumer rig.
- Typestate-correct shapes, not bug-for-bug restool parity (user
  ruling): `CreateShape::Dpci` is options-less (DPCI-I2), `Dpdmai`
  demands explicit `num_queues` (DPDMAI-I5), dprtc/dpdbg are type-level
  singletons, asymmetric dpci pairs are refused at the type. Wire bytes
  coincide with restool's as a corollary of the typed vocabulary.
- ADR-0026 amendment first: a new terminal ledger backend value
  `unreachable` — the backend field means "which transport carries it,
  or proof none can" — scoped to the lx2160a silicon export, never the
  platform-neutral catalogue. dpaiop
  `get_attr`/`get_sl_version`/`get_state`/`close` take it on structural
  evidence (DPAIOP-I1 + the open-refusal; token unmintable on AIOP-less
  silicon). The other four dpaiop verbs flip via a refusal-differential
  sitting. All 8 dpaiop verbs stay encoded in the typed sums.
- `dpmng.get_version` flips as housekeeping on banked
  startup-assertion captures (the firmware assertion already rides the
  portal carrier); no sitting.
- Two sittings split by class, not size: S1 lifecycle (dpci pair +
  connect + reads, dpdcei with V-DPDCEI-1 probes riding, dpdmai, dpdbg
  with the 0x8 second-create calibration refusal); S2
  refusal+destructive (dpaiop refusal set, dprtc reads +
  create-refusal + destroy as the final act before the closing
  reboot), S2 only after S1 captures are banked and the verdict logic
  is re-proven offline. The eBPF capture tap referees true MC status;
  the 0x6↔errno mapping banks as a finding.
- Per-family vacuity rulings land in the spec before any sitting.
- teb.14 rescan hal-write rides this change: the `FslMcSysfs` bus
  write replaces the restool-routed fixed rescan path (ruling R-3.7-2).
- Register sweep in acceptance: every tier-C baseline unknown ends
  answered-by-sitting | moot-by-construction | trigger-anchored by
  condition, never by roadmap number.
- ROADMAP.md gains the "Restool endgame" section: feature-complete =
  #13 (this change) → #14 dpl-generation → debug-facility thin row;
  quality debts listed non-gating.
- OUT of scope: dpdbg dump/set (future debug-facility row), tier-C
  intent constructs (no dpci pseudo-link, no dpdmai DMA-offload),
  consumer-rig items.

## Capabilities

### New Capabilities

None — the tier-C port extends the existing backend and harness
capabilities; no new durable behavior boundary is introduced.

### Modified Capabilities

- `mc-backend`: the migration ledger gains the terminal `unreachable`
  backend value with structural-evidence gating (ADR-0026 amendment);
  the portal carries the tier-C control surface typestate-correct (new
  requirement); the bus rescan becomes a `FslMcSysfs` hal write; the
  campaign-end not-carried requirement drops its tier-C and
  restool-rescan carve-outs and states the restool-absent end-state.
- `mbt-harness`: the two class-split tier-C sittings with their
  ordering gate and destructive-last rule (new requirement); the
  vacuity-lint requirement gains the pre-ruled per-family non-vacuous
  observables; the capture-tap referee requirement extends to
  refusal-differential verdicts with the inferred-status check and the
  0x6↔errno banked finding; the named board unknowns requirement gains
  the register-sweep disposition rule.

## Impact

- `crates/dpaa2-hal`: six new `families/` sum modules; `FslMcSysfs`
  bus-write rescan primitive; watch the odd catalogue version nibbles
  (dpdmai.create v3 `0x90e3`, dpdcei.get_attr v2 `0x42`,
  dpdmai.get_attr v3 `0x43`).
- `crates/dpaa2-mc`: `portal_backend.rs` tier-C → `None` routing arms
  replaced per flip; `CreateShape` gains closed variants
  (Dpci, Dpdcei, Dpdmai, Dprtc, Dpdbg); Probe/WireRead gain tier-C
  read variants (design D4 precedent). All additive; no encapsulation
  rewrite.
- `crates/dpaa2-trace`: decode vocabulary grows with the new command
  words.
- `crates/dpaa2-verify`: S1/S2 suite rendering, vacuity rulings,
  refusal-differential verdict logic, register sweep.
- `data/` migration ledger: 37 rows flip to portal or `unreachable`.
- `docs/adr/ADR-0026`: amendment for the `unreachable` backend value.
- `docs/ROADMAP.md`: "Restool endgame" section.
- Beads: closes the teb.14 rescan hal-write rider; the quality-debt
  beads named in the scoping record stay open and non-gating.
