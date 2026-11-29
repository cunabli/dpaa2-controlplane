# interface-descriptor-ir Specification

## Purpose

Carries the board-interface facts — command ids and version nibbles,
whitelist rows, provenance pins, capture evidence — as a typed,
constraint-checked descriptor IR that refuses cross-source disagreement
at data entry and feeds every consumer through one deterministic export
seam (ADR-0026).

## Requirements

### Requirement: Board-interface facts live in a typed IR keyed by stable ids

Board-interface facts SHALL live as CUE packages under `data/` (module
`cunabli.dev/dpaa2`): one schema package and per-family fact packages. Every
fact SHALL be keyed by a stable id (`family.verb`) usable as an anchor
from beads, ADRs, and gate evidence. `cue vet` SHALL validate the
authored facts against the schema; a fact the schema refuses never
reaches a consumer.

#### Scenario: A cross-source disagreement refuses at data entry

- **WHEN** an authored fact contradicts the schema or a cross-referenced
  record (the dpsw taildrop GET/SET row-swap class)
- **THEN** `cue vet` fails with the conflicting fields named, before any
  export or downstream consumer runs

### Requirement: A fact sits at the widest scope it is true at

The IR SHALL be namespaced by platform and silicon: platform-scope facts
(verb catalogue, command words) flat under `data/dpaa2/` carrying
`mc_fw_version` as a schema-pinned field matching the single reference
value (ADR-0004 §4), silicon-scope facts (kernel whitelist, board
evidence) under `data/dpaa2/lx2160a/`. A second silicon or firmware
release SHALL be a new namespace populated by the same extractors, with
validated facts moved bit-identically — never duplicated and edited.

#### Scenario: A platform fact pinned off the reference firmware refuses

- **WHEN** a platform fact declares an `mc_fw_version` other than the
  pinned reference value
- **THEN** `cue vet` fails at that fact

### Requirement: Schema constraints carry the interface invariants

The schema SHALL enforce, at data entry: command ids fit u16; the
command word is a checked derived field equal to
`(base << 4) | version`; every driven verb resolves against exactly one
whitelist row; a portal-backed whitelist row carries at least one
evidence reference.

#### Scenario: A mis-derived command word refuses

- **WHEN** an authored fact's word does not equal
  `(base << 4) | version` for its own base and version fields
- **THEN** `cue vet` fails at that fact

#### Scenario: An ambiguous whitelist resolution refuses

- **WHEN** a driven verb resolves against zero or more than one
  whitelist row under the kernel match rule
- **THEN** `cue vet` fails naming the verb and the candidate rows

### Requirement: The exported JSON is the only consumer seam

`cue export` SHALL emit deterministic, checked-in JSON — one file per
CUE package, in a `gen/` directory sibling to each namespace. Rust,
python helpers, and Quint generation SHALL consume only the exported
JSON; nothing consumes CUE at build or run time, and the `cue` binary
(expected on PATH) is needed only when facts change.

#### Scenario: Export is idempotent

- **WHEN** `cue export` runs twice over unchanged facts
- **THEN** the second run produces zero diff against the checked-in JSON

#### Scenario: The build does not need the CUE toolchain

- **WHEN** the workspace builds and tests on a machine without a `cue`
  binary
- **THEN** every crate builds and every test consuming interface facts
  passes from the checked-in JSON alone

### Requirement: A stale export fails the quality gate

CI SHALL re-export the IR and fail on any diff against the checked-in
JSON, so an authored-fact change can never land without its regenerated
export.

#### Scenario: An edited fact with a stale export fails

- **WHEN** an authored CUE fact changes and the checked-in JSON is not
  regenerated
- **THEN** the export-diff gate fails naming the stale file

### Requirement: Every fact carries provenance

Every fact SHALL carry provenance pinning it to its vendor sources —
kernel commit, restool tag, MC firmware version. A silicon namespace
SHALL declare its kernel/restool pin once (`provenance.cue`) and the
schema SHALL require it on every whitelist and evidence fact; the pin is
data, not a path level.

#### Scenario: A fact without provenance refuses

- **WHEN** an authored fact omits a schema-required provenance field
- **THEN** `cue vet` fails at that fact

### Requirement: Board-validated facts carry evidence ids into the banked corpora

A board-validated fact SHALL reference capture evidence by stable
evidence ids that address into the banked corpora under `models/board/`
(file plus line or frame index). Evidence rows SHALL be harvested from
the existing fixture citations and the per-verb census counts; the
banked corpus files themselves are never modified or relinked.

#### Scenario: Evidence arms the portal-row constraint

- **WHEN** the whitelist rows for the already-migrated families are
  authored with their harvested evidence rows
- **THEN** `cue vet` passes the portal-rows-require-evidence constraint
  with the corpus files bit-identical to their banked state

### Requirement: Documents are renderings with zero code consumers

Markdown under `docs/baseline/` that restates IR facts SHALL be
generated from the exported JSON, and no code SHALL parse a document for
interface facts. The whitelist/verb data of `mc-ioctl-policy.md` renders
from the IR; its human-reader tables stay.

#### Scenario: The rendering follows the IR

- **WHEN** an authored fact changes and the export and renderings
  regenerate
- **THEN** the regenerated markdown reflects the change and no consumer
  code change is needed to pick it up

### Requirement: The catalogue covers the dispatch-consumed surface
Every verb a production composite issues through the dispatch layer SHALL
have a catalogue row, and the coverage SHALL be checked both ways:
a consumed verb without a row fails, and the check names it.

#### Scenario: A consumed verb missing from the catalogue fails
- **WHEN** the dispatch layer issues a verb for which the catalogue
  holds no row
- **THEN** the coverage check fails naming the verb — the ledger cannot
  undercount a family's surface silently

#### Scenario: The ledger re-derives after the catalogue completes
- **WHEN** the missing consumed verbs gain catalogue rows
- **THEN** the exported ledger carries their rows with the restool
  backend and the flip precondition counts them
