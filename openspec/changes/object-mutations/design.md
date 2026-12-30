## Context

After `nested-cli`, `dpaa2-cli` has one trait per read verb, generic
dispatch, a family table macro, typed reports with table and JSON forms,
and coded errors (nested-cli design D3, D4, D7). This change extends that
machinery; it introduces no new mechanism.

The library operations the mutating verbs call exist on three seams:

| Verb | Library operations today |
|---|---|
| `create` | `create_dpni_in`, `dprc_create`, `dpbp_create`, `dpmcp_create`, `dpcon_create`, `dpio_create`, `create_dpseci_in`, `create_dpsw_in`, `create_dpdmux_in`; the wire seam's `Create` for the remaining families |
| `destroy` | `destroy`, `dprc_destroy`, `pool_destroy`, `destroy_dpseci`, `destroy_dpsw`, `destroy_dpdmux` |
| `connect` | `dprc_connect`, `connect_switch_port`, `connect_demux_port`; the wire seam's `Connect` |
| `disconnect` | `dprc_disconnect` (names a dpni end); the wire seam's disconnect |
| `assign`, `unassign` | `dprc_assign`, `dprc_unassign` |
| `config` | `set_label`, `set_mac`, `dprc_set_label`, `dprc_set_locked`; the wire seam's `SetMac`, `SetPlugged` |
| `bind`, `unbind` | `bind`, `unbind`, `vfio_set_override`, `vfio_bind`, `dprc_kernel_bind`, `vfio_unbind`, `unbind_current` |

Rulings that bind this design: R1 (expert hatch, CLI access only), R8 and
R18 (vocabulary, `config`), R9 (grammar, single subject), R10 (library
defaults, read-back answer), R11 (no consent, never interactive), R12 (no
input documents), R17 (table from both seams), R27 (traits and one table).

## Goals / Non-Goals

**Goals:**

- Every mutating act the library carries is reachable as one `object`
  verb, with the same grammar and the same report and error contracts as
  the read verbs.
- The answer to a mutation is what the board holds afterwards.
- A gap in the library shows as an absent verb and a recorded item.

**Non-Goals:**

- Adding any operation to the library or the backends.
- Consent gates, confirmation, dry-run or rollback for plumbing verbs.
- Coordination with the reconciler: the plumbing does not mark, protect or
  adopt what it creates.

## Decisions

### D1. One trait per mutating verb, on the existing dispatch

`Create`, `Destroy`, `Connect`, `Disconnect`, `Assign`, `Unassign`,
`Config`, `Bind` and `Unbind` join `List` and `Show`. Each names the
family's argument type and has one method that calls the library. The
generic code per verb is: parse, call, read back through the family's
`Show`, render, map errors. A family without `Show` still offers every
mutating verb the library carries for it: its answer falls back to the
family list (D2).

A verb is one act of the library, in the library's own shape. The frontend
never splits, joins or reorders library calls to make an act fit the
backend in use: an act that backend does not carry is refused by the
backend, with its error code. The one compound verb is the container's
VFIO bind, which the library itself carries as two calls (D4).

The board seam hands a command the wire-primitive port beside the
management and kernel ports, so every act the library carries on either
seam is a verb. The library's fake board implements that port: a customer
of the library testing on the fake gets what the frontend's tests get.
This is a stated addition to the library's test support.

### D2. The answer is a read-back

The generic code reads the object before the library call and again after
it returns — success or refusal — and returns the second `show` report.
For `create` and `destroy` the read is the family list: `destroy` reports
the identity as absent, or as still present. A family the library has no
read for, or whose read the backend in use does not carry, is read the
same way for every mutating verb: the identity and whether the list holds
it, with no attribute.

The two reads are compared, the same way for every verb and family, and
the comparison alone decides whether a refusal left the board unchanged
(D5). A read compared with itself is unchanged. When the read before the
call finds no such object, the verb is refused and no act is sent.

The cost is one more `show` per mutating command: a fixed number of reads
that never grows with the board's population. The reads and the act run
one after another in one process, and the root container's device admits
one opener that a second one retries against (ADR-0006), so the extra read
cannot deadlock.

Fields read from the kernel (driver, interface name) follow the bus, not
the firmware's answer. A kernel event from an earlier command that lands
between the two reads shows as a change. The exit code reports what was
read and claims no cause.
`connect`, `disconnect`, `assign` and `unassign` answer with the report of
the acted-on object, which carries the relation that changed.

This is the board read-back rule the project already holds: the firmware's
answer and its state can disagree (ADR-0003; the refused connect that
still connects, ADR-0009). When a refusal is followed by a read-back that
shows a change, the error report carries the object as it stands.

Alternative: echo the request on success. Rejected by R10.

### D3. Arguments

- `create`: no positional; `--container <dprc>` (default root), `--label`,
  and one named option per field of the family's configuration type. An
  option is omissible only where the library's type defines a default;
  otherwise it is required. The CLI defines none.
- `destroy <object>`.
- `connect <endpoint> <endpoint>`: both positional, order free. The verb
  lives under the family of the first endpoint. An interface is written
  `family.N.I`. The command is issued at the root the tool operates
  through (`--root`), as the library does today.
- `disconnect <endpoint>`: one endpoint names the connection.
- `dprc assign <object> [--to <dprc>] [--plugged <bool>]` with at least
  one of the two options, and `dprc unassign <object> --from <dprc>`: the
  object may be of any family; a destination is always named, never
  positional. `assign` is one library call carrying both operands as
  given, so plugging an object where it stands is `assign` with
  `--plugged` alone, and no family has a `config --plugged`. Moving and
  plugging in one call is carried by one backend and refused by the
  other; the refusal is the backend's own (D1).
- `config <object> --<attribute> <value>…`: at least one attribute option;
  the options a family accepts are exactly the attributes the library can
  set for it. Every family accepts `--label`: the wire-primitive port
  stamps a label on an object of any family.
- `dpni bind`, `dpni unbind`: the kernel driver. `dprc bind <dprc>
  --driver kernel|vfio` and `dprc unbind <dprc>`; `--driver` has no
  default. `dpsw unbind <dpsw>` releases whatever driver holds the
  switch, which a destroy of a bound switch needs first. The library can
  release the driver of any root object; the other families do not expose
  it, and that is a recorded gap.

### D4. No consent, no intent, no rollback

A mutating verb consults no intent file and takes no `--allow`. It never
prompts. A verb that maps to several library calls (binding a container to
VFIO sets the override and then binds) stops at the first failure and
reports what stands; it does not undo the completed part.

### D5. Exit codes for a single act

- 0: the act is done and the read-back shows it.
- 3: the library or the firmware refused and the read after the call
  equals the read before it; or the read before the call found no such
  object and nothing was sent.
- 4: the act failed and the two reads differ, or the read after the call
  could not be taken; or a destroy the library accepted still shows the
  identity listed, or a create it accepted does not show the new identity
  listed.

### D6. Refusals keep their codes

Refusals the library already types (the forbidden demux-uplink pairing,
capacity, creator-bound destroy, single-hop moves) map to catalogue codes
in the exhaustive mapping `nested-cli` introduces. A firmware status with
no typed refusal renders under the generic firmware-refusal code with the
raw status.

A failure partway through an intent run names the act and the object it
was acting on, in the words of the object verbs. The attempted act is a
value of the library's contract, beside the backend ports: a failed verb
returns an error that carries the act next to the unchanged cause, so every
caller gets it, the frontend included. One table of the mutating verbs
attaches it, wherever code sequences verbs over the ports: the engine and
the population and pool dispatch it calls. Their call sites and the run
journal are unchanged. This is a stated change to the library's public
error.

### D7. Family order

`dprc`, `dpni`, the four pool families, `dpseci`, `dpsw`, `dpdmux`, then
the remaining families. `dpmac` is never created, destroyed or bound: its
one mutating verb is `config --label`, and it is otherwise only ever the
second endpoint of a `connect`.

## Risks / Trade-offs

- [The fake board accepts an argument mapping the firmware refuses] →
  Each verb's mapping is one call into an operation the board suites
  exercise through the engine; the first board sitting after this change
  runs a scripted plumbing pass, recorded as a follow-up item at
  close-out. No sitting gates the change (R23).
- [A plumbing act leaves state only a reboot clears] → Accepted by R1 and
  stated in the help of `object`. The read-back shows the state honestly.
- [Read-back after destroy races the bus rescan] → The report states the
  listing at read time and nothing more; it claims no kernel-side effect.
- [A family's settable attributes are fewer than an operator expects] →
  The help lists exactly what can be set; each missing one is a recorded
  gap, not a stub.

## Migration Plan

Additive: no existing command changes. Rollback is reverting the change.

## Answers from the code

- Connect and disconnect: the management port connects a dpni end, a
  switch interface and a demux interface, and disconnects only by a dpni
  end. The wire-primitive port disconnects by any endpoint, an interface
  included, so `disconnect` exists for `dpni`, `dpsw` and `dpdmux`.
- Plugged: the library sets it for an object of any family through the
  container's assign, with or without a move. It is an operand of
  `dprc assign`, not an attribute of `config`.
- Create and destroy of `dpci`, `dpaiop`, `dpdcei`, `dpdmai`, `dprtc` and
  `dpdbg` are carried by the wire-primitive port only.
- Create defaults: `dpni` has a library default for every attribute;
  `dpbp` and `dpmcp` take none. The other families' defaults are read
  from their configuration types by the task that adds the family.
