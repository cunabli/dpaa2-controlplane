# mc-backend Specification

## Purpose
Define the southbound `McControl`/`KernelControl` ports and the phase-1 `restool`
shim that observes and actuates fsl-mc objects behind them, so the core stays free
of any transport.
## Requirements
### Requirement: Southbound is split into MC control and kernel control ports
The system SHALL define two southbound ports as traits in `dpaa2-api`:
`McControl` for fsl-mc object operations (observe, create, connect, set MAC,
disconnect, destroy) and `KernelControl` for kernel-side concerns (driver bind and
observing netdev appearance). The reconciler core SHALL depend only on these traits,
not on any concrete implementation.

#### Scenario: Core depends only on traits
- **WHEN** the reconciler is compiled
- **THEN** it references `McControl`/`KernelControl` and no `restool` or ioctl types

### Requirement: restool shim implements McControl
The `dpaa2-mc` crate SHALL provide a `restool`-backed implementation of `McControl`
that shells out to the `restool` binary and parses its output. This implementation
SHALL introduce no `unsafe` code and SHALL keep the workspace `unsafe_code = forbid`
lint intact. The shim SHALL report container observations raw — resident rows, plug
bits, labels — and SHALL NOT decide lifecycle state or resident origin: state
classification is the core's (`ContainerState::classify`, beside the existing
`VfioBind::classify` precedent), and an unobservable resident origin is reported as
absent (`Option<ResidentKind>`), never guessed (review M2: PASS3-F1/F2).

#### Scenario: Observe reflects real MC state
- **WHEN** `observe` is called against a live MC
- **THEN** it returns the current objects and connection edges as an
  `ObservedTopology`, sourced from `restool`

#### Scenario: No unsafe in phase 1
- **WHEN** `dpaa2-mc` is built
- **THEN** it compiles under `unsafe_code = "forbid"`

#### Scenario: Origin is not invented for an undeclared container
- **WHEN** the shim observes a resident whose create-vs-assign origin restool cannot show
- **THEN** the observation carries no origin claim and the core predicts the eviction post-state conservatively

### Requirement: MC operations are expressed at MC-command granularity
The `McControl` trait SHALL expose object operations at MC-command granularity
(connect one edge, set one MAC, disconnect, destroy) so that a future ioctl
implementation maps one-to-one onto MC firmware commands behind the same trait.
Creating a DPNI is the one coarse exception discovered on the board: `dpaa2-eth`
*allocates* a DPBP, a DPMCP, and one DPCON per queue from a container pool that must
already exist, so `create_dpni` SHALL provision those private dependencies (and top
up the per-core DPIO pool), mirroring `ls-addni`, rather than leave a bare DPNI that
fails at probe.

#### Scenario: Connect is a single-edge operation
- **WHEN** the executor connects a DPNI to a DPMAC
- **THEN** it issues one `McControl` connect call for that single edge

#### Scenario: Creating a DPNI provisions its private dependencies
- **WHEN** `create_dpni` runs against a container missing the driver's pool objects
- **THEN** it provisions a DPBP, a DPMCP, and one DPCON per queue and tops up the
  per-core DPIO pool before the DPNI is plugged

### Requirement: Binding and netdev observation live in KernelControl
`KernelControl` SHALL perform driver binding via the kernel's sysfs bind interface
where required, and SHALL observe netdev appearance for a given DPNI. Where a
connected DPMAC is fixed-link and `dpaa2-eth` does not bind, `KernelControl` SHALL
report that no netdev exists rather than fail.

#### Scenario: Fixed-link port reports no netdev
- **WHEN** a DPNI is connected to a fixed-link DPMAC that `dpaa2-eth` does not bind
- **THEN** `KernelControl` reports the absence of a netdev without erroring

### Requirement: The restool shim exposes the dprc verb surface
`McControl` SHALL expose the dprc verbs the reconciler plans — create, destroy,
assign (child placement and plugged state), unassign, set-label, set-locked —
at MC-command granularity, surfacing MC status codes distinctly (0x4/0x6/0x8
refusal shapes preserved) and surfacing restool's own client-side refusals
(e.g. the plugged-move guard) as typed errors, never as scraped text. Every
`McControl` verb SHALL return through the single classifying error exit (typed
MC status / client-guard discrimination); raw `Runner::run` is transport only.
A runner outcome with no exit code (signal death) is a backend error, never a
client-guard refusal (review M10: PASS3-F7/F8).

#### Scenario: Create returns the created identity
- **WHEN** the shim creates a child DPRC under a parent
- **THEN** the result carries the child's id for re-observation, and the new child reads back unplugged (board-verified default)

#### Scenario: Client-side refusal is typed
- **WHEN** restool refuses a plugged-object move before issuing any MC command
- **THEN** the shim returns a typed refusal distinguishable from an MC status refusal

#### Scenario: A killed restool is not a refusal
- **WHEN** a verb's restool process dies to a signal
- **THEN** the error is `Backend`, and no drift report attributes a client guard

### Requirement: KernelControl actuates VFIO binding for child DPRCs
`KernelControl` SHALL observe and actuate the vfio-fsl-mc binding path for a
child DPRC — `driver_override` write, bind, unbind — and SHALL expose the
observed propagation of the override to subsequently-added children of a bound
container. Restool-unreachable portal faces (child-portal unlock, the
OBJ_CREATE_ALLOWED gate) are explicitly out of scope, deferred to tile #10.
The `pool-objects` (#6) DPL-defined-child window closed NOT FIRED (bead
dpaa2-controlplane-960.13, 2026-09-27), so DPRC-I8 batch ordering rides bead
dpaa2-controlplane-5y7 on the raw command path (`mc-portal-backend`, #10).

#### Scenario: Bind a scratch child to VFIO
- **WHEN** KernelControl sets `driver_override` to vfio-fsl-mc on a plugged scratch child and binds it
- **THEN** the container is observed bound to vfio-fsl-mc and its IOMMU group exists

#### Scenario: Unbind restores the unbound state
- **WHEN** KernelControl unbinds the scratch child and clears the override
- **THEN** the container is observed unbound and eligible for fsl_mc_dprc again

### Requirement: Every restool exit on the create chain is classified through the typed funnel
The restool shim SHALL route `stamp_label` and `read_inventory` through
`run_verb` so their refusals carry the typed McStatus/RestoolGuard
classification instead of an untyped backend error; no shim verb SHALL
call the raw `Runner::run` directly. The dpni observation mapping SHALL
capture `wriop_version` from the read-back (the board emits it and the
tile #10 num_queues-ceiling question anchors on it). (Review synthesis
rows 7-8.)

#### Scenario: A set-label refusal on the create chain is attributable
- **WHEN** the MC refuses the `dprc set-label` step of a dpni create
- **THEN** the rollback fires on a typed classification naming the
  refusing verb and status, not on an untyped backend error

#### Scenario: The read-back keeps the WRIOP revision
- **WHEN** the shim maps a `dpni info` read-back
- **THEN** `wriop_version` is captured on the raw attribute struct as an
  informational field, outside the pure core's equality

### Requirement: dpni observation maps the read-back asymmetries
The shim's dpni observation SHALL map `dpni_attr`'s asymmetric read-back
into the domain observation type: the split `num_rx_tcs`/`num_tx_tcs`,
the added `qos_key_size`/`fs_key_size`/`wriop_version`, and the omission
of `dist_key_size` (write-only; never synthesized).

#### Scenario: Observation never invents dist_key_size
- **WHEN** a dpni is observed
- **THEN** the observation carries no `dist_key_size` value, and the
  read-back fields map to their domain names

### Requirement: McControl observes a single container by id
`McControl` SHALL provide `observe_container(id)` beside the enumerate
verb, returning the same observation shape for exactly that container,
so per-candidate re-observation does not rescan every root child. The
disposition SHALL cite the OI-3 dpmcp-budget measurement outcome (bead
am0.2): if per-ensure spawns draw the never-returned budget, the seam is
recorded as a leak fix.

#### Scenario: Single-container observation
- **WHEN** the reconciler calls `observe_container(id)` for one child
- **THEN** the shim spawns commands scoped to that container only and
  returns its observation

### Requirement: The restool shim drives the four pool families
The `dpaa2-mc` restool shim SHALL grow create and destroy verbs for
dpmcp, dpbp, dpcon, and dpio, resolving the disposition's count deltas
to concrete object ids: creates carry the family's cfg (dpcon/dpio
priorities, dpio channel mode) computed from the typed block, destroys
target the free individual the adapter selected — reclaim inside a
child container, or a never-plugged undeclared root object under
prune; plugged root capacity is never a destroy target (ADR-0020) —
and read-back is the only observation (exit status never is).
Order-sensitive sequencing that the typed surface does not carry (the
dpio→dpmcp probe draw) SHALL live procedurally in the adapter, per the
dpni set-MAC-before-plug precedent.

#### Scenario: A grow delta becomes N creates
- **WHEN** the reconciler dispatches a deficit of 2 dpcon in a
  container
- **THEN** the shim issues two dpcon creates in that container and the
  post-dispatch census reads back the new count

#### Scenario: A destroy targets only the adapter-selected free object
- **WHEN** the reconciler dispatches a surplus destroy for dpbp in a
  child container
- **THEN** the shim destroys exactly one free dpbp id and re-observes
  the census

### Requirement: The kernel root-bind face brings a dpni alive
The adapter SHALL drive the dpaa2-eth bind of a root-container dpni
whose pool companions are in place, and observe the outcome through
read-back (bus binding state, interface presence): probe success is
judged per-target, never inferred from the bind write alone (DPIO-I5).
A probe deferral for want of companions (-EPROBE_DEFER, the C1 silent
exhaustion class) SHALL map to a typed observation, not an error
swallow.

#### Scenario: Bind with satisfied draw produces a live interface
- **WHEN** a root dpni with its derived companions present is bound to
  dpaa2-eth
- **THEN** the observation reports the binding and the kernel network
  interface exists

#### Scenario: Bind with dry pool is observed as deferral
- **WHEN** a root dpni is bound while a companion family's free pool
  cannot satisfy the draw
- **THEN** the adapter observes and reports the deferred probe with
  the missing family, and no object is destroyed or created in
  response

### Requirement: Child-container population serves the VFIO handoff
The adapter SHALL populate a child dprc with a dpni and its derived
pool companions and drive the child's VFIO binding through the
typestates dprc-encapsulation delivered, so the container is
consumable by a userspace dataplane; the population SHALL be
observable as a census of the child matching the derived counts.

#### Scenario: A populated child binds to VFIO
- **WHEN** the reconciler converges an intent declaring a userspace
  tenant's container
- **THEN** the child dprc holds the dpni and the regime-derived
  companion counts and is bound to vfio-fsl-mc, read back from the bus

### Requirement: The restool shim reads the dpmac observation surface

The shim SHALL read dpmac attributes, the MAC address, and counters
through `restool dpmac info` (one spawn per dpmac), parsing against the
firmware-version-indexed vocabulary: exactly the rows the pinned
firmware answers are expected, a deviating row count is a typed
observation (firmware-version signal), and restool's silent counter
skips are never read as zeros (DPMAC-I7). A dead shim spawn — restool's
`assert(false)` on out-of-enum values is a recorded hazard — SHALL
surface as a typed observation failure, never as inherited state. The
shim SHALL NOT drive `set_protocol`, `set_params`, MDIO, or any dpmac
link command: `DPMAC_GET_LINK_CFG` and `DPMAC_SET_LINK_STATE` are
outside the `/dev/dprc.N` whitelist and remain `mc-portal-backend`
(#10) scope.

#### Scenario: The 10.39 counter read round-trips typed

- **WHEN** the shim reads counters on a port under MC 10.39.0
- **THEN** the 28 vocabulary counters return `Known` values, requests
  outside the vocabulary return `NotInVocabulary`, and a row count
  other than 28 is reported as a version-signal observation, not a
  parse error

### Requirement: KernelControl observes link carrier through one sysfs primitive

`dpaa2-hal` SHALL provide one policy-free carrier read resolved per
arbitration state: a KernelOwned port reads its peer dpni's netdev
carrier; Offered and RemoteOwned ports read the standalone driver's
`macN` netdev carrier. A port with neither netdev SHALL read
`NoObservable` — the diagnosis of a driverless port, not an error. The
`macN` route's availability (`CONFIG_FSL_DPAA2_MAC_NETDEVS`) SHALL be
treated as a reference-pair property (ADR-0008 class): asserted where
suites depend on it, degrading to `NoObservable` elsewhere. The
MC-propagated link view (`dpni_get_link_state`) is a distinct signal
deliberately not read by the product in this change; the deferral and
its trigger ride the #10 anchor.

#### Scenario: Carrier resolves per owner

- **WHEN** the carrier primitive reads a KernelOwned port, a
  RemoteOwned port, and a driverless port
- **THEN** it returns the dpni netdev's carrier, the macN carrier, and
  `NoObservable` respectively, with no restool spawn involved

### Requirement: The counter readout carries its verbatim row names
The dpmac counter readout SHALL carry the verbatim restool row name beside
each value instead of dropping the names at the shim: the names are
observed data riding `CounterReadout::Vocabulary`, not a second vocabulary
table. The D4 split is unchanged — the adapter's 28-row verbatim vocabulary
remains the only observable and the model keeps its representative slice —
but no consumer may re-pair values against any other name source (review
synthesis MERGED-2; the row count stays the typed version signal).

#### Scenario: Names survive the shim
- **WHEN** `observe_dpmac` reads the 28-row counter block on MC 10.39
- **THEN** the returned readout pairs each value with the verbatim restool row name it was read under

#### Scenario: The deviation signal is unchanged
- **WHEN** the row count deviates from the firmware vocabulary
- **THEN** the readout still types the deviation as the version signal, names included for the rows that were read

### Requirement: The dpmac info text has one raw scanner
The `dpmac info` rendered text SHALL be scanned by one raw parser from
which the offer/observation/info projections derive, with one token→enum
table per spelling oracle (the `OPTION_BITS` precedent). Three parallel
scanners of the same text are retired (review synthesis MERGED-6a; the
model↔Rust lockstep protection of ADR-0014 does not extend to intra-adapter
copies).

#### Scenario: One spelling oracle
- **WHEN** restool renders a link-type or eth-if token
- **THEN** exactly one table in the adapter maps it, and every projection consumes that mapping

### Requirement: The shim creates and destroys dpsecis over restool

`dpaa2-mc` SHALL dispatch dpseci create with `--num-queues`,
`--priorities` (comma-separated, length equal to the count — restool
refuses a mismatch), the computed options mask from the typed set, and
the target container; destroy SHALL ride the existing creator-bound
path. The `info` parse type for dpseci SHALL carry queue counts and
per-queue tx priorities and SHALL have no options field at all — the
wrong convergence observable does not typecheck (DPSECI-I3). restool's
child-container destroy result is unreliable (the error is overwritten
by `dprc_close`), so destroy verification SHALL be presence read-back,
never exit status alone.

#### Scenario: A planned dpseci renders the mandatory pair

- **WHEN** the shim creates a planned dpseci with 3 queues
- **THEN** the spawned command carries `--num-queues=3`
  `--priorities=2,2,2` `--options=0x20` and the container flag, and
  the result is re-observed, not trusted

### Requirement: The MC-ioctl read primitive is whitelist-read-only by construction

`dpaa2-hal` SHALL gain the `/dev/dprc.N` MC-command primitive as a
typed, policy-free module whose command vocabulary is a closed sum over
exactly OPEN, GET_ATTR, GET_API_VERSION, DPSECI_GET_TX_QUEUE, and
CLOSE — a write command id is unrepresentable. The primitive encodes
the portal command, performs the ioctl (the workspace's single unsafe
confinement, layouts asserted against the pinned kernel and restool
sources), and types three outcomes: a decoded response, an MC status
refusal, and a transport refusal (permission, missing node). All
policy — retry, tolerance, error mapping — SHALL stay in `dpaa2-mc`
(ADR-0018). `mc-portal-backend` (#10) owns all growth of the command
vocabulary.

#### Scenario: The options mask becomes observable

- **WHEN** `dpaa2-mc` reads a dpseci through the primitive
- **THEN** the typed attributes carry the options mask parsed through
  the closed vocabulary (an unknown bit lands as an attributed escape)
  and the API version, neither of which restool's print exposes

#### Scenario: The read path refuses gracefully

- **WHEN** the device node is absent or access is denied
- **THEN** the primitive returns the typed transport refusal and no
  caller can mistake it for an observed attribute value

### Requirement: An unknown firmware option bit is attributed, never merged and never erased

The observe-side dpseci options decode SHALL carry an unnamed firmware
bit through as a raw escape that preserves the bit's identity, alongside
every named option it decodes. The decode MUST NOT collapse the mask to
an undifferentiated unknown, and MUST NOT merge an unnamed bit into any
named option (design D4 of the dpseci-typestate archive; review synthesis
S1 arm (i)). The escape is display-face information only: the census
projection and the family judgment signature are unchanged by its
presence.

#### Scenario: A readback with an unnamed bit keeps its identity

- **WHEN** a raw GET_ATTR readback carries a named option plus one bit no
  vocabulary name covers
- **THEN** the decoded mask holds the named option and a raw escape
  identifying that bit, and the census projection for the object is the
  same as before this change

### Requirement: McControl actuates dpni↔dpni connect, disconnect, and observe, ancestor-explicit
`McControl` SHALL actuate the dpni↔dpni edge — connect, disconnect, and
observe — with the issuing container named explicitly: the connect and
disconnect SHALL be issued at a common ancestor of both endpoints (the
root constant today, `CONNECT_ANCESTOR`), rendering the cross-container
form `connect_in(ancestor, dpni, peer)` (design D2/D6). A child-issued
connect the MC refuses `No privilege (0x4)` without
`TOPOLOGY_CHANGES_ALLOWED` (V-DPCI-1) SHALL surface as a typed refusal,
not an untyped backend error.

#### Scenario: A cross-container connect names the ancestor
- **WHEN** the executor connects two dpnis resident in different child
  containers
- **THEN** it issues one `McControl` connect scoped to their common
  ancestor, not to either child

#### Scenario: Child-issued connect without the gate is a typed refusal
- **WHEN** a connect is attempted from a child container lacking
  `TOPOLOGY_CHANGES_ALLOWED`
- **THEN** the shim returns the typed `No privilege (0x4)` refusal,
  distinguishable from a backend error and from an MC pair-legality
  refusal

### Requirement: The connection verbs are named one-to-one with whitelisted MC commands and return typed values
The `McControl` connection verbs SHALL be named one-to-one with the
whitelisted MC commands they carry — `DPRC_GET_CONNECTION`,
`DPRC_CONNECT`/`DPRC_DISCONNECT`, and `DPNI_GET_LINK_STATE` — and SHALL
return typed values (`ObjectRef`, a `LinkState` type), never scraped
restool text through the trait (design D6). restool-text parsing SHALL
stay an implementation detail behind the trait so the `mc-portal-backend`
(#10) portal implementation drops in under the differential gate. This
change SHALL add no portal read-slice: the `/dev/dprc.N` read vocabulary
is unchanged and #10 owns every addition (ADR-0021).

#### Scenario: Observe returns a typed link state
- **WHEN** the shim observes a dpni↔dpni connection
- **THEN** it returns the typed `LinkState`/`ObjectRef` result, and no
  restool text crosses the trait boundary

#### Scenario: Each verb maps to one whitelisted MC command
- **WHEN** the connection verbs are inspected against the MC command set
- **THEN** each names exactly one of `DPRC_GET_CONNECTION`,
  `DPRC_CONNECT`/`DPRC_DISCONNECT`, `DPNI_GET_LINK_STATE`, so a future
  ioctl backend maps one-to-one behind the same trait

### Requirement: Child populate resolves link peers and issues the connect
The child-population adapter's peer resolution SHALL be generalized
beyond port-edges: a child-resident dpni carrying a dpni↔dpni link edge
SHALL resolve its peer (`planned_peer` no longer resolves port-edges
only) and the connect SHALL be issued at the common ancestor (design
D2). A link edge that previously resolved, dry-ran, and stayed
`plan_only` SHALL now drive an actual `dprc connect`.

#### Scenario: A child-resident link peer resolves and connects
- **WHEN** the reconciler populates a child container holding a dpni with
  a declared link edge
- **THEN** the adapter resolves the edge's peer and issues the connect at
  the ancestor, rather than leaving the edge plan-only

### Requirement: A post-bind drift refusal is plumbed as a typed DeferredVisibility obligation
The adapter SHALL plumb a create into an already-bound container that the
MC accepts but leaves kernel-invisible — the `DriftRefused` outcome — into
the typed `DeferredVisibility` obligation the core carries (design D5),
judged by re-observation after a scan. The outcome SHALL NOT be swallowed
nor reported as an untyped backend error.

#### Scenario: An accepted-but-invisible create yields the typed obligation
- **WHEN** a post-bind create is accepted by the MC yet reads back
  kernel-invisible
- **THEN** the adapter surfaces the typed `DeferredVisibility` obligation,
  and convergence is judged by re-observation, never by the create's
  acceptance


### Requirement: The restool shim drives the dpsw verb set verbatim

The shim SHALL drive the three dpsw restool verbs the plan needs —
create, destroy, info — rendering the compiled create block verbatim,
never re-deriving an option or a size (the `create_dpni` contract
extended to the family). The taildrop `update` verb SHALL NOT be driven
(no intent knob, no in-corpus caller; taildrop is read-only in
observation). Each driven verb SHALL stay inside the `/dev/dprc.N`
whitelist (ADR-0004 §7/§8); no runtime switchdev verb is driven. A dead
or aborting spawn (restool's `assert` path on out-of-enum values) SHALL
surface as a typed observation failure, never as inherited partial
state.

#### Scenario: The create renders the compiled block exactly

- **WHEN** a plan dispatches a dpsw create
- **THEN** the rendered options, counts, and modes equal the compiled
  block field-for-field, and the object is labeled at create (ADR-0010
  §4, ADR-0015)

#### Scenario: The verbs resolve inside the whitelist

- **WHEN** the ioctl-policy test resolves the verbs this family drives
- **THEN** every emitted command id matches an accepted whitelist entry
  in the descriptor IR's exported whitelist (ADR-0026; the
  `mc-ioctl-policy.md` tables are that IR's rendering)

### Requirement: The shim reads the dpsw observation surface typed

The shim SHALL parse `dpsw info` into the typed observation: decoded
attributes and options (unknown bits as attributed raw escapes,
display-only), the per-interface block (endpoint, link, taildrop, max
frame length, counters) with each absent line an honest unknown — a
port whose `connection:` line is missing is `Unobservable`, a blanked
option list is a typed decode escape, and a mid-list counter truncation
never reads as zeros (the DPMAC-I7 absence-≠-zero law extended to the
family).

#### Scenario: A truncated counter list stays honest

- **WHEN** `info` output truncates mid-counter-list
- **THEN** the parsed observation carries the read rows and types the
  rest unread; no zero is invented

### Requirement: The shim binds a kernel-driven child container explicitly

The shim SHALL NOT rely on the fsl-mc bus to bind a runtime-created child
dprc on its own, because it never does. A runtime-created child dprc reads
back unplugged, and the bus match skips unplugged objects (only the root
dprc is exempt), so a bare `bind` write ALWAYS returns `ENODEV` — the match
refusing, not a probe racing. The shipped path therefore writes
`driver_override = fsl_mc_dprc` on the container first, bypassing the
plugged check, then writes the container name to that driver's bind file,
level-triggered (finding 54, `docs/upstream/fsl-mc-no-autobind-child-dprc.md`;
bead `dpaa2-controlplane-dbf.19`; `crates/dpaa2-mc/src/kernel.rs`
`dprc_kernel_bind`). A freshly created child that has not yet registered
reads `ENOENT` or `ENODEV` before the asynchronous post-sync scan reaches
it; that race alone SHALL be treated as a deferral re-kicked the next pass,
never as a terminal error.

#### Scenario: A sync-added child container binds on a later pass

- **WHEN** a pass observes a kernel-driven child dprc present on the bus
  but unbound
- **THEN** the shim writes `driver_override = fsl_mc_dprc`, then the
  container name to the `fsl_mc_dprc` bind file, and an `ENODEV`/`ENOENT`
  from a freshly created child that races the post-sync scan is reported as
  pending and re-kicked, not failed

### Requirement: The disconnect verb issues no post-mutation bus sync

The restool shim's dprc disconnect verb SHALL NOT issue a post-mutation
bus sync. A sync after a disconnect points the kernel at a transiently
endpoint-free wired port, inviting the standalone `fsl_dpaa2_mac` driver
to attach and then be torn down under an armed phylink timer — the
teardown crash family of finding 49
(`docs/upstream/phylink-dpni-churn-crash.md`). The next mutating verb's
sync SHALL carry the disconnected state instead.

#### Scenario: A disconnect leaves the bus un-synced

- **WHEN** the shim drives a dprc disconnect that severs a dpni–dpmac
  edge
- **THEN** no bus sync is issued by the disconnect verb, and the kernel
  is never pointed at the endpoint-free wired port until a later mutating
  verb's sync

### Requirement: The shim drives the three dpdmux verbs with typed observation faces

`dpaa2-mc` SHALL drive `dpdmux create`, `dpdmux destroy`, and
`dpdmux info` through the restool shim, parsing `info` into a typed
observation: id, plugged state, decoded options, method, num_ifs,
default_if, and the per-interface endpoint block. Version-gated fields
(`max_dmat_entries`/`max_mc_groups`/`max_vlan_ids`, `custom_key_size`)
SHALL parse as typed honest-unknowns when the negotiated command version
omits them — never as zero or as free. The create SHALL never send
`custom_key_size` (the API-6.11 V5 gate that kills `ls-addmux`,
DPDMUX-I6).

#### Scenario: A version-gated field is honest, not zero

- **WHEN** `info` output lacks the V3+/V4+ fields on the pinned MC
- **THEN** the observation carries typed absence for those fields, and
  no census or plan judgment reads them as a value

#### Scenario: The create payload stays inside the pinned surface

- **WHEN** the shim renders a dpdmux create for any compiled intent
- **THEN** the argv carries no `--custom-key-size` and no option
  outside the baseline verb table

### Requirement: The shim never drives restool's abort paths

The shim SHALL NOT issue an `info` against a dpdmux whose method or
manip restool cannot decode (`S_VLAN` method, unknown manip — release
`assert(false)` SIGABRT paths): the compiler never creates such shapes,
and a foreign object observed with an undecodable face SHALL be
represented as a typed unknown from the parse side, not probed to a
crash.

#### Scenario: A foreign undecodable demux does not kill the run

- **WHEN** discovery encounters a foreign dpdmux whose options mask
  carries unknown bits
- **THEN** the observation is a typed raw escape (the dpseci-hardening
  per-bit convention) and the run continues — no retry hammers the
  refusing decode

### Requirement: The child-container destroy gap converges by read-back

The shim SHALL treat `dpdmux destroy` exit status as untrusted in child
containers (the destroy error is overwritten by the dprc_close result,
DPDMUX-I7): success is judged only by the object's absence on
re-observation, following the standing exit-code-truth-gap policy.

#### Scenario: A lying exit 0 does not converge

- **WHEN** a child-container destroy exits 0 while the object survives
- **THEN** the pass judges the destroy failed from the read-back and
  reports the typed failure — convergence is never claimed from the
  exit code

### Requirement: A portal-backed McControl stands beside the restool shim
`dpaa2-mc` SHALL provide a second `McControl` implementation carried by
the MC-portal transport, behind the unchanged trait (ADR-0004 §3 — the
trait does not change shape for the migration). The restool shim remains
the reference oracle; neither implementation is compiled out.

#### Scenario: Both backends satisfy the same contract
- **WHEN** the shared `McControl` contract tests run against the restool
  shim and the portal backend
- **THEN** both pass the same suite with no per-backend test forks

### Requirement: Dispatch is keyed by the verb's owning family
Mixed-backend dispatch SHALL key on the command mnemonic's family prefix
(the verb owner), never on the target object: a connect of a dpni to a
dpmac is a DPRC verb and rides the dprc family's backend.

#### Scenario: A cross-family wire rides the verb owner's backend
- **WHEN** dpni is migrated to the portal, dprc is not, and a plan wires a
  dpni to a dpmac
- **THEN** the dpni-prefixed verbs ride the portal and the connect (a
  DPRC verb) rides restool

### Requirement: The migration ledger is an IR resident, checked, and drives the default
The family×verb×backend migration ledger SHALL live as an IR resident
under `data/` (ADR-0026): one row per catalogued adapter and harness
verb, keyed `family.verb`, carrying the pinned command version,
authored backend, and gate-evidence ids, compiled into the per-family
dispatch default. The backend field SHALL mean "which transport
carries it, or proof none can" — beside `restool` and `portal` it
admits the terminal `unreachable`. A `cargo test` SHALL re-derive
every row from the compiled sums, never trusting the data file.

#### Scenario: A premature flip fails the build
- **WHEN** a ledger row is flipped to portal without linked gate evidence
- **THEN** the ledger check fails `cargo test`

#### Scenario: Observation verbs cannot be undercounted
- **WHEN** a family migrates while one of its read verbs used by the
  census or status face has no portal encoder
- **THEN** the generated ledger shows that verb as a red row and the check
  fails

#### Scenario: An unreachable ruling needs structural proof
- **WHEN** a ledger row is set to `unreachable` without evidence ids
  naming the invariant and the witnessed refusal that prove the token
  unmintable on this silicon
- **THEN** the ledger check fails `cargo test` — the evidence is
  structural proof, never a fabricated capture

#### Scenario: The ruling stays in the silicon export
- **WHEN** the platform-neutral verb catalogue is read
- **THEN** no catalogue row carries `unreachable` — the disposition
  lives only in the lx2160a export, where the silicon proof holds

### Requirement: One global incident lever forces restool
The backend selection SHALL accept exactly one runtime override: a global
force-restool switch that moves every family back to the restool shim in
one invocation, overriding the ledger default. No per-family runtime
override SHALL exist.

#### Scenario: The lever wins over the ledger
- **WHEN** the force-restool override is set while the ledger defaults
  several families to the portal
- **THEN** every verb of every family is carried by restool for that run

### Requirement: Retry and tolerance policy carries to the portal path
The busy-portal bounded retry and the shim's tolerance policy SHALL apply
to the portal backend equivalently, and the bound SHALL hold in composition:
one retry policy bounds the total open attempts a command makes across every
retry layer, so the portal path makes no more attempts against a held portal
than the restool path makes within the same bound (mc-portal-backend design
D9; review finding F-F found the layers compounding to a 5x product). A
transient collision on the shared root portal is retried within the shared
bounds, exhaustion surfaces the same typed refusal the restool path surfaces,
and that refusal SHALL report the number of attempts that actually ran.

#### Scenario: A busy root portal does not abort the run
- **WHEN** the kernel holds the root portal and the ioctl returns `EBUSY`
  within the retry budget
- **THEN** the command is retried and the run proceeds once the portal
  frees, matching the restool path's observed behavior

#### Scenario: A portal that never frees costs the shared bound, not its square
- **WHEN** the portal device stays held by another opener for longer than
  the whole retry budget
- **THEN** the command gives up after at most the shared bound of open
  attempts in total, and the typed busy refusal's attempt count equals the
  attempts that were actually made

#### Scenario: Both backends exhaust identically
- **WHEN** the same held-portal condition is driven through the restool
  path and the portal path
- **THEN** both surface the same typed busy refusal after the same total
  number of attempts

### Requirement: Portal refusals equal restool's, or diverge recorded-better
The typed error produced through the portal's judgment SHALL equal the
one produced through the restool shim's parse for every row of the
authored error corpus — the errno table plus each migrated family's
policy rows — or SHALL diverge only with a recorded verdict from the closed class list: a
strictly-more-informative direction (ambiguity preserved where restool
collapses it to a guess; a refusal typed at its true seam where restool
reports a firmware error the firmware never saw; a refusal typed where
restool buries it in a success exit), or an undecidable busy/timeout
pair where every candidate is the same retryable condition and the
bounded retry is the remedy — the "equivalent error surfaces" half of
the differential gate (ADR-0004 §3/§6). A divergence outside those
classes is a gate failure, and so is a recorded divergence that replays
equal. The error corpus is authored, never captured: the kernel converts
every MC refusal to a bare errno and never copies the response frame
back, so both backends derive their typed refusal from the same errno
and each leg's mapping is a pure function over the corpus rows.

#### Scenario: Corpus rows agree across backends
- **WHEN** the authored error corpus replays through both backends'
  error mapping
- **THEN** each row's typed errors are equal, or match that row's
  recorded divergence direction, case by case

#### Scenario: A stale divergence record fails the gate
- **WHEN** a corpus row recorded as diverging replays with equal typed
  errors on both legs
- **THEN** the gate fails naming the row, so the record never outlives
  the divergence it witnesses

### Requirement: The actuation journal records the portal frames
The Recording journal SHALL extend each portal-carried actuation with the
ordered captures of its whole session — each the raw command frame, the
raw response frame, the family/verb names, and a run-scoped sequence
number — the introspection seam and the trace source for live-run
conformance. It SHALL record every attempt, refused and busy-retried
sends included, each with its sent frame and boundary outcome (D18).

#### Scenario: A journaled actuation carries its frames
- **WHEN** a plan actuates through the portal backend with recording on
- **THEN** each journal entry holds its session's captures in wire order,
  each with the sent frame, the received frame, the family/verb names,
  and a sequence number, beside the observed-values record

#### Scenario: A refused send journals its frame and errno
- **WHEN** the portal backend sends a command and the ioctl fails with no
  response frame
- **THEN** the journal holds one refused attempt with the sent frame, the
  family/verb names, a sequence number, and the errno, and no capture

#### Scenario: A busy-retried send journals every attempt
- **WHEN** a send is refused busy N times and then answered
- **THEN** the journal holds N+1 attempts of the same frame in wire order,
  N refused with the busy errno and one answered, and the answered one is
  the single capture the captures view holds

### Requirement: The portal carries each family's consumed composite surface
The portal `McControl` SHALL carry, for every family the migration ledger
can flip, each composite method the dispatch layer routes to that
family, so a flipped family's production path never meets a not-carried
refusal. The consumed surface is the dispatch routing itself, never a
hand-maintained list.

#### Scenario: A carried composite behaves as restool's does
- **WHEN** a family's carry slice lands and the shared contract suite
  runs against the portal backend
- **THEN** the family's composite methods pass the same suite as the
  restool shim with no per-backend forks

#### Scenario: A family with an uncarried composite cannot flip
- **WHEN** the ledger authors a portal row for a family and the dispatch
  layer routes a composite method to that family which the portal does
  not carry
- **THEN** a compiled check refuses the flip and names the uncarried
  method — the refusal happens offline, never as a runtime error

### Requirement: The flip precondition re-derives from the routing
The flip precondition SHALL re-derive each family's consumed surface
from the compiled dispatch routing (rule 6 — the check never trusts a
transcribed list alone); a transcription, where one exists for
readability, is held to the routing by a drift check.

#### Scenario: A routing change re-arms the precondition
- **WHEN** a new composite method is added to the dispatch layer routed
  to an already-flipped family
- **THEN** the drift check fails until the portal carries the method or
  the routing decision is revisited — silent regression of a flipped
  family is impossible

### Requirement: The not-carried surface at campaign end is exactly the ruled classes
The portal SHALL carry the complete consumed `McControl` surface once
the migration ledger shows no restool default remaining, and the
production engine SHALL converge, observe, and tear down the board
with restool absent from the filesystem — restool remains the
verify-side oracle only. A not-carried refusal from the portal SHALL
remain producible only from the two ruled surfaces: the bare
`PortalMc` intent-port methods (bead dpaa2-controlplane-t4s), and the
design-D16 operand-override refusals. The typed not-carried variant
outlives the campaign.

#### Scenario: The final flip leaves only the ruled refusal surfaces
- **WHEN** the last family's rows flip and the full-portal suite runs
- **THEN** every remaining not-carried producer in the portal is one of
  the two ruled surfaces and nothing else: the intent-port methods,
  until their composites move into core choreography, and the D16
  overrides — restool `create_args` flag strings and the non-default
  dpio create shape (built only when a campaign suite needs
  portal-side overrides; bead dpaa2-controlplane-lah.22.3, closed
  wont-do), and a wire operand the hal cannot carry: the wire
  create, connect, disconnect, and destroy refusals, which the
  portal answers typed by D16's ruling

#### Scenario: The engine runs with no restool binary
- **WHEN** the ledger shows no restool default and a converge, observe,
  and teardown cycle runs on a system with no restool binary installed
- **THEN** the cycle completes without spawning restool

### Requirement: The portal carries the tier-C verb surface
The portal `McControl` SHALL carry the catalogued verbs of the six
tier-C families — dpaiop, dpci, dpdcei, dpdmai, dprtc, dpdbg — plus
`dpmng.get_version`, each verb pinned to its catalogued command version
inside the kernel-ioctl allowlist (ADR-0004 §8 — all 36 tier-C verbs
are allowlist-accepted, so no VFIO consumer rig joins this scope). All
8 dpaiop verbs SHALL stay encoded in the typed sums even where the
ledger rules them unreachable.

#### Scenario: A flipped tier-C verb rides the portal
- **WHEN** a tier-C family's ledger rows read portal and the engine
  dispatches one of that family's verbs
- **THEN** the portal encodes the catalogued command at its pinned
  version and no restool process is spawned

#### Scenario: dpaiop reads are encoded but unroutable
- **WHEN** the ledger check re-derives rows from the compiled sums
- **THEN** all 8 dpaiop verbs have encoders — the undercounted-verbs
  check passes — while the four token-bearing reads carry the
  `unreachable` disposition instead of a portal flip

#### Scenario: The dpmng row flips on banked startup evidence
- **WHEN** the `dpmng.get_version` ledger row flips to portal
- **THEN** its gate evidence cites the banked startup
  firmware-assertion captures already carried by the portal transport,
  and no sitting is scheduled for it

### Requirement: Tier-C create shapes are typestate-correct, not bug-for-bug
Typed tier-C shapes SHALL exclude untestable or discarded knobs rather
than reproduce restool's client surface: the dpci create shape carries
no options word (DPCI-I2), the dpdmai create shape demands explicit
`num_queues` (DPDMAI-I5), dprtc and dpdbg are type-level singletons,
and an asymmetric dpci pair is refused at the type (V-DPCI-2
unknown 5). Wire bytes coincide with restool's as a corollary of the
typed vocabulary, never as a goal.

#### Scenario: The options-less dpci create matches restool's bytes
- **WHEN** the offline byte-differential replays a dpci create with
  explicit operands on both backends
- **THEN** the frames are byte-equal with no divergence exception —
  the typed shape zero-fills what restool's client left uninitialized

#### Scenario: An asymmetric dpci pair cannot be expressed
- **WHEN** a caller attempts to construct a dpci pair whose two ends
  disagree on priorities
- **THEN** the construction is refused at the type, before any wire
  activity

#### Scenario: A dpdmai create never rides the firmware default
- **WHEN** a dpdmai create shape is constructed
- **THEN** `num_queues` is an explicit operand of the shape — no
  construction path leaves it to the MC's undocumented default

### Requirement: The bus rescan is a kernel bus write
The bus rescan SHALL actuate through the kernel control port's fsl-mc
sysfs bus-write primitive, replacing the restool-routed fixed rescan
path (ruling R-3.7-2, bead dpaa2-controlplane-teb.14). No production
path SHALL spawn restool to rescan the bus.

#### Scenario: A converge rescans with restool absent
- **WHEN** a converge needs a bus rescan on a system with no restool
  binary installed
- **THEN** the rescan actuates through the sysfs bus write and the
  converge proceeds
