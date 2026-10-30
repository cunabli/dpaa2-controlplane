# orchestration-model — dpdmux-typestate delta

## ADDED Requirements

### Requirement: The dpdmux family joins the convergence pass by rows alone

The dpdmux family SHALL join the orchestration model and the
compile-checked total dispatch by adding only its rows and pass — the
standing #15 forward-proof DoD: its dispatch row flips `Unimplemented`
to `Execute`, its guarded actions join the model with the existing
order-as-guards structure, and the ORCH-I1–I7 invariants SHALL hold
unweakened over the grown family set. No orchestration mechanism SHALL
be added or reshaped for the family.

#### Scenario: The grown model keeps the invariants green

- **WHEN** the orchestration ladder runs with the dpdmux rows present
- **THEN** typecheck, simulate, and the marked Apalache invariants pass
  unchanged, and the mask-a-family retro-oracle still reddens when the
  dpdmux family is masked

#### Scenario: The dispatch stays total

- **WHEN** the compile-checked dispatch is built
- **THEN** every family has exactly one row, dpdmux's is `Execute`, and
  removing it fails the build — no dead-family gap is representable
