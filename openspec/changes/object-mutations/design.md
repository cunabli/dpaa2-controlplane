## Context

After `nested-cli`, `dpaa2-cli` has one trait per read verb, generic
dispatch, a family table macro, typed reports with table and JSON forms,
and coded errors (nested-cli design D3, D4, D7). This change extends that
machinery in the frontend. In the library it adds one thing: the
mutation, which runs a verb's acts between two reads of the board and
judges the result (D1, D2, D5). No backend gains an act. Two reads are
added so that an act can be checked: the kernel port reads the driver of
any object, and the backend dispatch fills a switch's interfaces from a
read the backends already carry (D2).
[SUPERSEDED in part — the library gained two more things: the intent run
as one command of the engine library, and a contract method by which a
backend answers the root container it opened.]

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

- Adding any act to the backends or their ports. The library gains the
  mutation over the acts the ports already carry, and the two reads its
  checks need (D2). One create block is the exception: the wire seam's
  create gains the `dpio` shape, the one created family whose channel
  mode and priority count it could not carry, so that a `dpio` can be
  created unplugged like every other family with no endpoint (D3).
- Moving the convergence engine onto the object verbs. The engine keeps
  its own creates, with the label and plug order they have, and reads the
  run's root from the backend it is given. One run value that owns the
  root, adapters that carry single commands only, and an engine that
  issues the verbs are the work of the change that follows this one.
- Consent gates, confirmation, dry-run or rollback for plumbing verbs.
- Coordination with the reconciler: the plumbing does not mark, protect or
  adopt what it creates.

## Decisions

### D1. One trait per mutating verb, in the library

`Create`, `Destroy`, `Connect`, `Disconnect`, `Assign`, `Unassign`,
`Config`, `Bind` and `Unbind` are traits of the engine library. A family
implements a verb by naming its typed operands and the acts the verb
issues on the backend ports, in order. One table in the library states
which family offers which verb; the frontend's family table reads it, so
the two cannot disagree.

Families of one shape, a create with a create block, a destroy of one act
and a config that sets only the label, are written from one row each by
one form in the engine library. The frontend has the matching form for
that destroy and config, and one structure for a family's option words.
Families whose objects have interfaces share a second form the same way:
one row per family gives the read of its interfaces, the refusal of an
interface the object does not have and the connect act, and the form
writes connect, disconnect and unbind over one interface endpoint typed
by family. Edge families, whose objects are connection ends themselves,
share a third form: one row per family gives the peers it takes, its
connect and disconnect acts and the read of its connection, and the form
writes the connect, which plugs each unplugged end first, and the
disconnect.

The frontend parses a command's options into the verb's operands, hands
them to the library's mutation (D2) and renders its answer. It
holds no act, no order of acts and no judgment. A family without a read
of its own still offers every mutating verb the library carries for it:
its answer falls back to the family list (D2).

A mutation is the intent run's structure in its abort form: acts
go through the same ports, a failed act comes back named (D6), the run
stops at the first failure and nothing is undone (D4). It keeps no
journal: the read after the acts says what stands.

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

The library's mutation reads the object before the acts and again
after they return — success or refusal — and answers with the second
read. A mutation is built in that order and no other: the read before
yields the value that alone can issue the acts, and issuing them yields
the verdict. The mutation is generic over the reader: the frontend's
reader returns the family's `show` report, and a customer of the library
brings its own or uses the library's read of the family list.
For `create` and `destroy` the read is the family list: `destroy` reports
the identity as absent, or as still present. A family the library has no
read for, or whose read the backend in use does not carry, is read the
same way for every mutating verb: the identity and whether the list holds
it, with no attribute.

The two reads are compared as typed values, never as rendered text, the
same way for every verb and family, and the comparison alone decides
whether a refusal left the board unchanged (D5). A read compared with
itself is unchanged. Statistics never count as a change: a frame counter
ticks with traffic, so the report types mark their counters as volatile,
shown and left out of the comparison. Configuration, connections and the
fields read from the kernel count. A model states the mutation and its verdict: the
firmware's answer and its effect vary independently, an outside event may
land between the reads, and the read after may fail. When the read before the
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

An accepted act is not done until the board shows it. After each act the
backend accepts, the library reads back what the act asked for and fails
the act when the board does not show it, or when that read cannot be
taken; the mutation stops there and the two reads decide the verdict as
for any failed act (D5). The backend's answer alone never ends a verb.
Create and destroy leave this to the verdict, which judges the listing.
The one attribute no backend reads back, a container's lock, is accepted
on the backend's word and reported as unknown. The model states the
check, and the library's types force it: a verb answers only with the
proof a check gives.

A check needs a read. A switch's connect and disconnect are checked on
the switch's own interface, so the backend dispatch fills the interfaces
of a switch on every backend, as it does for a demux. An unbind is
checked on the driver the kernel shows for the object, which the kernel
port reads for any object.

### D3. Arguments

- `create`: no positional; `--container <dprc>` (default root), `--label`,
  and one named option per field of the family's configuration type. An
  option is omissible only where the library's type defines a default;
  otherwise it is required. The CLI defines none. Whether a create plugs
  follows the family's endpoint role (ADR-0030): a family with no endpoint
  is created plugged, with `--plug false` as the opt-out; a family with
  one endpoint is created unplugged and plugged by its connect; a family
  with interfaces is created unplugged and plugged last. Where the
  backend's create does not label or plug, the verb adds the label and the
  plug as acts of their own, in that order, each checked (D2). A plug the
  kernel's driver can only refuse is not issued: where the kernel serves
  the container and its driver for the family takes no object created
  after boot and already holds one, a create that plugs is refused before
  any act, and so is the assign that plugs an object where it stands. The
  families are read from two facts the model states for each, a kernel
  driver and no bind after boot: the I/O portal, whose seats are taken,
  and the crypto interface, whose algorithm names are claimed (ADR-0008).
  A family with such a driver that holds no object is never refused.
- `destroy <object>`.
- `connect <endpoint> <endpoint>`: both positional. The verb lives under
  the family of the first endpoint and answers with that object's report
  (D2). An interface, written `family.N.I`, comes first: the report of a
  network interface cannot show which interface of a switch or demux it
  faces, so `dpni connect` takes a `dpmac` or another `dpni` as its
  second endpoint, and an edge to a switch or demux interface is made
  from that family. `dpni connect` first plugs each network interface of
  the edge that is not plugged, in the container that holds it, then
  connects: a connected interface no driver ever sees is not what an
  operator means. `--plug false` skips the plug; it never unplugs, which
  stays `dprc assign --plugged false`. The plug and the connect are two
  acts in order (D4). The attributes given at create survive the driver
  taking the interface, and so does a primary MAC set before it; once
  connected and bound, the MAC follows the port's when the port has one.
  The command is issued at the root the tool operates through
  (`--root`), as the library does today. `dpsw connect` takes a switch
  interface first and a `dpni` or a `dpmac` second, and plugs an
  unplugged network interface the same way, with the same `--plug`. It
  never plugs the switch: a switch is plugged last, once its interfaces
  are connected, with `dprc assign`. An interface the switch does not
  have is refused before any act. `dpdmux connect` takes a demux
  interface first and behaves the same way. Its interface 0, the uplink,
  takes a `dpmac` and every other interface a `dpni`; the other kind is a
  usage error (D5), because the firmware accepts it and cannot undo it.
  The operands of a connect exist only for a pair the family admits, so
  the library cannot be handed one either: their fields are private and
  the constructors `ConnectOperands::new` and `EdgeConnectOperands::new`,
  which ask the family's pair law, are the only way to build them.
  `dpci connect` takes two communication interfaces and plugs each one
  that is not plugged, as `dpni connect` does. The same interface named
  twice is a usage error (D5); a caller of the library that names it
  twice is refused by the constructor with its own error code. Two ends whose priority counts differ are refused before any act:
  the firmware accepts the pair, and each end then reads its own count as
  the other's, so the count the connection carries cannot be read. The
  link stays down until a consumer enables it.
- `disconnect <endpoint>`: one endpoint names the connection. A demux
  interface connected to a `dpni` is refused before any act: the firmware
  cannot break that connection, and only destroying an end removes it.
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
  default. `dpsw unbind <dpsw>`, `dpdmux unbind <dpdmux>` and `dprtc
  unbind <dprtc>` release whatever driver holds the object, which a
  destroy, an unplug or a move of a bound one needs first: the board's
  one clock is held by the kernel's driver from boot. The library can
  release the driver of any root object; the other families do not
  expose it, and that is a recorded gap.

### D4. No consent, no intent, no rollback

A mutating verb consults no intent file and takes no `--allow`. It never
prompts. A verb that maps to several library calls (binding a container to
VFIO sets the override and then binds) stops at the first failure and
reports what stands; it does not undo the completed part.

Two verbs have an order the board requires: the VFIO override before the
bind, and the plug before the connect. The model states both, and in the
library the later act takes the proof that the earlier one was shown, so
it cannot be issued first. Setting a label and a MAC, or a label and a
lock, in one `config` has no required order.

### D5. The verdict, and its exit codes

The library's mutation answers with a typed verdict, one case per
line below. It knows no exit code: the frontend maps each case to one.

- 0: the act is done and the read-back shows it.
- 3: the library or the firmware refused, or the board accepted an act
  and does not show it, and the read after the call equals the read
  before it; or the read before the call found no such object and
  nothing was sent.
- 4: the act failed and the two reads differ, or the read after the call
  could not be taken; or a destroy the library accepted still shows the
  identity listed, or a create it accepted does not show the new identity
  listed.

No verdict exists before the arguments parse. A mistake the command line
alone shows is a usage error, exit 2, with a sentence from the help
catalogue: a value out of range, or values that disagree with one another.
A refusal that needs the board or the intent exits 3.

### D6. Refusals keep their codes

Refusals the library already types (capacity, creator-bound destroy,
single-hop moves) map to catalogue codes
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
second endpoint of a `connect`. `dpaiop` is list only: the firmware
refuses its create on this board, so no object of the family exists to
destroy or label, and the help of `object dpaiop` says so.

## Risks / Trade-offs

- [The fake board accepts an argument mapping the firmware refuses] →
  Each verb's mapping is one call into an operation the board suites
  exercise through the engine; the first board sitting after this change
  runs a scripted plumbing pass, recorded as a follow-up item at
  close-out. No sitting gates the change (R23).
  [SUPERSEDED — the pass sat in this change as suite V-OBJECT-1, before
  the archive; see Recorded gaps.]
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
  included, and connects any two endpoints, so `disconnect` exists for
  `dpni`, `dpsw`, `dpdmux` and `dpci`, and `connect` for a `dpci` pair.
- The read of a network interface's connection gives the peer object
  without its interface, and both backends read a network interface
  wired to a switch or demux interface as disconnected. The report of the
  switch or demux shows that edge, so the interface endpoint comes first
  (D3).
- Plugged: the library sets it for an object of any family through the
  container's assign, with or without a move. It is an operand of
  `dprc assign`, not an attribute of `config`.
- Create and destroy of `dpci`, `dpdcei`, `dpdmai`, `dprtc` and `dpdbg`
  are carried by the wire-primitive port only. Its create leaves the
  object unlabelled and unplugged, so the verb labels it and, for a
  family with no endpoint, plugs it (D3). A `dpaiop` create is carried by
  one backend only and refused by the firmware of this board.
- Create defaults: `dpni` has a library default for every attribute;
  `dpbp` and `dpmcp` take none; `dpio` and `dpcon` take the defaults
  the engine grows pools with, and their reports show the priority count
  and the channel mode as unknown, because no backend reads them back.
  A `dpsw` has no library default in its configuration type; its create
  requires the interface count and takes the values the engine creates a
  switch with for the rest. The flooding and broadcast domains are always
  per forwarding table, the one shape the library accepts.
  A `dpdmux` has no default in its configuration type either; its create
  requires the method and the downlink count and takes the values the
  engine creates a demux with for the default interface and the two table
  sizes. Its options are fixed by the backends and are not offered.
  A `dpci`, a `dpdcei` and a `dpdmai` have no default in their
  configuration types: every create option is required. No backend reads
  back a `dpdcei`'s priority or a `dpdmai`'s two priorities, so their
  reports show those keys as unknown. A `dprtc` and a `dpdbg` take no
  create values, and a `dpdbg` exists in the root container only. The
  board holds one `dprtc` and one `dpdbg`: the library refuses a second
  create before any act and names the one that exists, where the firmware
  would answer only that it has no resources. No backend reads a `dpdbg`'s
  attributes; its report is its container's listing row, the container,
  the label and whether it is plugged, so its verbs answer like every
  other family's and it has a `show`.

## Recorded gaps

What the object verbs cannot read, do not offer, or have not shown on a
board. The board record is suite V-OBJECT-1 (its ledger row in
`models/board/README.md` holds every answer); anything that suite proved
is not listed.

### No backend reads it

| Family | Verb and option | What the operator sees |
|--------|-----------------|------------------------|
| `dprc` | `config --locked` | Accepted on the backend's word: no read shows a container's lock, so this is the one act answered without a check. |
| `dpni` | `create --dist-key-size` | The report key reads unknown: the board never reports it. |
| `dpni` | `show`, `connect` | An interface's own report cannot show an edge to a switch or demux interface, so `dpni connect` takes no interface endpoint; the switch or demux report shows the edge. |
| `dpio` | `create --num-priorities`, `--channel-mode` | Both keys read unknown. |
| `dpcon` | `create --num-priorities` | The key reads unknown. |
| `dpdcei` | `create --priority` | The key reads unknown. |
| `dpdmai` | `create --priorities` | The key reads unknown. |
| `dpdmux` | `show` | `max_dmat_entries` and `max_mc_groups` read unknown on the pinned firmware. |
| `dpsw` | `show` | An interface read over the portal shows taildrop and the maximum frame length as unknown, and no counters. |
| `dpdbg` | `show` | No attribute is read; the report is the container's listing row. |

### Not offered

| Family | What is absent | Why |
|--------|----------------|-----|
| `dpaiop` | Every verb but `list` | The firmware refuses its create on this board and the portal does not carry it. |
| `dpmac` | Every mutating verb but `config --label` | The board's ports are fixed; a port is otherwise the second endpoint of a `connect`. |
| `dpsw` | `create` options for the memory size and the meters per interface | No backend sends them. |
| `dpsw` | `create` options for the flooding and broadcast domains; the option word `ctrl_if_dis` | The library accepts one value for each. |
| `dpdmux` | `create` options, custom key size, memory size, VLAN id count | Fixed by the backends. |
| `dpseci` | Separate transmit and receive queue counts | One count sets both. |
| `dpbp`, `dpcon`, `dpmcp`, `dpio` | `unbind` | No verb releases an object the kernel's allocator holds. On the board a `dpbp` created plugged in the root was taken by the allocator, and its destroy, its unplug and its destroy again were each refused: it stays until a reboot. A pool object meant to be destroyed is created with `--plug false`. |

### Carried by the library, exposed by no verb

- The management port's connect of a `dpni` to a `dpmac` in one call; the
  verb plugs and connects as two acts.
- The wire-primitive port's own forms of a container create, a MAC set,
  assign, unassign, plug and lock: the verbs issue the management port's
  form of each. Its rescan has no verb.
- The kernel seam's unbind of an object from its current driver, for
  every family but `dprc`, `dpsw`, `dpdmux` and `dprtc`.
- The portal's probe acts.

### Not proven on the board

- A bound switch: no driver took a plugged `dpsw` whose interfaces were
  both disconnected, so the driver name `object dpsw show` prints, the
  refused destroy of a bound switch and its `unbind` rest on the fake
  board. The refused destroy of a bound `dpdmux` was not asked.
- `object dpni bind` in the root: the kernel did not take an interface
  connected to an unwired port; a bind that succeeds is shown only
  through the engine's suites.
- A label on a `dpmac`.
- A `dpmcp` created plugged: the suite creates its one `dpmcp` with
  `--plug false`, since each destroy costs a command portal until reboot.
- Every verb on `--backend restool`: the suite runs the default route.
  This leaves unshown that restool's destroy of a `dpseci` addresses the
  child container that holds it.
- Traffic through a switch and its teardown (suite V-DPSW-5): the run met
  the kernel fault of `docs/upstream/findings.md` finding 52 before its
  traffic steps. The fault follows a failed interface-driver probe of a
  `dpni` in a kernel-bound child container; that probe is the question to
  answer before the suite sits again.

### Where the fake board differs from a board

- It refuses a label or MAC set from the root on a child's `dpni`; the
  board takes it.
- It accepts a connect whose peer does not exist.
- Its `dpcon` and `dpio` creates on the management port ignore the
  priority count and the configuration.
- It reads a `dpni` created without sizes as zero queues and zero traffic
  classes, and no refusal hook reaches a `dpni` create or destroy.
- It answers the reads of `dpci`, `dpdcei`, `dpdmai` and `dprtc` for
  fixed ordinals only, and cannot show a `dpdbg` create in a child, which
  no verb can ask for: the library refuses the create of a root-only
  family in a child before any act.
- Its probe of a bound interface reads deferred unless a test sets it.

### Two debts the next change deletes

- A verb asks the backend for the root container in the middle of its
  work, instead of holding it from the start of the run.
- The adapters hold create sequences (create, label, plug) of their own,
  in two orders, beside the one order the object verbs issue (ADR-0010).
  The engine's creates therefore still plug before they label.
