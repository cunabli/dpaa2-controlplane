## Why

`nested-cli` (roadmap row 20) gives `dpaa2ctl object <family>` its read
verbs. An expert who needs to create, wire, move, reconfigure or bind one
object still has to reach for restool. This change adds the mutating verbs
over the dispatch that `nested-cli` settles, so that no operator act needs
restool.

It is the second of two changes under epic `dpaa2-controlplane-zkxr`,
whose notes hold the grilling rulings R1–R29. It is applied after
`nested-cli` is archived.

## What Changes

- `object <family>` gains the mutating verbs of the closed vocabulary, each
  only where the library carries the act:
  - `create` and `destroy`;
  - `connect <endpoint> <endpoint>` and `disconnect <endpoint>`;
  - `assign <object> --to <dprc>` and `unassign <object> --from <dprc>`
    under `dprc`;
  - `config <object> --<attribute> <value> …`;
  - `bind` and `unbind`.
- A mutating verb answers with the object as it now exists, read back from
  the board in the shape of `show`. After a refusal it also reads back, so
  the report states what is true on the board and never what was asked.
- The plumbing asks for no consent, reads no intent file, and never rolls
  back: a verb that fails part-way reports what stands.
- The family-by-verb table gains the mutating columns; the test that pins
  it to the library covers them.
- The help of `object` states in one plain sentence that these commands
  act on the board directly and that a later `intent apply` may undo them
  or find state it cannot converge from.

This change alters no business logic. Each verb calls a library operation
that exists today; where the library carries no operation for a family and
verb, the verb is absent and the gap is recorded, never filled here.
[SUPERSEDED — by rulings taken at apply, what is domain, orchestration
or a judgment lives in the library: the verb traits, the mutation that
runs a verb between two reads of the board and its verdict are the
engine library's (design D1, D2, D5).]

Out of scope: input documents for plumbing commands (R12), variadic
subjects (R9), `mc metrics` (bead `dpaa2-controlplane-8xgi`), a TUI (bead
`dpaa2-controlplane-i6sf`), and any library operation the families lack
today.
[SUPERSEDED in part — one was added: the wire seam's create gained the
`dpio` shape, so a `dpio` can be created unplugged (design Non-Goals,
D3).]

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `object-commands`: gains the mutating verbs, the read-back answer, and
  the no-consent, no-rollback behavior of the plumbing.
- `cli-command-tree`: the closed vocabulary is exposed in full, no longer
  limited to `list` and `show`.

## Impact

- **Crates**: `crates/dpaa2-cli` — verb traits, per-family argument
  and report types, table rows, error-code mappings for refusals the
  mutating paths can return. Two stated library exceptions: the library's
  fake board implements the wire-primitive port (test support), and the
  engine's error carries the act a run failed on.
  [SUPERSEDED — the change also touches `crates/dpaa2-tools` (the
  mutation and the intent run as one command), `crates/dpaa2-api` (the
  act vocabulary, the errors of a check, the family facts, the method by
  which a backend answers its root) and `crates/dpaa2-mc` (design D1, D2,
  D6).]
- **Data**: new document kinds and error codes under `api/`.
- **Tests**: in-process runs on the fake board for every family and verb,
  `trycmd` cases for the usage surface. The fake board accepts what the
  real firmware may refuse, so an argument mapping that is wrong only on
  hardware is caught at the next board sitting, not by this change's
  gates (accepted risk, R23).
- **Docs**: README plumbing examples, roadmap row 21.
- **Depends on**: `nested-cli` archived (the dispatch, the report and error
  contracts, the family table).
