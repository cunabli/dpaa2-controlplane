# ADR-0030: Plugging is the hand-over, and its default follows the endpoint role

- **Status:** Accepted — `object-mutations` apply (ledger bead
  `dpaa2-controlplane-zkxr`, task bead `dpaa2-controlplane-zkxr.37`)
- **Supersedes / relates to:** ADR-0019 (the family classification this
  rule reads: `endpointPorts` of `FamilyParams`); ADR-0022 (the edge
  kinds and the populate, connect, bind order this rule generalizes);
  ADR-0029 (the operator surface whose create and connect verbs carry
  the rule); ADR-0012 (the companions a driver's probe draws)

## Context

An MC object is either plugged or unplugged in the container that holds
it. Plugging puts the object on that container's bus: the owner of the
container sees it, and the driver that serves the family, when there is
one, takes it and probes. An unplugged object is listed by the container
and is invisible to every consumer. A buffer pool is allocatable only
while plugged (`docs/baseline/dpbp.md` DPBP-I2).

Plugging is therefore the hand-over of an object to its consumer, and a
probe acts on what it finds at that moment. The network interface
driver's probe completes only when the container's pool holds its
companions, and reads the connection the interface holds
(`docs/baseline/dpni.md` DPNI-I3, DPNI-I4). The switch driver's probe
draws its companions and resets the switch (`docs/baseline/dpsw.md`
DPSW-I3, DPSW-I4).

A verb that creates an object must either plug it or leave it unplugged.
When that choice is made family by family, the operator has to remember
which creates give a usable object and which need a second command, and
every new family adds a case.

## Decision

1. **The plug default of a family follows its endpoint role.** The role
   is read from the family's endpoint surface, the `endpointPorts` of its
   `FamilyParams`, and is stated once in the model and once in the
   library; no verb decides it for itself.

   | Role | Endpoint surface | Create leaves the object | Plugged by |
   |---|---|---|---|
   | leaf | none | plugged | its create |
   | edge | one endpoint | unplugged | its connect |
   | hub | interfaces | unplugged | a plug of its own, after its interfaces are connected |

2. **A leaf is complete at create.** Nothing is done to it before its
   consumer takes it, and it is of no use unplugged, so its create plugs
   it. The opt-out states the exception: `--plug false`. One plug is never
   issued: where the kernel serves the container, and its driver for the
   family takes no object created after boot and already holds one, the
   plug could only be probed and refused (ADR-0008), so the verb that
   would issue it is refused before any act. The two ways forward are the
   opt-out and a container the kernel does not serve.

3. **An edge is plugged by its connect.** The consumer's probe wants the
   connection in place, so the create leaves the object unplugged and the
   connect plugs each unplugged end of the edge before connecting.
   `--plug false` on the connect skips the plug.

4. **A hub is plugged last.** Its interfaces are connected first; its
   connect plugs the edge object it faces and never the hub. The hub is
   plugged where it stands by the container's assign.

5. **A plug that a verb adds is its own act.** It is issued after the
   act it follows, checked against the board like any accepted act, and
   named when it fails. No verb unplugs: unplugging stays the container's
   assign.

6. **Families outside the rule are named.** A container is bound, not
   plugged. A `dpmac` is born with the board and never created. A family
   the board cannot create has no create to plug.

## The family-by-verb matrix

The matrix states, for each family, its role, how a create leaves the object, the verb that plugs it and the opt-out. A test holds each row to the library's role and to the command tree, and the role to the `endpointPorts` of the family's model.

| Family | Role | A create leaves it | Plugged by | Opt-out |
|---|---|---|---|---|
| `dprc` | outside the rule | bound, not plugged | none | none |
| `dpni` | edge | unplugged | `object dpni connect` | `--plug false` on the connect |
| `dpmac` | outside the rule | never created | none | none |
| `dpbp` | leaf | plugged | `object dpbp create` | `--plug false` on the create |
| `dpio` | leaf | plugged | `object dpio create` | `--plug false` on the create |
| `dpcon` | leaf | plugged | `object dpcon create` | `--plug false` on the create |
| `dpmcp` | leaf | plugged | `object dpmcp create` | `--plug false` on the create |
| `dpseci` | leaf | plugged | `object dpseci create` | `--plug false` on the create |
| `dpsw` | hub | unplugged | `object dprc assign` | none |
| `dpdmux` | hub | unplugged | `object dprc assign` | none |
| `dpaiop` | outside the rule | never created | none | none |
| `dpci` | edge | unplugged | `object dpci connect` | `--plug false` on the connect |
| `dpdcei` | leaf | plugged | `object dpdcei create` | `--plug false` on the create |
| `dpdmai` | leaf | plugged | `object dpdmai create` | `--plug false` on the create |
| `dprtc` | leaf | plugged | `object dprtc create` | `--plug false` on the create |
| `dpdbg` | leaf | plugged | `object dpdbg create` | `--plug false` on the create |

## Rejected alternatives

- **Every create leaves the object as the backend's act leaves it.** One
  act per verb, and a created clock or buffer pool that nothing can use
  until a second command the operator must know to run.
- **Every create plugs.** A plugged hub is taken by its driver before its
  interfaces are connected, and a plugged edge is probed before it has a
  peer.
- **One plug option on every create with a per-family default the
  operator reads from the help.** The default is still decided family by
  family; the role says why, and the help can then say it in one line.

## Revisit triggers

- A family gains an endpoint surface it did not have, or a consumer that
  must take it before it is connected: its role and this table are read
  again.
- The board shows that a connect is refused or lost on a plugged edge
  object of some family: decision 3 needs that family's order stated in
  the model.

## Consequences

- The role is one more derived fact of the family classification; the
  object verbs and the convergence engine read the same one.
- A create or a connect may issue several acts in order (create, label,
  plug; plug, connect). A failure names the act that failed and the
  object is reported as it stands; nothing is undone.
- The family-by-verb matrix printed for operators carries the role and
  the verb that plugs, so the rule is read in one place.
