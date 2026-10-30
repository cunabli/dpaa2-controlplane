# provisioning-cli — dpdmux-typestate delta

## ADDED Requirements

### Requirement: Status detail carries the read-only demux row

`dpaa2ctl status --detail` SHALL render a read-only demux row per
dpdmux: method, options, num_ifs, default_if, and the per-interface
block (endpoint, link, counters). The row is display-only and SHALL
never gate convergence; counter and link reads that fail or fall
outside the decoded vocabulary render as typed unknowns, never zeros
(the restool counter-discard gap is not inherited).

#### Scenario: The demux detail renders from observation only

- **WHEN** `status --detail` runs against a converged shared-uplink
- **THEN** the demux row shows the created cfg and per-interface
  endpoints read back from the board, and removing the row's inputs
  changes no convergence outcome

### Requirement: Dry-run previews the shared-uplink pass

`dpaa2ctl dry-run` SHALL render a read-only preview of the
shared-uplink pass — the planned creates, wires, and refusals with
their disruption classes read from the carried plan (the lifted seam)
— telling the same story ensure would execute. No ensure pass this
change adds SHALL lack a dry-run preview (the dpsw-review M4 class).

#### Scenario: Dry-run and ensure agree on the demux story

- **WHEN** dry-run runs over an unconverged shared-uplink intent
- **THEN** the preview lists the demux pass's planned actions with
  classes identical to what ensure executes, and a converged intent
  previews as no planned action

#### Scenario: A mux-fed dpmac port renders honestly

- **WHEN** the port detail renders a dpmac whose endpoint is
  `dpdmux.N.0`
- **THEN** the row names the demux as the peer and renders no MAC
  relation against a dpni — the inheritance judgment is out of scope
  for the edge, not `Mismatched`, not blank-as-pending forever
