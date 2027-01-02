# dpaa2 Control Plane

Declarative, intent-based control plane for the LX2160's DPAA2
Management Complex. This glossary pins the canonical language; each seam
borrows the lexicon of the industry that owns it (pcap, event sourcing,
OpenTelemetry, W3C PROV, MBT/TTCN-3, STIX), and the project's special
semantics derive from those terms.

## Language

### Observability roles

**Witness**:
A recorded fact — this happened, in this order, under this provenance.
Witnesses are never interpretations.
_Avoid_: event (unqualified), observation

**Expectation**:
A claim about what should happen or hold — a model, an intent, an
evidence obligation, an indicator.
_Avoid_: assertion, spec (for the runtime claim)

**Judgment**:
A reconciliation of witnesses against expectations; its outputs are
verdicts, findings, and sightings.
_Avoid_: check (unqualified), validation

**Emission**:
A projection of witnesses for a consumer; adds no facts.
_Avoid_: output, dump

### Witness side

**Trace**:
An ordered, replayable record of what a run did — the model-based-testing
sense, the object a model checks and a harness replays. Never the
OpenTelemetry span-tree sense.
_Avoid_: span, log (for this object)

**Capture**:
One witnessed wire exchange: the command frame and its outcome.
_Avoid_: packet, record (unqualified)

**Frame**:
A 64-byte MC portal command or response value.
_Avoid_: message, payload

**Provenance**:
The origin class of a witness: observed-live, observed-fake,
decoded-corpus, or synthetic.
_Avoid_: source (that names the drain seam), origin

**Synthetic**:
A witness built as an expectation of what a run should produce, not
recorded from one.
_Avoid_: expected (as a noun), fake (that names a backend)

**Journal**:
The run-scoped record of observed actuations with their embedded
captures; also the undo ledger.
_Avoid_: history, audit log

### Judgment side

**Oracle**:
The judgment that decides whether observed behavior is admissible.
_Avoid_: checker, validator

**Verdict**:
A judgment's per-step or per-run outcome, always re-derived, never
trusted from structure.
_Avoid_: result, status

**Lift**:
The abstraction map from witnesses to the model action alphabet.
_Avoid_: translation, conversion

**Conformance**:
The relation holding when every lifted step is an enabled model action
with a matching post-state.
_Avoid_: compliance, correctness

**Finding**:
An unreconciled divergence routed for a human verdict; never a CI gate
on first sight.
_Avoid_: bug, failure (before triage)

**Indicator**:
A typed, evidence-cited row naming known firmware behavior.
_Avoid_: known issue, baseline unknown (the pre-typed prose form)

**Observable**:
The witness an indicator matched.
_Avoid_: hit, match (as a noun)

**Sighting**:
One recorded occurrence of an indicator, extending its provenance across
firmware versions.
_Avoid_: duplicate, re-occurrence

**Promotion**:
The explicit act freezing an admitted trace into the gating replay
corpus.
_Avoid_: saving, caching

**Corpus**:
A banked, immutable body of witnesses that gates as evidence.
_Avoid_: dataset, archive

### Emission side

**Exporter**:
An emission implementation projecting witnesses into an external format.
_Avoid_: emitter, sink

**Projection**:
Any derived view over witnesses (a report, a lift input, an export).
_Avoid_: view, transform

### Operator surface

**Intent**:
The declared topology an operator wants the board to carry; the only
thing the reconciler converges toward.
_Avoid_: config (for the declared topology), desired state

**Object**:
One Management Complex resource addressed as `family.N`, acted on
directly without the reconciler.
_Avoid_: resource (for a single addressed instance), device

**Porcelain**:
The commands that act through intent; safe by default, with consent
stated as overridable options.
_Avoid_: high-level commands, user commands

**Plumbing**:
The commands that act on one object directly, for a privileged expert;
never ask, always scriptable.
_Avoid_: low-level commands, expert mode, raw mode

**Plan**:
The ordered steps a run would take to reach the intent, shown without
taking them.
_Avoid_: dry-run, preview

**Apply**:
The act of converging the board to the intent.
_Avoid_: ensure, reconcile (as the operator-facing verb), sync

**Status**:
The operator-facing answer to whether the board matches the intent.
Never a judgment's outcome; that is a Verdict.
_Avoid_: state (for this answer), health

**Diagnostics**:
What the tool says about its own working, at a chosen verbosity; never
part of a command's result and never a Trace.
_Avoid_: debug output, logs (for the result), trace (for verbosity)

```mermaid
flowchart TD
    CLI["dpaa2-cli: object commands"] --> ACT
    INTENT["dpaa2-cli: intent plan / apply / status"] --> PIPE
    ACT["Act: read, verb, check, read, judge<br/>(dpaa2-tools orchestration/mutation)"] --> VERB
    PIPE["Pipeline of passes: observe, plan, issue, observe<br/>(dpaa2-tools orchestration/passes)"] --> VERB
    VERB["Verb: one family, one action,<br/>typed order of commands<br/>(the verb table)"] --> CMD
    CMD["Command: one MC command or one kernel write<br/>(the port; restool, portal, fake)"] --> MC["MC and kernel"]
```

### Library layers

**Act**:
One Management Complex command or one kernel write; the smallest thing
that changes the board.
_Avoid_: primitive, command (for this unit), step

**Contract**:
The acts and reads the library core asks for, stated as traits; the only
thing a backend implements.
_Avoid_: port (a network noun here), seam (unqualified), interface

**Backend**:
An implementation of the contract: restool, the MC portal, sysfs, or the
fake board.
_Avoid_: adapter, driver, shim (for the role)

**Verb**:
For one family and one action, the typed order of its acts, stated once.
It reads nothing and judges nothing, and forbids only an order the MC or
kernel refuses or one the next read could not recognise.
_Avoid_: act (for the whole sequence), composite, recipe

**Mutation**:
The guided change of one object at the operator's word: read, verb,
check, read, judge.
_Avoid_: object command, operation, act (for the flow)

**Pass**:
One unit of the reconciler: it reads one concern, plans the difference
to the intent, and issues verbs.
_Avoid_: step, stage (that names a gate before any act), phase

**Pipeline**:
The passes of one apply, in their fixed order.
_Avoid_: engine, workflow
