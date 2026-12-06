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

### D2. The answer is a read-back

After the library call returns — success or refusal — the generic code
reads the object and returns its `show` report. For `destroy` it reads the
family list and reports the identity as absent, or as still present.
A family the library has no read for answers every mutating verb the same
way: the identity and whether the list holds it, with no attribute.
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
- `dprc assign <object> --to <dprc> [--plugged <bool>]` and
  `dprc unassign <object> --from <dprc>`: the object may be of any family;
  direction is named.
- `config <object> --<attribute> <value>…`: at least one attribute option;
  the options a family accepts are exactly the attributes the library can
  set for it.
- `dpni bind`, `dpni unbind`: the kernel driver. `dprc bind <dprc>
  --driver kernel|vfio` and `dprc unbind <dprc>`; `--driver` has no
  default.

### D4. No consent, no intent, no rollback

A mutating verb consults no intent file and takes no `--allow`. It never
prompts. A verb that maps to several library calls (binding a container to
VFIO sets the override and then binds) stops at the first failure and
reports what stands; it does not undo the completed part.

### D5. Exit codes for a single act

- 0: the act is done and the read-back shows it.
- 3: the library or the firmware refused and the read-back shows the board
  unchanged.
- 4: the act failed and the read-back shows a change, or could not be
  taken.

### D6. Refusals keep their codes

Refusals the library already types (the forbidden demux-uplink pairing,
capacity, creator-bound destroy, single-hop moves) map to catalogue codes
in the exhaustive mapping `nested-cli` introduces. A firmware status with
no typed refusal renders under the generic firmware-refusal code with the
raw status.

### D7. Family order

`dprc`, `dpni`, the four pool families, `dpseci`, `dpsw`, `dpdmux`, then
the remaining families. `dpmac` has no mutating verb of its own: it is
only ever the second endpoint of a `connect`.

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

## Open Questions

- Which pairings the wire seam's connect and disconnect accept beyond the
  dpni-ended ones, and so which families get `disconnect`.
- Whether `SetPlugged` is carried for every family or only inside
  `assign`; this decides whether `config --plugged` exists.
- Which create configurations define library defaults, and so which
  `create` options are required.
- Which of the remaining six families the library can create and destroy
  from the CLI's seam on the board.
