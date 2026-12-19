## ADDED Requirements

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

## MODIFIED Requirements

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
