# dpaa2-controlplane

[![Crates.io](https://img.shields.io/crates/v/dpaa2-controlplane.svg)](https://crates.io/crates/dpaa2-controlplane)
[![Docs.rs](https://docs.rs/dpaa2-controlplane/badge.svg)](https://docs.rs/dpaa2-controlplane)
[![CI](https://github.com/cunabli/dpaa2-controlplane/workflows/CI/badge.svg)](https://github.com/cunabli/dpaa2-controlplane/actions)

A declarative, intent-based control plane for the DPAA2 dataplane on NXP's LX2160A.
You describe *which physical port should carry which stably-named network interface*;
the tool converges the NXP Management Complex (MC) to
that intent — creating and wiring the DPNI↔DPMAC objects `fsl_dpaa2_eth` needs, then
renaming the resulting netdev — idempotently, at every boot, with no persisted state.

It replaces hand-run `restool`/`ls-addni` sequences with a level-triggered reconciler:
state is read fresh each pass and compared against `topology.toml`, so a partial or
failed run self-heals on the next one and interface names never drift from intent.

## How it works

- **Intent in, convergence out.** `topology.toml` declares network constructs — tenants
  (a dataplane with a core budget), ports keyed by their stable DPMAC anchor, links,
  fabrics, crypto engines — never MC object counts; `dpaa2ctl intent apply` compiles that
  intent into the full object plan and drives the board toward it, safe to re-run.
- **Identity by connection edge, not index.** A managed interface is matched by its
  DPMAC edge, so an MC-reassigned DPNI index across reboots still resolves correctly.
- **Pure core, thin adapters.** A hardware-free reconciler (`reconcile(desired,
  observed) -> Plan`) sits behind trait seams, with `restool`/sysfs and TOML as
  swappable adapters — so the whole loop is testable without a board.
- **Stable naming via stock `systemd.link`.** Names are generated at runtime and applied
  during early boot; no custom udev helpers, no marker files.

## Example

A `topology.toml` states capacity and who consumes it — never a dpio, dpbp, dpcon,
dpmcp, queue, or worker count. The compiler derives every MC object and size, and
`dpaa2ctl intent plan` prints each one with the declared construct it serves and the
declared values that sized it.

[`crates/dpaa2-cli/tests/intent/fixtures/readme-example.toml`](crates/dpaa2-cli/tests/intent/fixtures/readme-example.toml)
is such a file: a poll-mode router tenant with two 10G ports, a kernel-terminated
management port, one crypto accelerator, and a raise-only request for extra
companions; `dpaa2ctl intent check` validates it.

From this the compiler derives the router's child DPRC, its dpni per port, its
companion pool (dpio, dpbp, dpcon, dpmcp) sized by the poll-mode dataplane's
ADR-0012 draw and thread count, one dpseci sized to `flows`, and the
kernel-terminated `mgmt` port — or, if a
request cannot fit the board, the complete list of refusals naming each one. The full
vocabulary, its derived quantities, and its refusals are
[ADR-0013](docs/adr/0013-accepted-intent-vocabulary.md).

## Usage

`dpaa2ctl` groups its commands under four parents:

| Command | What it does |
|---------|--------------|
| `dpaa2ctl intent check` | Checks the intent file alone, without a board. |
| `dpaa2ctl intent plan` | Shows what applying the intent would change; changes nothing. |
| `dpaa2ctl intent apply` | Converges the board to the intent; writes no host file. |
| `dpaa2ctl intent status` | Says whether the board matches the intent; changes nothing. |
| `dpaa2ctl object <family> list` | Lists the objects of one family a container holds, for all sixteen families. |
| `dpaa2ctl object <family> show <object>` | Shows one object as the board reports it, for every family but dpaiop. |
| `dpaa2ctl object <family> create`, `destroy` | Creates or destroys one object, for every family the board can create. |
| `dpaa2ctl object <family> connect`, `disconnect` | Wires two endpoints together, or takes the connection apart. |
| `dpaa2ctl object dprc assign`, `unassign` | Moves an object between containers, or plugs it where it stands. |
| `dpaa2ctl object <family> config`, `bind`, `unbind` | Sets a label or an attribute; hands an object to a driver, or takes it back. |
| `dpaa2ctl mc version`, `objects`, `capacity`, `backend`, `wait-ready` | Reads board-wide facts: firmware version, every object by container, family capacity, the backend per family, readiness. |
| `dpaa2ctl systemd service plan`, `apply` | The provisioning service: converges the board, then names its network interfaces. |

The intent file is `/etc/dpaa2/topology.toml` unless `--config` names another.
`--format json` writes one JSON document instead of tables; `--explain <CODE>`
says what an error code means.

The `object` commands that change the board act on it directly: they ask
nothing, read no intent file and undo nothing. Each one answers with the
object as the board holds it afterwards, and fails with its own error code
when the board accepted an act and does not show it. A later `intent apply`
may undo what they did.

Checking an intent file:

```console
$ dpaa2ctl intent check --config topology.toml
file: topology.toml
valid: yes
```

## Workspace

| Crate | Role |
|-------|------|
| `dpaa2-trace` | Zero-dependency leaf below `dpaa2-api`: the ordered captures of what was sent to the board, which journals embed and emitters consume. |
| `dpaa2-api` | Neutral topology model, trait seams with the names of the acts a backend is asked for, and the pure reconciler (the hexagon's core). |
| `dpaa2-mc` | Southbound adapter over `restool` and the kernel primitives; owns all policy. |
| `dpaa2-hal` | Typed, policy-free primitives for the kernel interfaces (fsl-mc sysfs today; VFIO, netlink, ioctl portal as they are consumed). |
| `dpaa2-config` | Northbound `topology.toml` frontend. |
| `dpaa2-tools` | The engine library: the imperative shell that drives convergence, the orchestration of an intent run and of one object verb (read, act, check, read again, judge), and the stable-naming stage. |
| `dpaa2-cli` | Owns the `dpaa2ctl` binary: the command tree, the table and JSON views, the mapping onto the public error catalogue, and color. |
| `dpaa2-verify` | Model-based-test harness: board suites (`board/`) and offline trace oracles (`intent/`). |

## Documentation

- **Architecture & rationale** — [`docs/adr/0001-dpaa2-provisioning-control-plane-architecture.md`](docs/adr/0001-dpaa2-provisioning-control-plane-architecture.md),
  including the non-obvious hardware behaviours the design had to accommodate.
- **Behavioural contract** — the capability specs under [`openspec/specs/`](openspec/specs/).
- **Object baselines** — one document per DPAA2 object family under
  [`docs/baseline/`](docs/baseline/), joined by the
  [cross-family relationship map](docs/baseline/object-model.md) and the
  [validation traffic inventory](docs/baseline/traffic-inventory.md), all
  pinned to the [reference environment](docs/baseline/reference-environment.md).
- **Port series roadmap** — [`docs/ROADMAP.md`](docs/ROADMAP.md); process
  decisions as numbered ADRs under [`docs/adr/`](docs/adr/); upstream-shareable
  divergences in [`docs/upstream/findings.md`](docs/upstream/findings.md).
- **On-board deployment** (systemd unit, udev trigger, install layout) — [`packaging/README.md`](packaging/README.md).
- **API reference** — [docs.rs](https://docs.rs/dpaa2-controlplane), or `cargo doc --open`.

## Status

Early development. Validated end-to-end on an LX2160A board (cold boot → named,
DHCP-configured 25G interface). Interfaces and file formats may change before 1.0.

## Installation

The provisioning binary is `dpaa2ctl`. For an ad-hoc build:

```sh
cargo install dpaa2-cli       # or: cargo build --release
```

For a full on-board install (binary + systemd unit + udev trigger + example config),
see [`packaging/README.md`](packaging/README.md).

## License

Licensed under the Apache License, Version 2.0 ([LICENSE](LICENSE) or
http://www.apache.org/licenses/LICENSE-2.0).

## Contribution

See [CONTRIBUTING.md](CONTRIBUTING.md).
