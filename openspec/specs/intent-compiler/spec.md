# intent-compiler Specification

## Purpose
TBD - created by archiving change intent-layer. Update Purpose after archive.
## Requirements
### Requirement: Intent is a frontend-neutral vocabulary of network constructs
The `dpaa2-api` crate SHALL define an `Intent` type composed of five
constructs — tenant (name, dataplane `kernel-netlink`, `userspace-poll`, or
`userspace-event`, a `max_cores` budget, and an `isolation` of `public`,
`restricted` — which carries the `pool` holder name as its payload —
or `isolated`, defaulting to `isolated`),
port (dpmac anchor, rate, and an owning tenant reference), link (two
tenant-reference ends),
fabric (members — ports, tenants, or fabrics — and a `switching`
qualifier, hardware or software), and crypto (per tenant, with a `flows`
count) — carrying no serialization derives and no field for a dpio, dpbp,
dpcon, dpmcp, queue or worker count. A `restricted` tenant without a pool,
and a pool on a non-restricted tenant, SHALL be unrepresentable in the
type. Every tenant reference — a port's owning tenant and each link end
— SHALL be one shared two-case sum: the reserved kernel, or a declared
tenant name. The sum SHALL carry no default: a programmatic intent
states every reference explicitly, and "an omitted port tenant means
the kernel" is a rule of the TOML boundary applied by the parser, never
by the type. No empty-string sentinel or optional SHALL stand for an
absent pool or for a tenant reference. The tenant name `kernel` SHALL be
reserved for the root-container `kernel-netlink` dataplane, is implicitly
`public`, and MAY be named at a link interface end without being declared.
(ADR-0005 §1, ADR-0012)

#### Scenario: A port without a tenant belongs to the kernel
- **WHEN** an intent contains a port that names no tenant
- **THEN** the port's tenant is the sum's kernel case, the port is owned
  by the reserved `kernel` tenant in the root container, and no refusal
  can name `kernel` as an absent tenant — the kernel case carries no name
  to refuse

#### Scenario: A chain of switches is stated as composition
- **WHEN** a software fabric forwarded by a userspace-poll tenant lists
  a hardware fabric as a member
- **THEN** the plan holds the kernel's dpsw with that tenant's dpni on
  one of its interfaces, no second dpsw, and no pseudo-wire

#### Scenario: No count field exists
- **WHEN** the `Intent` type is inspected
- **THEN** no construct exposes a dpio, dpbp, dpcon, dpmcp, queue or
  worker count; the only numbers are `max_cores`, a crypto `flows`, and
  port `rate`

#### Scenario: A declared kernel-netlink namespace is child-resident
- **WHEN** an intent declares an `isolated` `kernel-netlink` tenant other
  than the reserved kernel
- **THEN** the plan holds its own kernel-bound child DPRC, its dpnis at
  cpus transmit queues, and the child-resident kernel draw — dpio 0
  (the per-CPU dpio service is kernel-global), dpbp and dpmcp one per
  dpni, dpcon one per online CPU per dpni

#### Scenario: A restricted tenant co-resides in its holder's container
- **WHEN** an intent declares a `restricted` tenant whose `pool` names a
  `public` holder of the same dataplane
- **THEN** the tenant's objects are created in the holder's child DPRC,
  the tenant derives no DPRC of its own, and it keeps its own dataplane
  companion draw

#### Scenario: An illegal pool shape is unrepresentable
- **WHEN** Rust code attempts to state a `restricted` tenant with no
  pool, or a pool on a `public` or `isolated` tenant
- **THEN** the program does not compile — the shape has no constructor —
  and no `Refusal` variant exists for either shape

#### Scenario: A pool holder is refused when illegal
- **WHEN** a `restricted` tenant's `pool` names a holder that is absent,
  not `public`, itself pooled, or of a different dataplane than the
  drawer
- **THEN** the compile refuses by name and never derives the drawer into
  an illegal container

#### Scenario: The kernel is nameable at a link end
- **WHEN** a link names `kernel` at one end and the intent never declares
  the kernel tenant
- **THEN** the parser yields the sum's kernel case for that end, the
  compile does not refuse it as absent — structurally it carries no name
  to refuse — and the kernel's link-end dpni is materialised in the root
  container at cpus transmit queues

### Requirement: The inventory is the observed hardware offer
The compiler SHALL take an `Inventory` value describing what the
hardware offers: each dpmac with its `max_rate`, `eth_if`, `link_type`,
and an availability of `Free`, `Reserved` with a reason (the ADR-0003
safety matrix), or `Foreign` with its owner (DPL-owned objects,
ADR-0001 §4); and each pool ceiling as a three-valued `Ceiling` —
`Counted`, `Observed` with provenance, or `Unknown` (ADR-0011). The
inventory SHALL be produced by reading the board or by loading the
reference snapshot; it SHALL NOT be operator-written.

#### Scenario: Inventory from the reference snapshot
- **WHEN** a test loads `models/board/baselines/reference.json`
- **THEN** it yields an `Inventory` whose dpmacs and pool counts match
  the snapshot, with no board attached

#### Scenario: Inventory from the board
- **WHEN** `ensure` runs
- **THEN** the inventory is read from `dpmac info` and the container's
  resource listing before compilation

#### Scenario: Reserved and foreign anchors are inventory facts
- **WHEN** the inventory is built for the reference board
- **THEN** dpmac.3 reads `Free`, dpmac.17 reads `Reserved`, the
  DPL-provisioned dpni.0 reads `Foreign`, the dpbp ceiling reads
  `Counted`, the dpni ceiling reads `Observed` citing ADR-0011, and
  dpcon's reads `Unknown`

### Requirement: Compilation is pure, total, and deterministic
`compile(intent, inventory)` SHALL be a pure function returning
`Result<Compiled, BTreeSet<Refusal>>` — the compiled plan and its
warnings, or the complete refusal set: same inputs, same output; no
I/O; every intent either compiles to a complete plan or is refused
with a named rule.
(ADR-0005 §2)

#### Scenario: Same intent, same plan
- **WHEN** the same intent and inventory are compiled twice
- **THEN** the two plans are equal object-for-object, including
  emission order and provenance

#### Scenario: Every outcome is a plan or the complete refusal list
- **WHEN** any intent is compiled
- **THEN** the result is a plan or a non-empty list of `Refusal`
  values, one per violated rule, each naming the rule and the offending
  construct; no panic, no partial plan, and no violation hidden behind
  an earlier one

### Requirement: Companion counts derive from dataplane and budget, never from the operator
The compiler SHALL derive the thread count T from the declared per-class
workers-per-port table (T = 1 main + Σ workers over the terminated
ports) bounded by `max_cores`, and the companion set from the
dataplane per ADR-0012: userspace-poll per child dprc dpio = 2·T, dpbp =
2, dpmcp = one per process, dpni transmit queues ≥ T; kernel dpio one
per online CPU, dpbp and dpmcp one per consuming object plus one dpmcp
per dpio; dpcon one per polled queue; one dpseci per `[[crypto]]` block a
tenant declares, each with `num_queues ≥` that block's own `flows` and
`HAS_CG` — a tenant's blocks are ordered, so its Nth block sizes its Nth
dpseci (ordinal N) and no ceiling folds distinct blocks together; dpsw
`num_ifs` = port count, `max_fdbs ≥
num_ifs`, PER_FDB flooding and broadcast, control interface enabled.

#### Scenario: Userspace-poll router derives its companions
- **WHEN** a userspace-poll tenant owns two 10G ports and the table
  gives T = 5
- **THEN** the plan holds one child DPRC, two dpnis with at least 5
  transmit queues, 10 dpios, 2 dpbps, 1 dpmcp, and one dpcon per polled
  queue, each keyed (tenant, family, ordinal) with its label carrying
  the owning construct's name, and each with a provenance tree naming
  the rule and the tenant

#### Scenario: Thread count is marked unmeasured
- **WHEN** provenance for a derived T is printed
- **THEN** it names the rate-table row and the mark `unmeasured`

### Requirement: The compiler refuses by name
The compiler SHALL refuse, with a variant naming the rule and the
offending construct, on: a construct naming an undeclared tenant
(`TenantAbsent`, DPDCEI-I1 generalised), whose payload SHALL identify the
referencing site as a typed enum (port, link end, fabric forwarder,
crypto, extra, pool drawer) rather than a construct-name string, so no
reserved token can collide with a declared construct name; a tenant
declared under the reserved name `kernel` in any shape other than the
exact reserved kernel value, which the shell legitimately injects
(`KernelDeclared`); a link
whose two ends resolve to the same tenant (`LinkSelfLoop`); a rename
`from` claiming a construct that is currently declared and not itself
renamed (`RenameDoubleClaim`); an unanchored dpmac (not in
the inventory); a reserved or foreign dpmac; a dpmac claimed by two
constructs; a port rate above its dpmac's `max_rate`; a hardware fabric
forwarded by a tenant other than the kernel; a member port whose tenant
is not its fabric's forwarder; a hardware fabric inside a hardware
fabric; a derived T above the tenant's `max_cores`;
an extra on a family that is not one of the four companions, or an extra
whose count is below 1; a crypto block whose flows are below 1, or above
one dpseci's 16 queue pairs (`DPSECI_MAX_QUEUE_NUM`) — one block is one
device, so the demand is refused, not clamped, and split across blocks; a
userspace-poll tenant terminating a rate class with no
seeded worker row; a tenant whose dataplane has no companion pricing
(`userspace-event` today); a pool holder that is absent, not
`public`, or itself pooled (no chains), or a drawer whose dataplane
differs from its holder's (the reserved kernel counting as
kernel-netlink); a member naming an undeclared port or fabric, or a
fabric listing itself as a member; and cross-tenant infeasibility, where the
sum of derived draws exceeds a `Counted` or `Observed` ceiling — naming
the family, the amount needed, and the amount available. An `Unknown`
ceiling SHALL produce a warning in provenance, never a refusal. The
compile-side `KernelDeclared`, `LinkSelfLoop`, and `RenameDoubleClaim`
rules SHALL mirror their parse-side twins verbatim, each site carrying a
doc note naming its twin (deliberate duplication across the config→api
seam, design D11). The
`Refusal` and `Dataplane` types SHALL be `#[non_exhaustive]`, justified
by the change-#4 passthrough. No corpus-wide `PoolShortfall` variant is
reserved: the reconciler's live-census refusal role went to the
family-namespaced `ShrinkBelowDraw` refusal plus the ADR-0020 typed
reboot-required residue — a deliberate no-corpus-wide-refusal choice
living in `crates/dpaa2-api/src/families/pool_lifecycle.rs` (review
PASS1-F14/PASS4-F3).

#### Scenario: Core budget exceeded
- **WHEN** a userspace-poll tenant's table row gives T = 5 and
  `max_cores` = 4
- **THEN** compilation is refused with `CoreBudgetExceeded` naming the
  tenant, T, and the budget

#### Scenario: Two tenants overdraw the buffer-pool ceiling
- **WHEN** three userspace-poll tenants need 6 dpbps and the inventory
  lists 5
- **THEN** compilation is refused with `Infeasible` naming dpbp, 6,
  and 5

#### Scenario: A dpmac claimed twice
- **WHEN** a port and a fabric both name `dpmac.7`
- **THEN** compilation is refused with `DoubleClaimed` naming the dpmac
  and both constructs

#### Scenario: A hardware fabric forwarded by a userspace-poll tenant
- **WHEN** a hardware-switched fabric names a userspace-poll tenant as
  its forwarder
- **THEN** compilation is refused with `FabricNotKernelForwarded`

#### Scenario: A reserved anchor
- **WHEN** a port names `dpmac.17`
- **THEN** compilation is refused with `Reserved` carrying the
  inventory's reason

#### Scenario: An unseeded rate class is refused, not extrapolated
- **WHEN** a userspace-poll tenant terminates a port whose rate class
  has no workers-per-port row (a 40G port against the table's 10G and
  25G rows)
- **THEN** compilation is refused with `UnknownRateClass` naming the
  tenant and its port rates

#### Scenario: All violations at once
- **WHEN** an intent claims `dpmac.17` and also exceeds `max_cores`
- **THEN** the refusal list holds both `Reserved` and
  `CoreBudgetExceeded`

#### Scenario: A programmatic self-loop link is refused
- **WHEN** an `Intent` built in Rust (never parsed) contains a link
  whose two ends name the same tenant
- **THEN** compilation is refused with `LinkSelfLoop` naming the link,
  and the link never reaches derivation

#### Scenario: A programmatic kernel declaration is refused
- **WHEN** an `Intent` built in Rust declares a tenant named `kernel`
  whose shape differs from the exact reserved kernel value
- **THEN** compilation is refused with `KernelDeclared`; an intent
  carrying the exact reserved value is accepted, because the shell
  injects that value when completing the kernel and compile cannot
  distinguish the injection from a declaration

#### Scenario: A programmatic rename double-claim is refused
- **WHEN** an `Intent` built in Rust carries a construct whose rename
  `from` names another construct that is currently declared and not
  itself renamed
- **THEN** compilation is refused with `RenameDoubleClaim` naming the
  claiming construct and the contested name

#### Scenario: A port named pool cannot collide in refusal rendering
- **WHEN** an intent declares a port named `pool` and a restricted
  tenant whose pool holder is undeclared
- **THEN** the `TenantAbsent` refusal for the missing holder identifies
  the drawing tenant through the typed referrer, distinguishable from
  any refusal referring to the port `pool`


### Requirement: The reserved kernel resolves at every reference site

The reserved kernel SHALL be a resolving referent at every site that can
name a tenant, on both boundaries: at the `TenantRef` sites this holds by
construction (the `Kernel` case carries no name to be absent), and at the
three `TenantName` reference sites — a fabric's forwarder, a crypto
allocation's tenant, an extra allocation's tenant — compile SHALL treat
the reserved kernel name as declared, exactly as the parse boundary's
resolution rule already does. No `TenantAbsent` refusal SHALL ever carry
the reserved kernel name. Whether a kernel object materialises for such a
reference remains owned by the existing materialisation triggers; this
requirement governs resolution only.

#### Scenario: A kernel-forwarded fabric with no kernel port compiles past resolution

- **WHEN** an intent declares a hardware fabric whose `forwarded_by` names
  the reserved kernel, with tenant-only members and no port owned by the
  kernel
- **THEN** compile emits no `TenantAbsent` refusal for the fabric's
  forwarder, and the refusal set for the intent is otherwise unchanged

#### Scenario: A kernel crypto allocation resolves

- **WHEN** an intent carries a crypto allocation whose tenant names the
  reserved kernel and no kernel port exists
- **THEN** compile emits no `TenantAbsent` refusal for that allocation

#### Scenario: Duplicate construct names remain a parse-boundary refusal

- **WHEN** a programmatic intent carries two constructs of different
  families sharing one name
- **THEN** compile emits no duplicate-name refusal — the raw parse layer
  deliberately owns that check, and the one-sided posture is recorded
  against design D11 in ADR-0013 §5

### Requirement: Derived counts are requests; extras add on top
Every derived count SHALL be a *request*; an `[extra.<tenant>]` entry,
declared per (tenant, family), SHALL add its `count` on top, so the effective count
SHALL be request + count — raise-only by construction. Only the four
companion families dpio/dpbp/dpmcp/dpcon SHALL accept an extra; any other
family SHALL be refused, and `count` SHALL be at least 1. Provenance for
the affected objects SHALL print both the request and the extra.

#### Scenario: An extra adds to the request
- **WHEN** a userspace-poll tenant with T = 5 (dpio request 10) declares
  the extra `dpio += 4`
- **THEN** the plan holds 14 dpios whose provenance reads request 10,
  extra 4

#### Scenario: An extra on a non-companion family
- **WHEN** the same tenant declares an extra on `dpni`
- **THEN** compilation is refused with `ExtraNotCompanion` naming dpni

#### Scenario: An extra with a non-positive count
- **WHEN** the same tenant declares the extra `dpio += 0`
- **THEN** compilation is refused with `ExtraNotPositive` naming dpio and
  the count 0

#### Scenario: A crypto block with no flows
- **WHEN** a `[[crypto]]` block declares `flows = 0`
- **THEN** compilation is refused with `CryptoFlowsNotPositive` naming the
  tenant, the block's 1-based declaration ordinal, and the flows 0

#### Scenario: A crypto block over the device ceiling
- **WHEN** a `[[crypto]]` block declares `flows = 17`
- **THEN** compilation is refused with `CryptoFlowsOverDevice` naming the
  tenant, the block's declaration ordinal, the flows 17, and the device
  maximum 16 — a block at `flows = 16` is accepted, and the remedy for a
  larger demand is splitting it across blocks

#### Scenario: Two crypto blocks size two dpsecis
- **WHEN** a tenant declares two `[[crypto]]` blocks with distinct `flows`
- **THEN** the plan holds two dpsecis, the first block's `flows` sizing
  the first dpseci (ordinal 1) and the second block's `flows` the second
  (ordinal 2), each `num_queues` its own block's, with no ceiling folding
  the two together

### Requirement: Every derived value carries a provenance tree
Each object and each sized attribute in the plan SHALL carry a
provenance tree: the rule that produced it and the values it consumed,
each with its own provenance, down to the declared construct and the
evidence anchor (baseline section or ADR) the rule cites.

#### Scenario: Provenance names the anchor
- **WHEN** the plan's dpbp entries for a userspace-poll tenant are
  inspected
- **THEN** each reads rule `dpbp-pair`, construct the tenant's name,
  anchor `ADR-0012`

#### Scenario: Provenance reaches the declared construct
- **WHEN** a userspace-poll tenant's dpio count is explained
- **THEN** the tree reads `dpio ×10 ← 2·T ← T = 5 ← 1 + Σ workers ←
  workers-table(10G ⇒ 2, unmeasured) ← port wan0 rate = 10G, port wan1
  rate = 10G`, and each node names its anchor

### Requirement: Derived objects are keyed, labels carry the construct name
Each derived object SHALL be identified by the key (tenant, family,
ordinal); its DPRC label SHALL carry the owning construct's bare name
(ADR-0015 decisions 9 and 13 — never an ordinal-bearing rendering);
and desired↔observed matching SHALL be by key, never by object name
(ADR-0010).

#### Scenario: The label is the owning construct's name
- **WHEN** the plan is emitted for a tenant named `router`
- **THEN** its third dpio carries key (`router`, dpio, 3) and label
  `router`, and the same intent compiled again yields the same key
  and label

### Requirement: Plan relationships are unrepresentable if wrong
The plan type SHALL admit edges, container memberships, and companions
only through constructors that take the deriving construct as a
witness, so that a free-standing companion, a dpmac at a link end, a
dpni connected twice, or an isolated tenant's object outside its own
child container cannot be constructed. A restricted tenant's objects
SHALL carry its holder's container while keeping their own keys, and an
isolated tenant's container SHALL hold that tenant's objects alone (it
is never a pool target, since a holder must be public). Emission order
SHALL follow `object-model.md` §5 (pool companions before tenant
objects; a kernel-dataplane dpio before its dpmcp) as a property of
construction.

#### Scenario: No free-standing companion
- **WHEN** code attempts to add a dpio to a plan without a tenant
- **THEN** it does not compile

#### Scenario: An isolated container is sole-tenant
- **WHEN** a plan places an isolated tenant's objects
- **THEN** they all sit in that tenant's own child container and no
  other tenant's object appears there

#### Scenario: Order is a property of construction
- **WHEN** any plan is emitted
- **THEN** every companion precedes the tenant object that draws it,
  without a post-hoc sort

### Requirement: The intent layer is additive over api, mc and hal
`Intent`, `Inventory` and `compile` SHALL be an additive layer:
`reconcile`, `McControl`, `KernelControl` and the HAL SHALL NOT depend
on them, and the plan's constructors SHALL be public so a
`DesiredTopology` can be built without `Intent` while keeping the
relationship locks. Raw object-level escape hatches SHALL be addable at
the plan layer without changing the compiler; none is defined here.

#### Scenario: Library use without intent
- **WHEN** a program builds a plan through the constructors and calls
  `reconcile`, then drives `McControl` with the transitions
- **THEN** it compiles and runs with no `Intent`, no TOML, and no
  `dpaa2-config` dependency

#### Scenario: The compiler is not a gate on the MC
- **WHEN** `dpaa2-mc` is used directly
- **THEN** no type from the intent layer is required

### Requirement: The intent model is executable and gated by the user manual
`models/intent/` SHALL carry the vocabulary as Quint types, the
derivation as pure definitions, every rule as a named invariant citing
its evidence anchor, the three scenarios (hardware-switched fabric under
a core budget; virtual fabric between two child dprcs; userspace router
with crypto flows) each with a refused negative twin, a random-simulation
run over a finite intent alphabet, and the reference board's provisioning
as a fit-check scenario diffed against the snapshot. The gate artefact
SHALL be `docs/adr/0013-accepted-intent-vocabulary.md` — constructs, inputs, derived quantities,
refusals, the scenarios as worked examples — and the README example,
written before any Rust; a decision bead *intent vocabulary accepted*
SHALL gate every Rust task and SHALL be closed at gate review of that
document, which then ships as the reference; the
decision is recorded as an ADR-0005 amendment.

#### Scenario: A negative twin is refused in the model
- **WHEN** scenario (1) is run with `max_cores` below the derived T
- **THEN** the model's compile yields the `CoreBudgetExceeded` refusal
  and the invariant run stays green

#### Scenario: The fit check finds the idle portals
- **WHEN** the reference board's provisioning is compiled and diffed
  against the snapshot
- **THEN** the diff reports the userspace-poll child dprc's two extra
  dpmcps and nothing else unexplained

#### Scenario: Rust waits for the gate
- **WHEN** the gate bead is open
- **THEN** no task touching `dpaa2-api` or `dpaa2-config` is ready

#### Scenario: The manual is the reviewed artefact
- **WHEN** the gate bead is closed
- **THEN** `docs/adr/0013-accepted-intent-vocabulary.md` exists, every scenario in it matches a
  `scenarios/<name>.toml`, and the ADR-0005 amendment cites it

### Requirement: A declared consumer derives its container
The compiler SHALL derive, for each declared consumer runtime, its child-DPRC
realization: restool-default options mask ({SPAWN, ALLOC, OBJ_CREATE,
IRQ_CFG}_ALLOWED — the board-verified VPP-container mask), placement under the
root container, and a label carrying the consumer's name-keyed identity
(ADR-0015). The kernel tenant remains the root container and never derives a
child (ADR-0005).

#### Scenario: Consumer container derivation
- **WHEN** intent declares a consumer runtime
- **THEN** the derived model contains one child DPRC with exactly the default options mask, root placement, and the consumer's name as label, with per-object rule provenance citing the baseline anchor

#### Scenario: Kernel tenant derives no container
- **WHEN** intent declares the kernel tenant
- **THEN** the derived model contains no child DPRC for it

#### Scenario: Derivation folds the companion draws the pool construct consumes
- **WHEN** a consumer is derived under this change
- **THEN** derivation emits the folded per-port companion draws the pool construct consumes (design D9) — tiles #5 and #6 are both delivered — while the consumer derives no inline companion objects (DPIO/DPBP/DPCON/DPMCP) or DPNIs of its own, because the pool passes own them (single provider)


### Requirement: dpni options derive purely from Dataplane and interface construct
The compiler SHALL choose each derived dpni's option set solely from the
owning tenant's `Dataplane` and the interface construct, using the two
board-verified profiles: the PMD profile (`DPNI_OPT_SINGLE_SENDER,
DPNI_OPT_CUSTOM_CG, DPNI_OPT_HAS_KEY_MASKING, DPNI_OPT_HAS_OPR,
DPNI_OPT_OPR_PER_TC` plus raw `0x80000000`) for `userspace-poll`
consumers and the kernel profile (`DPNI_OPT_HAS_KEY_MASKING` only) for
`kernel-netlink` consumers. The intent vocabulary and the TOML schema
SHALL NOT name a `DPNI_OPT_*` and SHALL NOT carry a per-interface
override; dry-run provenance SHALL attribute each chosen option to its
profile rule.

#### Scenario: Options never appear in intent
- **WHEN** an operator declares any valid intent
- **THEN** no construct accepts an option token, and the derived plan
  carries the profile-chosen option set with per-object rule provenance

#### Scenario: Profile follows the binding consumer
- **WHEN** two tenants differing only in dataplane declare the same
  interface construct
- **THEN** the `userspace-poll` tenant's dpni derives the PMD profile and
  the `kernel-netlink` tenant's dpni derives the kernel profile

### Requirement: Zero-value intent escape hatches are closed
The intent vocabulary SHALL NOT admit a zero-value construction path
that bypasses the `TenantRef::from_name` discipline: `Isolation` and
`Intent` SHALL NOT be constructible via `Default`, and an empty
`TenantName` SHALL be unconstructible outside its internal sentinel role.
Every intent that was valid before this change SHALL keep its meaning.

#### Scenario: Zero-value intent does not construct
- **WHEN** code attempts to build an `Intent` or `Isolation` from a
  default/zero value without routing tenant references through
  `TenantRef::from_name`
- **THEN** the construction is unrepresentable at the type level

#### Scenario: Frozen traces replay unchanged
- **WHEN** the pre-change frozen intent traces replay through the
  compiler after the hazard closure
- **THEN** every accepted intent compiles to the identical plan and every
  refusal keeps its variant

### Requirement: The compiled dpseci carries its complete create surface

The compiler SHALL complete the planned dpseci so the southbound can
actually create it: priorities derive as the uniform constant
`[2; num_queues]` (the verified deployed profile; the SEC scheduler
semantics of the value are baseline unknown #4, so no intent knob
exists), and options derive as `HAS_CG` only (ADR-0013 unamended — the
safety bit, nothing else; `HAS_OPR`/`OPR_SHARED` are never derived).
The provenance tree on both values SHALL name the rule and its
citation, like every derived value.

#### Scenario: A crypto block compiles to a creatable dpseci

- **WHEN** a `[[crypto]]` block with `flows = 3` compiles
- **THEN** the planned dpseci carries `num_queues = 3`, priorities
  `[2, 2, 2]`, and the option set `{HAS_CG}`, each with rule provenance

#### Scenario: No intent field reaches priorities or OPR bits

- **WHEN** any accepted intent compiles
- **THEN** every planned dpseci's priorities are uniform 2 and its
  options exactly `{HAS_CG}` — no intent vocabulary exists to vary
  either

### Requirement: Compiled link edges are actuatable plan output
The compiler SHALL emit the dpni↔dpni link edge it derives (rules
`link-edge` and `fabric-wire`, ADR-0013 §link) as a first-class
actuatable edge in the compiled plan — the edge the reconciler issues a
`dprc connect` for — rather than a plan-only residue that derives,
dry-runs, and stays unactuated. The edge SHALL be constructed through the
same witness-taking plan constructors the port edge uses, so it carries
the deriving construct and the common-ancestor resolution the reconciler
consumes. Derivation of the edge itself SHALL be unchanged from
`intent-layer`: an intent that compiled before this change yields the
same edge.

#### Scenario: A declared link compiles to an actuatable edge
- **WHEN** an intent declares a dpni↔dpni link
- **THEN** the compiled plan carries the link as an actuatable edge with
  its deriving construct and ancestor resolution, and the same intent
  compiled before this change derived the identical edge

### Requirement: The dpcon priority knob derives additively
The compiler SHALL accept an additive dpcon priority knob (DPCON-I3,
design D9) and record it as per-object provenance naming the knob; the
derived dpcon's create operand stays the companion default, since the WQ
priority binds only at consumer registration (the consumer-rig trigger
recorded on the COVERAGE DPCON-I3 row). The knob SHALL be additive only:
when it is absent, the derived dpcon is exactly what the current
companion derivation produces (defaults preserve the current
derivation).

#### Scenario: The priority knob records provenance
- **WHEN** a tenant declares the dpcon priority knob
- **THEN** the derivation emits exactly one provenance node naming the
  knob and the DPCON-I3 anchor, and the dpcon create operand is
  unchanged

#### Scenario: Absent knob preserves current derivation
- **WHEN** no dpcon priority knob is declared
- **THEN** the derived dpcon is identical to the pre-change companion
  derivation, with no priority field forced

### Requirement: The switched-domain construct joins the accepted vocabulary

The intent vocabulary (ADR-0013, amended by this change) SHALL accept
the **switched-domain** construct: N ports — dpmac uplinks and member
dpnis — forming one kernel-steered L2 domain. The pure derivation
compiler SHALL derive, with per-object rule provenance: `num_ifs` =
declared port count; `max_fdbs ≥ num_ifs` (the kernel runs
FDB-per-port); `max_fdb_entries` = declared `mac_table_size`
(learnable MACs per switched domain) × port count — compensating the
kernel's even per-port FDB split — or an explicit 1024 (the reference
manual's family default) when undeclared; the 0 let-MC-decide sentinel
SHALL never be emitted (DPAA2UM self-contradicts on its meaning: 64 on
p. 487 vs 1024 in Table 101/p. 505); flooding and broadcast forced
`PER_FDB` and the control interface enabled (DPSW-I1 — these are
derivation outputs, never user knobs); companions exactly 1 dpmcp +
1 dpbp placed in the dpsw's own container (DPSW-I3).

#### Scenario: Dry-run shows the provenance of every forced field

- **WHEN** a switched-domain intent is compiled with dry-run
- **THEN** the plan names each derived field with the rule that set it,
  and the `PER_FDB`/ctrl-if fields cite the bindability law, not user
  input

#### Scenario: The sizing rule distinguishes declared from defaulted

- **WHEN** a switched-domain is compiled with dry-run
- **THEN** the MAC-table sizing provenance is named `mac-table` when
  `mac_table_size` was declared and `mac-table-default` when it was
  not, and all rendered provenance text is single-line data carrying
  no internal law or decision identifiers

#### Scenario: An overdrawn MAC table is refused typed

- **WHEN** a switched-domain declares a `mac_table_size` whose product
  with its port count exceeds the 16-bit `max_fdb_entries` bound
- **THEN** compilation returns a typed refusal whose message states
  the hardware limit and the operator's own numbers, with no process
  identifiers

#### Scenario: MAC-table sizing on a software fabric is refused

- **WHEN** a software-switched fabric declares `mac_table_size`
- **THEN** compilation returns a typed refusal naming the field as
  hardware-switch sizing the software forwarder owns itself

#### Scenario: An empty switched-domain is refused

- **WHEN** a switched-domain declares zero member ports
- **THEN** compilation returns a typed refusal stating the hardware
  bound (the MC accepts 1–65535 interfaces), closing the only path
  that could derive a 0 `max_fdb_entries`

#### Scenario: The derivation invariants hold

- **WHEN** the derivation invariants run over generated intents
- **THEN** every compiled switched-domain satisfies the DPSW-I1
  predicate and the companion count law

### Requirement: Non-kernel steering of a switched domain is refused typed

The compiler SHALL refuse, with a typed refusal naming the regime law,
any switched-domain whose steering owner is not the kernel: DPDK/VPP
cannot bind a dpsw (DPSW-I6 — the scan discards it silently), so a
VPP-steered switched-domain is an invalid topology, not a deferred one.
A VPP/DPDK tenant SHALL be expressible only as a dpni member of the
domain.

#### Scenario: A VPP-steered domain is refused at compile

- **WHEN** an intent declares a switched-domain steered by a non-kernel
  tenant
- **THEN** compilation returns the typed regime refusal and no plan is
  produced

#### Scenario: A VPP member port compiles

- **WHEN** an intent declares a kernel-steered switched-domain with one
  member dpni owned by a VPP tenant
- **THEN** compilation succeeds and the member's edge is planned as
  switch-port membership

### Requirement: Fabric membership is bounded at compile
A hardware fabric SHALL refuse at compile when its member count drives
`max_fdbs` beyond its field envelope (0..=255), with a typed fabric refusal
(the MacTableOverflow shape) — never reach dispatch as a construction
error. The bound SHALL hold identically in the model
(`dpswDerivationLawful`) and the Rust refusal surface (ADR-0002).

#### Scenario: A 256-member fabric refuses typed
- **WHEN** a fabric intent declares 256 or more member ports
- **THEN** compilation yields the typed overflow refusal naming the
  fabric, and no `Attributes::Dpsw` is emitted

### Requirement: The bindability provenance anchor cites banked board evidence
The derivation's bindability provenance anchor SHALL cite the banked
board evidence — the V-DPSW-1 positive face and the V-DPSW-4 flooding
refusal face, with the remaining refusal faces named as
kernel-source-read — instead of "read-not-verified". The anchor stays
single-line data (suite ids are data; no law or decision identifiers),
and its Rust and Quint twins move in lockstep.

#### Scenario: The anchor names the suites
- **WHEN** a switched-domain dry-run renders its provenance
- **THEN** the bindability rule's anchor names V-DPSW-1 and V-DPSW-4
  and no anchor in the tree reads "read-not-verified"

### Requirement: The shared-uplink construct joins the accepted vocabulary

The intent vocabulary SHALL gain the shared-uplink construct (ADR-0013
amendment): one dpmac uplink feeding N consumer dpnis through a demux.
The construct SHALL expose exactly two knobs — the steering owner and
the consumer list (with the uplink port reference); every other
`dpdmux_cfg` value is derived with rule provenance. VEB (`BRIDGE_EN`)
SHALL be pinned; VEPA is out of scope with a named revisit trigger (a
consumer that drives it).

#### Scenario: A minimal shared-uplink intent compiles

- **WHEN** an intent declares a shared-uplink with a steering owner, an
  uplink port, and two consumers
- **THEN** compilation yields one dpdmux with `num_ifs` = consumer
  count, uplink at interface 0, `default_if` 0, `manip` NONE, method
  from the steering-owner matrix, `BRIDGE_EN` set, `custom_key_size`
  never sent, `max_*` left to MC defaults — each value carrying its
  provenance rule

#### Scenario: Dry-run names the provenance per derived value

- **WHEN** dry-run renders the shared-uplink derivation
- **THEN** every derived cfg value names the rule that produced it, the
  corpus-anchored sizing visible to the operator

### Requirement: An inoperable steering pairing is unrepresentable

An inoperable steering pairing SHALL have no spelling. The steering
owner is a tenant whose dataplane picks the matrix row, so the derived
method SHALL always lie in the owner's column (DPDMUX-I1), held by
directed tests on both twins; no vocabulary shape SHALL state a method
(a `method` key is refused by name at the schema boundary,
topology-config delta), and restool SHALL have no spelling as a
steering owner (DPDMUX-I2). A DPDK-steered shared-uplink SHALL compile
(the matrix is full) but its convergence face is typed unwitnessed
until the consumer-rig machinery lands (#10/#13).

#### Scenario: The restool-only owner is unrepresentable

- **WHEN** a config names a steering owner that is neither a declared
  tenant nor the reserved kernel
- **THEN** parse refuses before compilation with a typed error naming
  the field and the accepted values in operator terms (rendered text
  cites no ADR/spec ids), and an intent built in code with an
  unresolved owner is refused at compile — a demux nobody can operate
  is never created

#### Scenario: Every derivable pairing is operable

- **WHEN** a shared-uplink is compiled for any representable steering
  owner
- **THEN** the derived method lies in that owner's matrix column
  (DPDMUX-I1), proven by directed tests on both twins — the matrix
  refusal needs no runtime face because its negative is unspellable

### Requirement: The consumer count is bounded at the field envelope

The compiler SHALL refuse, with a typed error, a shared-uplink whose
consumer count exceeds the `num_ifs` field envelope (a 16-bit MC
field: at most 65535 interfaces) — the bound is the hardware field's,
not a picked cap. The refusal message SHALL state the envelope in
operator terms.

#### Scenario: An over-envelope fabric refuses at compile, not dispatch

- **WHEN** an intent declares more consumers than the field envelope
  admits
- **THEN** compilation yields the typed refusal naming the count and
  the envelope — the shape never reaches the shim as a dispatch error
  (the dpsw member-count review precedent)

### Requirement: Companion placement follows the family law, not the recipe

The derivation SHALL place the shared-uplink's companion dpmcp in the
dpdmux's own container. The `ls-addmux` behavior of creating the dpmcp
in the root container when targeting a child is a recorded defect
(DPDMUX-I6), never a rule.

#### Scenario: A child-container shared-uplink keeps its companion local

- **WHEN** a shared-uplink is compiled into a child container
- **THEN** the derived companion dpmcp belongs to that child container,
  not the root

### Requirement: The downlink dpni MAC rule is scoped away from inherit

A consumer dpni whose port faces a demux downlink SHALL NOT derive the
inherit-from-dpmac MAC default: inheritance is defined only on the
direct dpni↔dpmac edge (DPMAC-I2 scope, ADR-0001 C2). For a downlink
dpni, an absent intent MAC SHALL mean the MC-assigned address is
accepted as-is (observation, never drift). The vocabulary SHALL carry
no MAC slot for a downlink dpni — the inherit relation cannot be
mis-stated because nothing can state it; a downlink MAC override is
out of vocabulary until a consumer drives it (the design D6
unwitnessable-knob law, the VEPA precedent's revisit trigger).

#### Scenario: An absent downlink MAC plans no mutation

- **WHEN** a downlink dpni's intent declares no MAC and observation
  reads an MC-assigned address
- **THEN** no MAC mutation is planned and the judgment is not
  `Mismatched` — the inherit relation is simply not stated for the edge

#### Scenario: A downlink MAC override has no spelling

- **WHEN** a config attempts to state a MAC for a downlink dpni
- **THEN** no schema position accepts it: consumer entries are tenant
  names, and an unknown key on the shared-uplink stanza is refused by
  name at the schema boundary (topology-config delta)

### Requirement: Co-located same-construct carriers are refused at compile

Compilation SHALL refuse, by name, any intent that places dpni rows of one
construct for two or more tenants in a single container — restricted tenants
sharing a holder, or root-pooled tenants, carrying the same fabric membership,
attach, downlink, or link construct. The grouping counts a software fabric's
forwarder-owned wire rows, so a member co-located with its own forwarder
refuses, and a link whose two ends resolve to one container refuses: the
board cannot carry which co-located tenant owns which row (container, label,
and peer all coincide), so the shape is unrepresentable rather than matched
by guess. The refusal SHALL name the construct and the co-located tenants.
A single tenant whose construct lawfully owns several rows in its own
container — a software-fabric forwarder's per-member wire rows — is not a
collision and SHALL compile; the collision policy for those rows belongs to
the resolution ladder (design D5), not the compiler.

#### Scenario: Two restricted tenants attaching one fabric from one container refuse

- **WHEN** two tenants resolve to one container and both declare membership of
  the same hardware fabric
- **THEN** compilation refuses with a typed error naming the fabric and both
  tenants, before any plan exists

#### Scenario: A link between a holder and its restricted drawer refuses

- **WHEN** a link's two ends are a public holder and a tenant restricted into
  that holder's container
- **THEN** compilation refuses with a typed error naming the link and both
  tenants (the single-tenant self-link is already refused as `LinkSelfLoop`,
  so no lawful both-ends-one-container link exists)

#### Scenario: A member co-located with its own forwarder refuses

- **WHEN** a software-fabric member is restricted into the forwarder's
  container, so the forwarder's wire-owner row and the member's row share one
  container under one label
- **THEN** compilation refuses with a typed error naming the fabric and both
  tenants

#### Scenario: The forwarder's own multiplicity still compiles

- **WHEN** a software fabric gives its forwarder one wire-owner row per member
  in the forwarder's container
- **THEN** compilation succeeds and the rows carry the bare construct name as
  label, unmodified
