# ADR-0027: Wire witnesses are a trace crate, dual to the interface IR

- **Status:** Accepted — `mc-portal-backend` task 5.4 surface grilling
  (bead `dpaa2-controlplane-lah.18`); revised at the `trace-consolidation`
  grilling (ledger bead `dpaa2-controlplane-wbh9`): the four
  observability roles, first-class provenance, the borrowed lexicon, and
  exporter seams
- **Supersedes / relates to:** ADR-0026 (the interface-descriptor IR —
  the static half of the dual this record names); ADR-0025 (live runs as
  traces checked against the model — the consumer of these witnesses);
  ADR-0028 (the indicator catalog — expectation-side data this crate
  never learns about); ADR-0018 (the hexagon the crate sits under);
  `mc-portal-backend` design D4 (child create/destroy filed under the
  target family), `mc-portal-backend` design D9 (busy retries below the
  judgment), `mc-portal-backend` design D10 (introspection rides the
  Recording journal; no observer seam in `dpaa2-hal`)

## Context

The portal backend holds every MC command and response as a 64-byte
value, so a converge run can journal exactly what crossed the wire beside
the observed actuation it produced. Those records are facts of a
different kind from the ones ADR-0026 puts in the IR. The IR says what
the interface *is*: command words, versions, allowlist rows, ledger
assignments. A wire record says what *happened*: this command, this
answer, in this order, in this run. Each half checks the other: a
recorded frame is named by the identity facts the IR re-derives
(`family.verb`), and the IR's evidence obligations are discharged by
recorded frames.

The records need a home every layer can name. The journal lives in
`dpaa2-api`; the frames originate in `dpaa2-mc`; the Quint lift that
turns them into model traces lives in `dpaa2-verify`. A module inside
any one of them would make the others depend on that crate's unrelated
surface, or would grow a second, parallel log whose correlation with the
journal can drift.

Witnesses also serve two directions. A judgment compares an observed leg
against an expected one, and when the two legs are written in different
vocabularies every judge pays its own adapter tax and the legs can
diverge silently. The same shapes therefore describe both what a run
recorded and what a fixture expects a run to record, distinguished by
provenance, never by type.

## Decision

**Observability has four roles; this crate owns one and a half.** Every
observability artifact is a *witness* (a fact: this happened, in this
order, under this provenance), an *expectation* (a claim: this should
happen or hold — models, intents, evidence obligations, indicators), a
*judgment* (a reconciliation of witnesses against expectations; a
finding is an unreconciled entry), or an *emission* (a projection of
witnesses for a consumer). `dpaa2-trace` holds the witness vocabulary
and the emission seams. Expectations and judgments stay out: the crate
never learns the models, the IR's claims, or the indicator catalog.
The scopes of use fall out of the roles — development reconciles
witnesses against the codec and IR, testing against the models, and a
runtime run defers reconciliation: it journals the same shapes, so it is
retroactively liftable.

```mermaid
classDiagram
    direction LR
    class Witness["Witness (dpaa2-trace)"] {
        Capture / frame pair
        Journal row embeds captures
        Provenance
        run-scoped seq
    }
    class Expectation["Expectation (models, IR, catalog)"] {
        model step relation
        intent
        evidence obligation
        Indicator
    }
    class Judgment["Judgment (dpaa2-verify)"] {
        replay / lift / differential
        Verdict
        Finding
        Sighting
    }
    class Emission["Emission (seams in dpaa2-trace)"] {
        Exporter trait
        Projection / report
    }
    Judgment --> Witness : reconciles
    Judgment --> Expectation : against
    Emission --> Witness : projects
    Expectation <.. Judgment : minting an indicator
```

**`dpaa2-trace` holds the dynamic witnesses; the IR holds the static
facts.** The two are duals: the trace crate records what happened on the
wire, the IR (ADR-0026) records what the interface is. Neither restates
the other — a capture names its verb by the IR's stable id halves
(`family`, `verb`), stamped from the types that already carry them, and
the IR's evidence references point into recorded witnesses.

**Position: a zero-dependency leaf below `dpaa2-api`.** The journal row
embeds its captures, so the api's `Recording` decorator stays the single
weaver of observed actuation and wire evidence, and no second log exists
to correlate. `dpaa2-mc` fills captures; `dpaa2-api` journals them;
`dpaa2-verify` lifts them. Nothing in the crate depends on any other
workspace crate.

**Provenance is first-class on the witness, never inferred.** Every
witness carries its origin class — `observed-live`, `observed-fake`,
`decoded-corpus`, or `synthetic` — stamped where it forms. A synthetic
witness is an expectation of what a run should record, built by the same
leaf builders as an observed one, so both legs of every judgment share
one shape and differ only in provenance.

**The lexicon is borrowed, per seam, from the industry that owns it.**
pcap for the wire (capture, frame); event sourcing for the stream (log,
replay, projection, snapshot); OpenTelemetry for export (exporter,
resource, attribute); W3C PROV for origin (provenance); MBT/TTCN-3 for
judgment (SUT, adapter, oracle, verdict, conformance); STIX for known
behavior (indicator, observable, sighting — ADR-0028). The canonical
glossary is `CONTEXT.md`.

**"Trace" carries the model-based-testing sense only.** A trace is an
ordered, replayable record of what a run did — the object a model checks
and a harness replays, never the OpenTelemetry span tree. The crate is
never a diagnostics, logging, or span framework; operator diagnostics
stay with `tracing` in the frontends, and anything replayable or
exportable derives from the witness stream.

**Exporter residence.** Emission goes through an exporter trait defined
in the leaf. An exporter that needs an external dependency lives inside
`dpaa2-trace` behind a cargo feature: the JSON trace-file exporter sits
there behind the `json` feature. An exporter that needs a sibling
workspace crate lives in that sibling — the Quint lift lives in
`dpaa2-verify`.

**The seam is a pull drain.** A backend that captures implements
`CaptureSource`; the recording layer drains it after each successful
mutating verb and embeds the drained captures in that verb's journal
row. The capture scope is the whole session the actuation opened —
open, every verb, close — never one frame pair. A backend that carries
no frames drains empty.

**An attached exporter sees the whole run.** A capture log feeds an
attached exporter each attempt as it is stamped, before any drain or
discard, so an emission covers every frame of the run while the drain
keeps scoping journal rows. Whoever composes the backends attaches it;
`dpaa2-hal` stays hook-free and the backend owns the tee.

**Causality is program order.** Dispatch has a single writer, so the
order captures are appended is the order they crossed the wire. Each
capture carries a run-scoped, monotonic `u64` sequence number stamped at
the tee where the answered pair forms; the counter never resets within a
run. Seq gaps expose discarded captures: answered traffic that was
cleared rather than journaled, such as the observe sessions between
actuations or the session of a verb that failed. Unanswered attempts —
transport failures and busy retries the retry layer absorbs
(`mc-portal-backend` design D9, `docs/findings/mc-response-surface.md`
§4.4) — never form a pair and
never consume a seq, so a referee replaying a trace tolerates frames
seen only at the kernel boundary.

The core capture type has no wall-clock field and the log has no ring
buffer. Witness completeness is the point; the run bounds the log's
memory, and any further bounding is an exporter's policy. Generation
rides builders; a macro joins the leaf only when a third call site
duplicates the same construction.

## Rejected alternatives

- **Trace beside `dpaa2-api` as a peer log.** Two logs — journal rows
  and frame records — re-create the correlation drift a single embedded
  row avoids, and split the weaving between two writers.
- **A module inside an existing crate, separated later.** A deferred
  separation does not happen once consumers anchor to the module's
  neighbors; the crate boundary is the construct that keeps the
  vocabulary dependency-free.
- **A push observer seam in `dpaa2-hal`.** `mc-portal-backend` D10
  keeps hal policy-free with no hook; hal exposes the frame bytes as a plain read, and the
  backend owns the tee.
- **Wall-clock timestamps and ring buffers in the core type.** Program
  order already carries causality; a bounded buffer silently drops the
  witnesses the trace exists to keep.
- **Per-judge witness vocabularies.** A judge that defines its own wire
  shapes makes its two legs incomparable with every other judge's and
  hides divergence in adapters; judges consume the shared IR.
- **Expectation or judgment knowledge in the leaf.** A verb table, a
  model reference, or an indicator match inside `dpaa2-trace` collapses
  the duals into a maintained copy and drags the verification stack into
  every consumer; the leaf generates, the siblings judge.

## Revisit triggers

- **A second hal-side observational record appears:** the hal handle-leak
  auditor (`drain_leaked_handles`) moves into `dpaa2-trace` beside the
  capture log.
- **An exporter needs time:** a timestamp field joins the capture type,
  stamped by that exporter's clock, never by the core.
- **A second writer appears** (concurrent dispatch): program order stops
  being causality and the seq stamp needs a writer identity.
- **A third call site duplicates a construction:** that construction
  becomes a leaf macro.
- **A concrete external exporter lands** (the otel trigger rides bead
  `dpaa2-controlplane-9zr`): it arrives behind its cargo feature with a
  translation note pinning how an MBT trace maps onto that format's
  vocabulary.

## Consequences

- `dpaa2-hal` gains a byte read on both frame types; `Frame::command`
  stays the only way to mint a command.
- Journal rows carry the observed actuation and the ordered captures of
  its session; the rollback executor reads the actuation half unchanged.
- Verbs whose `family.verb` has no IR ledger row stay pinned as the
  catalogue gap on bead `dpaa2-controlplane-ogz`; their captures still
  carry the type-derived names.
- The `.mc` corpus decoder's output and the Quint lift's input are
  trace-IR witnesses (`decoded-corpus` provenance for the former); the
  byte-differential and the replay harness consume the shared shapes.
- A field run journals the same witness shapes as a test run, so banked
  runtime evidence is retroactively liftable (bead
  `dpaa2-controlplane-9zr`).
