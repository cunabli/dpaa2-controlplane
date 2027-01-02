## Context

The reconciler (`dpaa2-tools` `engine.rs`) is 66 free functions over the
contract `McControl` (`dpaa2-api` `contract/mc.rs`): 13 reads, 14 single
changes, 10 multi-command sequences, and `root`. Each backend writes the
sequences itself: the restool backend in its own create methods, the routing
layer in its own create methods with loose leg lists, the fake board as one
state change. The object mutations (`dpaa2-tools`
`orchestration/mutation`) write their sequences over the single-command
contract `WireControl`. In production every family runs on the portal,
which refuses the multi-command creates, so the routing layer already
builds each create from single commands; only the statement of the order
is untyped and duplicated.

`survey/` holds the closed list of sites. The prototype (seed bead
dpaa2-controlplane-4g87, note "PROTOTYPE RESULT") moved two sequences
into verbs in 5 files, +267/-27, with the backend unit tests passing
unmodified, and showed that only six `dpaa2-mc` unit tests notice a
changed command order: no banked-record replay does.

`attempt-plan.md` states how the change is executed and which decisions
below are defaults of the main loop, open to the user's overturn.

## Goals / Non-Goals

**Goals:**

- One statement of each family action's order, typed, shared by the
  reconciler and the mutations.
- Backends that carry single board changes and hold no order.
- One run value that owns the backends, the root and the journal.
- A failed or stopped create that is visible: to the error, to the
  rollback, and to the next pass.

**Non-Goals:**

- A new verb, option, family, backend command or CLI change.
- Merging the 14 single-change methods of `McControl` with the act
  values of `WireControl` into one contract.
- Unifying the reconciler's link order, VFIO re-bind or pool reclaim
  with a mutation's sequence.
- The dpni probe failure in a kernel-bound child, `PairEnd`, the holder
  carried by the run, `created_standing` (open on the seed bead).
- The restool-to-portal route ledger.

## Decisions

**D1. The vocabulary follows the model.** `models/orchestration/mutation.qnt`
says a mutation issues its verb's acts in order. Act, verb, mutation,
pass, pipeline, contract and backend are defined in `CONTEXT.md`. Names
change only where this change already reshapes the thing: `Step` becomes
`Pass`, the outcome enum `Run` becomes `RunOutcome`. Alternative:
rename the mutation flow; rejected, it renames a model, its invariants
and a synced spec for taste.

**D2. An act changes the board at most once.** A backend may read to
find where to send its one change and to confirm it landed; it never
sends a second change. So a destroy with a confirming read is one act,
and the multi-command sequences in scope are 10. The restool backend's
trailing `dprc sync` stays inside that backend as the one named
exception: restool is the verification oracle, not the production route.
Alternative: an act that only enacts, with every read moved up;
rejected, it changes the wire and is needed by no outcome.

**D3. A verb is a pure typestate that yields its acts.** It lives in
`dpaa2-api` `families/` (ADR-0018 places a family's verb surface there),
outside `contract/`: a backend author sees acts only. One macro, one row
per family action; each stage yields one act and leads to exactly one
next stage. It performs no IO, reads nothing, judges nothing. A
conditional act (plug or not, plug the peer or not) is an operand the
caller passes. Alternative: a verb as a function generic over the
contract; rejected, the order then lives in a function body and the
issuer cannot see between the acts.

**D4. A verb forbids little.** Its type refuses only an order the MC or
the kernel refuses, by a recorded board fact, or one that would leave a
state the next read could not recognise (plug before label). Every other
restriction is policy of the mutation or of the pass. The plumbing stays
an escape hatch because verbs are small and compose freely.

**D5. Each flow drives the verb its own way.** A mutation sends an act,
checks the board, then asks the verb for the next; a pass sends the acts
without the mutation's reads. The reconciler does not gain the
mutation's checks.

**D6. `McControl` names what a backend provides.** It keeps the 13 reads
and the 14 single changes, unchanged, so the wire stays byte-identical.
It also keeps the 10 sequences, each a thin method that issues its row
on the backend's own route. They cannot move to the run: the order of a
dpio create differs by route, restool follows a connect with a rescan,
the portal sends a plug and its connect in one session, and the tests
that pin command order call these methods on a backend. The run is
their only caller.

**D7. The act type covers kernel writes.** It is an enum over the MC
single command (`Primitive`) and the kernel write, so the container's
VFIO bind (override, then bind) is a row.

**D8. The run.** `Run` in `dpaa2-tools` is built once where the frontend
assembles the backends. Its fields are private and it is built only by
its constructor, which takes the backends and the root. It is the only
issuer of a verb and the only writer of the journal. `McControl::root`,
the `answer` class of `verbs!`, and every loose root argument go;
`connect_ancestor` loses its two ignored arguments and the ancestor
stays the root. Acts keep carrying resolved container numbers, so no
banked record changes shape.

**D9. The journal is one row per verb.** The run opens the row when the
verb's first act lands and completes it when the verb ends. A completed
row is what it is today. A verb that failed after an act landed leaves
its row with the acts that landed and the object's number; the error
names the verb, the failed act and that object. The rollback class is
decided as today, with the root from the run.

**D10. Sequences leave the backend crate.** The pool grow and reclaim,
the child population and the VFIO hand-off of `dpaa2-mc` `pool.rs` and
`populate.rs` move to `dpaa2-tools` `orchestration/`; the two default
configurations move to `dpaa2-api`. The product dependency of
`dpaa2-tools` on `dpaa2-mc` is dropped if nothing else needs it.

**D11. Until the flip, two rows per pool family.** The ruled row is
create, label, plug with the plug as an operand, used by the mutations.
A plainly named legacy row is create, plug, label, used only by the
reconciler. This keeps every group before the last free of behaviour
change. The last group deletes the legacy rows.

**D12. The flip and the repair are model-first.** `pool_lifecycle.qnt`
states create and plug as one step with no label. The last group first
states, in the model, a labelled unplugged object and the pass that
plugs it, with the interleaving of an apply, a later pass and a mutation
and a stop between any two acts; then the Rust census and pass follow.

**D13. Tests.** The full unit and integration suites stay. A test
through a public method stays unmodified. A test that calls a sequence
on a backend value moves its receiver to the run. The six `wire.rs`
`composite_*` tests, which would compare a path with itself, are
replaced by one test on the verb table. Every edited or deleted test is
one ledger line.

## Risks / Trade-offs

- [The wire order is guarded by six backend unit tests, not by a banked
  record] → those tests pass unmodified through every group before the
  last; the verb-table test pins each row.
- [The fake board's fault knobs change meaning when its creates run
  through single commands] → one group owns the fake; each knob keeps
  one stated meaning and the edited tests are in the ledger.
- [The change grows] → the closed list, the dpbp canary and the stop at
  twice its cost; a finding outside the list goes to the user first.
- [Two rows per pool family outlive the change] → the last group's
  detector refuses a legacy row.
- [`object-commands` says "a verb is one act of the library"] → the
  requirement's behaviour stands; its wording predates the vocabulary of
  D1 and is left, noted here, until that spec is next touched.
- [`McControl` keeps 14 single-change methods that overlap the act
  values] → named in the ADR as the remaining duplication.

## Open Questions

- The model additions of D12 and of the verb-table twin are shown to the
  user before they are written.
- The defaults D6 to D11 and D13 were taken by the main loop
  (`attempt-plan.md`); the user rules on them at the closing review.
