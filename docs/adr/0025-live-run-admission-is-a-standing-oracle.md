# ADR-0025: Live-run admission is a standing oracle; a refused step is a finding

- **Status:** Accepted — grilling session for OpenSpec changes
  `mc-portal-backend` and `trace-consolidation` (formerly
  `portal-trace-conformance`); disposition amended at the
  `trace-consolidation` grilling (ledger bead `dpaa2-controlplane-wbh9`)
- **Supersedes / relates to:** ADR-0002 (the formal-methods process this
  extends); ADR-0004 §3 (the differential gate this complements);
  process rule 6 (judgment self-application — verdicts are re-derived,
  never trusted structurally)

## Context

Model-based testing runs forward: the models generate traces, the harness
replays them against the board, and frozen ITF traces gate regressions.
That direction can only exercise behavior the model already imagines. The
native portal transport makes the reverse direction cheap: the actuation
journal records every MC command and response as byte-faithful values, so
a real run is a trace — producible without instrumentation, from any
converge.

A real trace checked against the model answers a question the forward
direction cannot: did the system do something the model does not admit?
A refusal is ambiguous by construction — it means a code defect, a
missing constraint in the model, or firmware behavior nobody has
characterized — and no mechanized check can tell those apart.

## Decision

1. **Live-run admission is a standing oracle class.** A journaled run is
   lifted to the model's action alphabet and the step relation is re-run
   over it: every step must be an enabled action whose post-state matches
   the model's. The lift resolves each step's emitted verbs against the
   ioctl-policy module on the way (the verb-level check rides along; it
   is not a separate oracle).
2. **The lift targets the action level.** Conformance is judged against
   the lifecycle and orchestration machines, not the verb whitelist
   alone: a whitelisted verb sequence that reaches a state the model
   refuses is exactly the signal this oracle exists to produce.
3. **A refused step is dispositioned, never a CI gate.** A refusal is
   first matched against the indicator catalog (ADR-0028): a match
   records a sighting of that known behavior, not a new finding. A novel
   refusal is a finding whose red requires a human verdict rendered as
   one of: a code fix, a model fix, or minting an indicator — the
   recorded baseline unknown, typed and evidence-cited. Open or
   unverifiable refusals are recorded with references and revisit
   triggers rather than forced into pass/fail.
4. **Passed traces freeze and then gate.** A live trace the model admits
   joins the frozen replay corpus; from then on its replay is a normal
   regression gate, because a later refusal of a once-admitted trace is
   unambiguous.

## Consequences

**Positive**

- Unseen behavior has a detector: divergence between the running system
  and the models surfaces as a named finding with the trace attached,
  instead of staying invisible until a board suite happens to cross it.
- The corpus grows from reality, not only from simulation; model gaps
  close against evidence.

**Negative / to watch**

- A finding queue needs triage discipline; an ignored red here is a
  silently wrong model. The finding lands as a bead with the trace
  attached, subject to the standing triage rules; the indicator catalog
  absorbs known behavior as sightings so the queue carries only novelty.
- The lift is itself code that can be wrong; its twin-side re-derivation
  obligations follow process rule 6 like every other judgment.

## References

- OpenSpec changes `mc-portal-backend` (the journal trace source) and
  `trace-consolidation` (the trace IR, the lift and check, the catalog).
- ADR-0002 — the formal-methods process; ADR-0004 — the differential
  gate; ADR-0027 — the witness vocabulary the lift consumes; ADR-0028 —
  the indicator catalog disposition consults;
  `models/core/ioctl_policy.qnt` — the verb-level resolution the
  lift rides through.
