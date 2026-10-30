# system-integration — dpdmux-typestate delta

## ADDED Requirements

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
