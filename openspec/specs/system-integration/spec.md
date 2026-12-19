# system-integration Specification

## Purpose
Define how the reconciler is triggered causally on MC readiness, ordered before
network configuration, and how stable interface names are applied via
`systemd.link`.
## Requirements
### Requirement: Reconciler is triggered causally on MC readiness
The reconciler SHALL be started by a systemd unit gated on the appearance of the MC
root container (`dprc.1`) and on a liveness probe that issues an MC command and
retries until it responds, rather than a timer or arbitrary temporal ordering. The
probe SHALL NOT depend on a `firmware_version` sysfs attribute, which is absent on
the target MC. The unit SHALL run to completion.

#### Scenario: Waits for MC readiness
- **WHEN** `dprc.1` is enumerated but not yet responsive
- **THEN** the reconciler does not begin provisioning until the readiness probe
  passes

### Requirement: Provisioning is ordered before network configuration
The provisioning unit SHALL complete before `networkd`/NetworkManager configures the
resulting interfaces, ordered before `network-pre.target`.

#### Scenario: Interfaces provisioned before network stack
- **WHEN** the system boots
- **THEN** DPNI provisioning completes before the network management stack attempts
  to configure the DPAA2 interfaces

### Requirement: Stable naming via MAC match, presentation-only udev
Stable interface names SHALL be applied by `systemd.link` files that match each
port's MAC address and set the desired name. These files SHALL be generated at
runtime from the topology into `/run/systemd/network/` (not shipped as static files
and not produced by a systemd generator). Because a port's matchable MAC lives on its
DPNI and does not exist until the DPNI is provisioned — by which point the kernel has
already named the netdev — `systemd service apply` SHALL generate the `.link` files
after convergence and SHALL apply the rename to the existing interface via a
per-interface udev retrigger; `intent apply` SHALL generate none. udev/`systemd.link`
SHALL be used only for renaming (presentation) and SHALL NOT be part of the
reconciliation trigger or fan-out.

#### Scenario: Netdev renamed by MAC match
- **WHEN** a provisioned DPNI's netdev carries the port's inherited MAC
- **THEN** it is renamed to that port's configured name via the generated
  `systemd.link` file in `/run/systemd/network/`

#### Scenario: Generated link config takes precedence
- **WHEN** a generated `10-dpaa2-<name>.link` and the stock `99-default.link` both
  exist
- **THEN** the generated file wins (first match) and applies the stable name

#### Scenario: udev does not drive reconciliation
- **WHEN** DPAA2 objects are created and emit uevents
- **THEN** no udev rule performs provisioning work in response

### Requirement: Fixed-link ports are handled without a rename stage
The system SHALL treat a fixed-link port as provisioned upon connection where the
connected DPMAC is fixed-link and `dpaa2-eth` does not create a netdev, and SHALL
NOT block or fail waiting for a netdev to rename.

#### Scenario: Fixed-link port needs no rename
- **WHEN** a fixed-link port is connected and produces no netdev
- **THEN** system integration reports it provisioned without attempting a rename

### Requirement: Board milestone covers lifecycle, VFIO, and end-to-end convergence
The change's board milestone SHALL comprise operator-launched suites for: the
full container lifecycle on scratch children (create, populate, plug, lock,
unlock, evict, destroy), an active VFIO bind/unbind on a scratch child
(driver_override, bind, override propagation to a subsequently-added child,
unbind, teardown), and end-to-end consumer convergence (declared intent →
`dpaa2-tools` converges the container; re-run converges to zero actions).
Suites are scratch-first and self-cleaning; use of the live VPP container is
permitted where a face requires it, is deliberate, and is recorded in the
suite's plan. Scripts assert the reference pair (MC 10.39.0 + Linux 6.6.52)
before running.

#### Scenario: End-to-end convergence diffs clean
- **WHEN** the operator runs the convergence suite with one declared consumer
- **THEN** the first run creates the container, the second run plans zero actions, and the read-back matches the derived model

#### Scenario: VFIO suite leaves no residue
- **WHEN** the VFIO suite completes (pass or fail)
- **THEN** its scratch containers and overrides are removed by the suite itself and the board object census matches the pre-suite baseline

### Requirement: The board milestone extends the V-DPNI series and amends the baseline
The change's board milestone SHALL be one operator sitting: a named
batch suite extending the V-DPNI series (option-profile creation walks,
sizing-field probes, `HAS_REPLICATION` accept/reject, unread-flag
probes, primary-MAC mutation) plus the online-MBT learning session.
Every probe outcome SHALL amend `docs/baseline/dpni.md` in the same
change — answers move items off the unknown-register list, silence is
recorded with a revisit trigger — and the restool-unreachable unknowns
SHALL be verified as deferral rows: the runtime `dpni_set_*` surface and
TX_CONFIRMATION_MODE to `mc-portal-backend` (#10) — emit v2 with an explicit
channel index, probe v1-handler retention (register #1) — `num_rx_tcs`-via-
DPL to `dpl-tape-out` (#14), table-write and traffic-dependent items to
their earliest reachable tile.

#### Scenario: Suite results close or defer every targeted unknown
- **WHEN** the board sitting completes and results are diffed
- **THEN** each targeted unknown-register item is either amended in the
  baseline with its evidence tag or carried as a named deferral row, and
  no targeted item is left unaccounted

#### Scenario: Suites leave the board clean
- **WHEN** any dpni suite finishes, pass or refuse
- **THEN** every scratch object it created is destroyed and the
  recovery baseline still verifies

### Requirement: One intent file converges the MVP setup end to end
From a single declarative intent file, the tool SHALL converge the
board to the first MVP workable setup: a kernel tenant's dpni in
dprc.1 with its regime-derived pool companions, connected to a
permitted dpmac and kernel-attached as a live network interface; and a
userspace tenant's child dprc.N populated with a dpni and its derived
companions and VFIO-bound, consumable by any userspace dataplane. The
convergence SHALL be idempotent and level-triggered with no persisted
state, and a re-run over the converged board SHALL be a no-op.
Sustained traffic is out of scope (roadmap #9); liveness means
kernel-attached and link-connected within the dpmac safety
constraints. At root scope drift heals upward only — root pool
capacity is grow-only at runtime — and teardown returns the DPL
baseline modulo the typed reboot-required residue (ADR-0020).

#### Scenario: Fresh board converges to both tenants
- **WHEN** the intent declaring one kernel tenant and one userspace
  tenant is applied to the reference baseline
- **THEN** dprc.1 gains the live kernel interface, dprc.N exists
  populated and VFIO-bound, and a second run emits an empty plan

#### Scenario: Drift heals to the intent
- **WHEN** pool objects are added or removed out of band (within the
  free set) and the tool re-runs
- **THEN** deficit recreated; undeclared never-plugged surplus
  pruned; plugged surplus reported as the typed reboot-required
  residue, never destroyed (ADR-0020); drawn and DPL-born objects
  untouched

#### Scenario: Teardown returns the baseline
- **WHEN** the tenants are removed from the intent and the tool
  re-runs
- **THEN** every consumer (the kernel dpni, the populated child
  dprc) and the child's residents are destroyed; runtime-created
  root pool capacity that was plugged — every family, not only the
  grow-only dpio seats — is reported as the typed reboot-required
  residue, observed vs. required stated and the reconciliation path
  named (ADR-0020, widening ADR-0003 §7), and that residue is the
  only census delta against the DPL baseline, which the closing
  reboot restores

### Requirement: The port surface is witnessed end to end on the board

The board milestone SHALL witness the full product path in one sitting:
one intent file anchored on a wired dpmac converges the kernel regime
through the shipped `dpaa2ctl`; the hooks read the typed surface
(arbitration state, MAC relation, attribute constancy, vocabulary
counters, carrier); the teardown exercises the typed sever-then-unbind
edge law; and the RemoteOwned arrangement (cross-container consumer
dpni, standalone driver holding the PHY) is read back across the
container boundary. Divergences SHALL feed back under the
validation-gaps triage order (implementation first, board state second,
characterization last), and baseline amendments from the sitting
(V-DPMAC-2's answer to unknown #1, the carrier observability rows) land
in the same change.

#### Scenario: One intent, both port regimes, idempotent

- **WHEN** the operator runs the Suite A ensure, then re-runs ensure
  and dry-run
- **THEN** the first run converges the port (kernel dpni bound,
  arbitration `KernelOwned`, MAC `Inherited`), and the re-runs plan
  zero actions with the port-detail view unchanged

#### Scenario: The sitting closes clean

- **WHEN** the sitting's suites complete and the closing census and
  reboot-recovery diff run
- **THEN** residue is zero against the clean-boot reference, the dpmac
  set is unchanged across the reboot (DPMAC-I1), and every verdict is
  recorded in VERDICTS.json with the evidence archived per board rules

### Requirement: One crypto intent converges end to end on the board

The system SHALL witness the full path in one sitting: a `[[crypto]]`
declaration compiles, `dpaa2ctl` converges it into a child-container
dpseci with the derived cfg (queues = flows, uniform priority 2,
`HAS_CG`), the typed surface is read back through both transports
(restool `info` and the raw GET_ATTR read), the VFIO RemoteOwned
arrangement is read back across the container boundary, and the typed
teardown leaves a clean census. The sitting SHALL also bank the
read-only boot-object answers: the reported dpseci API version
(baseline unknown #2) and whether the kernel dpseci carries `HAS_CG`
(unknown #3) — each amending `docs/baseline/dpseci.md` in-change.

#### Scenario: The safety bit is witnessed, not trusted

- **WHEN** convergence reports the dpseci created
- **THEN** the suite's GET_ATTR hook independently shows `HAS_CG` in
  the live object's options mask, and the verdict row records the
  observable, not the writer's intent

#### Scenario: Divergence triage is implementation-first

- **WHEN** any sitting observation contradicts the model or baseline
- **THEN** triage suspects the implementation, then the board's base
  state, and amends the characterization only after both are ruled out
  with evidence, in-change

### Requirement: The switched domain is witnessed end to end on the board

One switched-domain intent SHALL converge the board to a kernel-bound
switch and be witnessed structurally end to end: companions drawn
exactly per DPSW-I3 (1 dpmcp + 1 dpbp from the dpsw's own container, 0
dpcon, 0 dpio), the dpsw created bindable (kernel probe succeeds with no
`-EOPNOTSUPP` refusal), an existing face interposed sever-first, ports
connected per the planned edges, idempotent re-convergence, and the
typed observation read back matching the intent. Teardown SHALL converge
to empty through the typed destroy path with read-back proof. This
structural witness SHALL be recorded as the suite verdict with
divergences fed back to the model (the ROADMAP standing DoD,
restool-baseline design D11). The reachability-traffic witness — a
counted broadcast burst across the kernel-owned member port — SHALL NOT
form part of this change's verdict; it SHALL be recorded under its named
revisit trigger (the change #15 driver-occupancy ordering guard of
ADR-0023 plus the kernel refresh; adjudication on bead
dpaa2-controlplane-dbf.19).

#### Scenario: The intent converges and the kernel binds

- **WHEN** the operator runs the witness suite from the committed
  pre-run record
- **THEN** convergence reports done, the `dpaa2-switch` probe is judged
  settled through the bounded-eventually bind discipline (the V-TRAF-1
  rev 3 `bind_settle` pattern — poll with `drivers_probe` / `dprc sync`
  kicks, never an immediate read), and the read-back census equals the
  compiled plan

#### Scenario: The reachability-traffic leg is deferred under its named trigger

- **WHEN** the suite reaches the reachability leg — the counted
  broadcast burst across the member dpni, where the member is
  kernel-owned (kernel-netlink) and switch-port forwarding is
  established by VLAN-aware bridge enslavement performed by the suite,
  not by the convergence engine
- **THEN** that leg SHALL NOT form part of this change's verdict but
  SHALL be recorded as deferred under its named revisit trigger (the
  change #15 driver-occupancy ordering guard of ADR-0023 plus the kernel
  refresh; bead dpaa2-controlplane-dbf.19), because the dpmac handover
  window carries a vendor-kernel UAF
  (docs/upstream/phylink-dpni-churn-crash.md) and the member bind awaits
  the kernel refresh

#### Scenario: An existing port interposes into the domain

- **WHEN** the suite converges a switched-domain over a dpmac that an
  existing dpni already faces
- **THEN** the plan severs the dpni–dpmac edge through the typed
  severed-witness path (the dpmac-typestate edge law) before wiring
  both ends into the switch, and no driverless interval is observed

#### Scenario: Teardown leaves no residue

- **WHEN** the teardown half runs
- **THEN** the container census returns to its pre-suite baseline and
  no typed residue remains

### Requirement: The shared uplink is witnessed end to end on the board

One shared-uplink intent SHALL converge on the board to an evb-bound
demux with its companion dpmcp, a dpmac uplink, and two consumer dpnis
— one kernel-owned, one in a VFIO-bound child container — all read back
typed (V-suite class, banked under this change's board program). The
witness SHALL be structural: topology, bind, idempotence, and typed
teardown; traffic reachability keeps the dpsw-typestate deferral and
its named trigger. Verdicts already banked (V-DPDMUX-1, V-DPDMUX-2)
SHALL be cited, never re-run.

#### Scenario: One intent file converges the sharing topology

- **WHEN** `ensure` runs a shared-uplink intent on the reference board
- **THEN** the demux, companion, uplink wire, and both downlink wires
  converge level-triggered; `status --detail` shows the typed topology;
  a re-run plans nothing

#### Scenario: Teardown restores the baseline

- **WHEN** the witness suite tears down its own objects
- **THEN** the board returns to its pre-suite census — no orphan
  companion, no surviving edge, and the recovery guarantee check stays
  green

### Requirement: The systemd parent composes convergence and the host step
`dpaa2ctl systemd service apply` SHALL run the same convergence as
`intent apply`, under the same options and the same safe defaults
(`--allow`, `--on-failure`, `--deadline`, `--prune`, and the file the
global `--config` names), and
then SHALL perform the host step: generate the `.link` files, reload
udev, and trigger the rename of each misnamed interface. `dpaa2ctl
systemd service plan` SHALL show the plan `intent plan` shows, followed
by the files it would write and the renames it would trigger, and SHALL
change nothing. The dependency SHALL point one way: no `intent` command
performs or knows the host step (ADR-0029). The exit code of a `systemd
service` command SHALL reflect both the board and the host step. A udev
trigger that does not succeed SHALL fail `systemd service apply` with the
`host-naming-failed` code and exit 4.

#### Scenario: The unit runs one command
- **WHEN** the provisioning unit starts after the readiness wait
- **THEN** its single start command is `dpaa2ctl systemd service apply`,
  and on success the board is converged and the interfaces carry their
  declared names

#### Scenario: A converged board gets its names repaired
- **WHEN** `systemd service apply` runs on a converged board whose
  generated `.link` files are missing
- **THEN** convergence applies no transition, the files are written, and
  the misnamed interfaces are renamed

#### Scenario: The plan previews both halves
- **WHEN** the operator runs `systemd service plan` on a board with a
  port still named by the kernel
- **THEN** the report shows the board plan and lists the `.link` file and
  the rename for that port, and nothing is written

#### Scenario: A refused convergence performs no host step
- **WHEN** `systemd service apply` is refused for lack of consent
- **THEN** no `.link` file is written, no udev action is triggered, and
  the exit code is 3

#### Scenario: A failed udev trigger fails the host step
- **WHEN** `systemd service apply` triggers the rename of a misnamed
  interface and the udev trigger does not succeed
- **THEN** the command fails with `host-naming-failed` and exit 4
