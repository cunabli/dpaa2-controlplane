# capacity-census — dpdmux-typestate delta

## ADDED Requirements

### Requirement: The dpdmux admission rows price the family's draws

Admission SHALL carry the dpdmux rows: a kernel-steered shared-uplink
draws one dpmcp from the demux's own container pool at bind
(DPDMUX-I5, board-verified kernel face); a DPDK-claimed dpdmux draws
zero pool objects. The rows SHALL feed the standing gross-draw judgment
and dry-run render unchanged — no new admission mechanism.

#### Scenario: A pool-tight container refuses the shared-uplink honestly

- **WHEN** a shared-uplink is planned into a container whose dpmcp
  headroom is zero
- **THEN** admission renders the typed refusal naming the dpmcp row —
  never a silent create that defers at probe

#### Scenario: The offline fixture set includes an aged board

- **WHEN** the dpdmux admission tests run offline
- **THEN** at least one census fixture is non-fresh (live free ≠
  ceiling − population) and the judgment still prices the draw from
  headroom (the aged-board rule)

### Requirement: The dpdmux global-ledger draw is measured, never assumed

The discovery sitting SHALL read the `dprc show mc.global --resources`
delta across a dpdmux create (the V-DPCON-2 pattern). A proven non-zero
draw SHALL join the global budget as a hardware-ledger row; a zero
delta SHALL be banked as the verdict so the global face is never
silently blind for the family.

#### Scenario: The measured verdict lands in exactly one place

- **WHEN** the sitting's ledger delta is banked
- **THEN** either a dpdmux global-budget row exists citing the verdict,
  or the banked zero-delta verdict is recorded against the family — and
  the replay twin prices the family's global draw from that record
