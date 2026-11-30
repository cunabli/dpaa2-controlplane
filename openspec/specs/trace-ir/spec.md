# trace-ir Specification

## Purpose

One witness vocabulary for everything observed on or expected of the
wire: captures with first-class provenance, built by the same builders
whether a run produced them or a fixture expects them, consumed by every
judge in the same shape (revised ADR-0027; glossary in `CONTEXT.md`).

## Requirements

### Requirement: Witnesses carry first-class provenance
Every witness in the trace IR SHALL carry a provenance class —
`observed-live`, `observed-fake`, `decoded-corpus`, or `synthetic` —
stamped where the witness forms, never inferred downstream.

#### Scenario: An observed capture names its origin
- **WHEN** a run records captures through a real or fake backend
- **THEN** each capture carries `observed-live` or `observed-fake`
  provenance stamped at the weave point

#### Scenario: Decoded corpus frames renormalize to captures
- **WHEN** a banked `.mc` corpus is decoded
- **THEN** the decode output is trace-IR captures with `decoded-corpus`
  provenance, carrying the same attributed names and operands as before

#### Scenario: A synthetic trace is built with the same builders
- **WHEN** a fixture constructs an expected trace
- **THEN** it uses the leaf's builders and the result carries `synthetic`
  provenance, distinguishable from any observed witness

### Requirement: The leaf generates and never judges
`dpaa2-trace` SHALL hold witness shapes, builders, and emission seams
only; it SHALL depend on no workspace crate, no model, and no interface
IR, and SHALL carry no expectation or judgment knowledge.

#### Scenario: The leaf builds alone
- **WHEN** `dpaa2-trace` is compiled by itself with default features
- **THEN** it builds with zero dependencies

### Requirement: Exporters are trait seams in the leaf
Emission SHALL go through an exporter trait defined in `dpaa2-trace`. An
exporter needing a sibling workspace crate SHALL live in that sibling; an
exporter needing an external dependency SHALL live in the leaf behind a
cargo feature (none exists until the first concrete exporter lands).

#### Scenario: A sibling-crate exporter implements the seam
- **WHEN** `dpaa2-verify` projects witnesses (the lift, a report)
- **THEN** it implements the leaf's exporter trait rather than reading
  private shapes

#### Scenario: The default build exports nothing
- **WHEN** the workspace builds with default features
- **THEN** no external exporter dependency is present

### Requirement: Judges consume the shared IR, not private shapes
Every judgment over wire behavior — the byte-differential, the replay
harness, the lift — SHALL take trace-IR witnesses as input; a judge
SHALL NOT define its own wire-witness vocabulary.

#### Scenario: The byte-differential is re-plumbed without behavior change
- **WHEN** the byte-differential runs over the banked corpus after the
  renormalization
- **THEN** its pinned totals are unchanged (101,107 commands across the 39
  banked captures, zero Diverged across all ten families) with no re-measure

#### Scenario: Both legs of a check share one shape
- **WHEN** an observed journal is checked against a synthetic expected
  trace
- **THEN** both legs are trace-IR values differing only in provenance,
  with no per-judge adapter vocabulary between them
