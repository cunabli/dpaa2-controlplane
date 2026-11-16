# ADR-0027: Wire witnesses are a trace crate, dual to the interface IR

- **Status:** Accepted — `mc-portal-backend` task 5.4 surface grilling
  (bead `dpaa2-controlplane-lah.18`; long-term intent and the emitter
  spectrum on bead `dpaa2-controlplane-5u1`)
- **Supersedes / relates to:** ADR-0026 (the interface-descriptor IR —
  the static half of the dual this record names); ADR-0025 (live runs as
  traces checked against the model — the consumer of these witnesses);
  ADR-0018 (the hexagon the new crate sits under);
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

## Decision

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

**"Trace" carries the model-based-testing sense only.** A trace is an
ordered, replayable record of what a run did — the object a model checks
and a harness replays. The crate is never a diagnostics, logging, or
span framework; operator diagnostics stay with `tracing` in the
frontends.

**Emitter residence.** An emitter that needs an external dependency
lives inside `dpaa2-trace` behind a cargo feature; none exists yet, so
no feature flag exists yet either. An emitter that needs a sibling
workspace crate lives in that sibling — the Quint lift lives in
`dpaa2-verify`.

**The seam is a pull drain.** A backend that captures implements
`CaptureSource`; the recording layer drains it after each successful
mutating verb and embeds the drained captures in that verb's journal
row. The capture scope is the whole session the actuation opened —
open, every verb, close — never one frame pair. A backend that carries
no frames drains empty.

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
memory, and any further bounding is an emitter's policy.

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

## Revisit triggers

- **A second hal-side observational record appears:** the hal handle-leak
  auditor (`drain_leaked_handles`) moves into `dpaa2-trace` beside the
  capture log.
- **An emitter needs time:** a timestamp field joins the capture type,
  stamped by that emitter's clock, never by the core.
- **A second writer appears** (concurrent dispatch): program order stops
  being causality and the seq stamp needs a writer identity.

## Consequences

- `dpaa2-hal` gains a byte read on both frame types; `Frame::command`
  stays the only way to mint a command.
- Journal rows carry the observed actuation and the ordered captures of
  its session; the rollback executor reads the actuation half unchanged.
- Verbs whose `family.verb` has no IR ledger row stay pinned as the
  catalogue gap on bead `dpaa2-controlplane-ogz`; their captures still
  carry the type-derived names.
- The `.mc` corpus decoder and the Quint lift land as emitters under the
  residence rule.
