# Design

## Context

See proposal.md — Why, and ADR-0025 for the pinned posture. The trace
source is `mc-portal-backend`'s journal extension (raw frame pair +
decoded verb per actuation). The repo already owns every downstream
piece pointed forward: ITF replay through Rust twins, `lastVerbs`
resolution against `models/core/ioctl_policy.qnt`, and the rule-6
verdict re-derivation idiom. This change adds a trace producer and a
lift; it deliberately adds no new checking machinery kind.

## Goals / Non-Goals

**Goals:**

- Any journaled portal run is checkable against the models with one
  harness invocation, offline.
- A refusal is a triageable artifact: trace attached, step named, model
  reason stated.

**Non-Goals:**

- No online/streaming monitor: conformance runs over a completed journal,
  not inside the converge loop (the PObserve analogy stops at
  after-the-fact checking; an in-loop monitor is speculative).
- No model changes in this change beyond conformance entry points —
  findings drive model changes later, each on its own evidence.
- No restool-run lifting: the restool path's journal lacks frames; the
  capture tap covers it during the campaign and this oracle is the
  portal's. The banked bpftrace corpora (`models/board/**/*.mc`) are the
  one restool-era source that does carry full frame pairs — whether they
  lift is an open question below, not excluded here.

## Decisions

**D1 — Lift to the action level, verbs free along the way (ADR-0025
§1/§2).** The lift maps journal entries to the lifecycle/orchestration
action alphabet and resolves emitted verbs against the policy module in
the same pass. Alternative rejected: verb-level-only conformance — it is
roughly what `lastVerbs` already proves forward and detects no
model-gap class.

**D2 — The check is the existing twin-replay idiom pointed backward.**
The lifted trace replays through the Rust twins exactly like a frozen ITF
trace, with the admission verdict re-derived per step (rule 6). No new
checker: one trace adapter from the journal's shape to the replay
harness's input shape.

**D3 — Disposition split: new traces find, frozen traces gate (ADR-0025
§3/§4).** First refusal of a live trace files a finding bead with the
trace attached (the ambivalence-goes-to-ADR class routes open verdicts to
an ADR/RFC); promotion is an explicit act recording the admission
verdict; promoted traces join the standing `cargo test` replay set.

**D4 — Lift totality is itself judged.** An unliftable journal entry
(verb or operand the alphabet cannot express) is a first-class finding,
not a skip: silence on unliftable steps would make the oracle lie by
omission. The lift's own coverage is checked by lifting the frozen
forward traces' expected journals round-trip.

## Risks / Trade-offs

- [Finding queue rots and the model silently diverges] → findings are
  beads with the trace attached; the standing triage rules own them;
  ADR-0025 names this the watch item.
- [The lift is a judgment that can be wrong] → rule-6 obligations: twin
  re-derivation plus the D4 round-trip fixture over forward traces.
- [Observed-value granularity may under-determine the model post-state]
  → under-determined fields compare as honest-unknown, never defaulted;
  a chronic under-determination is finding material for the journal's
  observation shape.

## Open Questions

- Which machine lifts first (lifecycle vs orchestration) — pick at apply
  time from what the first migrated family's runs exercise; the specs
  cover both and the order does not change tasks.
- The triad closure (commutation). A sitting rendered from an ITF trace
  carries two routes to the same action sequence: model → renderer →
  board (the forward path) and board → lift (the reverse path). Aligning
  them step-wise checks the two abstraction maps against each other and
  localizes a disagreement to one leg — model law, renderer, codec, or
  lift — where today a suite FAIL leaves that triage to a human. D4's
  round-trip covers only the synthetic half (expected journals of frozen
  forward traces); the live half over a real sitting is unscoped. Settle
  at the apply-time grilling whether it joins this change's check or
  waits for its own change.
- Whether the check executes the models natively. D2 replays lifted
  traces through the Rust twins, which judges the trace against a
  translation of the model rather than the model itself — the one leg of
  model↔rust↔hardware where the translation is the thing under test. The
  alternative: the lift generates a quint run (`init.then(...)`, each
  step's expected outcome pinned to the observed MC status), making
  quint's own enabledness judgment the oracle with no Rust mirror in the
  loop. Known ceiling: generated-run size against the parked upstream
  20MB-payload limit — the housekeeping fold keeps runs small. Grill
  before task 2.1 pins D2's shape.
- Which sources lift beyond the journal. The banked `.mc` capture
  corpora could seed the conformance check before the first migrated
  family produces a journal, from already-banked hardware evidence.
  Their known projection comes with them: the tap films only restool
  (`comm` filter), so kernel-driver MC traffic is invisible and model
  steps may lack a captured twin; the housekeeping fold (opens, closes,
  reads below the action level) and token→object attribution are then
  shared infrastructure with the journal lift, designed once so the two
  sources cannot diverge silently.
