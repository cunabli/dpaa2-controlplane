# ADR-0028: Known firmware behavior is a typed indicator catalog

- **Status:** Accepted — `trace-consolidation` grilling (ledger bead
  `dpaa2-controlplane-wbh9`)
- **Supersedes / relates to:** ADR-0025 (the oracle whose disposition
  consults this catalog — its recorded-baseline-unknown verdict mints
  rows here); ADR-0026 (the typed-data discipline and evidence rows the
  catalog sits beside); ADR-0027 (the witness vocabulary indicators are
  matched against)

## Context

Live-run admission (ADR-0025) produces refusals that are ambiguous by
construction: a code defect, a model gap, or firmware behavior nobody
has characterized. Once a behavior *is* characterized, the knowledge has
no typed home — it lives as prose in findings, docs, and bead comments,
re-discovered and re-triaged each time the behavior recurs, and its
spread across firmware versions and boards is untracked. The repo
already carries this knowledge in proto form: the byte-differential's
classified bracketing-chatter bucket, the `SUDO_GID` label-tail mask
rule, the `get_res_ids` encoded-and-gated-instance-owed row. Each is a
pattern over witnesses that names known behavior; none is queryable
data.

The security industry solved exactly this shape with threat-intelligence
vocabulary (STIX): an *indicator* is a declarative pattern whose match
against telemetry attributes an observation to known behavior; a
*sighting* records one occurrence, accumulating evidence of spread.

## Decision

**An indicator is a typed, expectation-side row.** It carries a stable
id, the behavior it names as a pattern over trace-IR witnesses, an
evidence citation (stable bank ids, per the evidence discipline), and a
revisit trigger. The catalog lives beside the ADR-0026 evidence rows on
the typed-data side, under the same schema-validation and
stale-citation gates.

**Disposition matches before it files.** A judgment's refusal is first
matched against the catalog: a match records a *sighting* — the
indicator, the witness matched (the *observable*), and the firmware
witness and IR revision it occurred under — and files no finding. A
sighting under a firmware version the indicator has not been seen on
extends the indicator's observed range; known behavior accumulates
provenance instead of findings.

**Minting is a human verdict's formal output.** The recorded-baseline-
unknown verdict of ADR-0025 lands as a new indicator row citing the
finding's trace as evidence; the finding closes referencing the row.
Minting is never automatic — a pattern enters the catalog only through
triage.

**Nothing in `dpaa2-trace` knows indicators exist.** Matching is a
judgment, owned by `dpaa2-verify`; the leaf's only obligation is that
witness shapes stay cheap to pattern-match (ADR-0027).

## Rejected alternatives

- **Prose findings as the record of known behavior.** Prose is
  re-triaged per recurrence, cannot be matched mechanically, and tracks
  no spread; it is what the proto-indicators already outgrew.
- **Indicators inside the trace IR.** Expectation knowledge in the leaf
  collapses the witness/expectation dual and drags judgment into every
  consumer (ADR-0027's rejected alternative, restated here for the
  catalog).
- **CI-gating catalog matches.** A sighting is expected behavior by
  definition; gating it would make known firmware quirks break builds.
  The gate stays where ADR-0025 put it: frozen, once-admitted traces.
- **A full STIX/MISP implementation.** The vocabulary transfers; the
  exchange formats, feeds, and graph model do not — the catalog is rows
  in the repo's own typed-data discipline.

## Revisit triggers

- **The catalog grows judgment-specific pattern languages:** if two
  judges need different matcher semantics over the same indicator, the
  pattern vocabulary needs its own design pass.
- **An indicator's revisit trigger fires** (a firmware release that
  claims to fix the behavior, a retirement capture landing): the row is
  re-triaged — retired, narrowed, or re-evidenced — never silently kept.
- **Sightings need exchange outside the repo:** adopting the actual STIX
  interchange format becomes a question only when a second consumer
  exists.

## Consequences

- The finding queue carries only novelty; recurrence of known behavior
  is a sighting row, not triage work.
- The porting evidence gains a spread record: which behavior holds under
  which firmware versions and boards is a query, not an excavation.
- The proto-indicators (bracketing chatter, `SUDO_GID` label-tail,
  `get_res_ids` owed) become the catalog's first rows, each citing its
  existing evidence.
- Every indicator is a standing obligation: an evidence citation the
  stale-citation gate checks, and a revisit trigger triage owns.
