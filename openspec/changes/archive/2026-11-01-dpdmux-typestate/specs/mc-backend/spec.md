# mc-backend — dpdmux-typestate delta

## ADDED Requirements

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
