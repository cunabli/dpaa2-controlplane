# reconciler — matcher-unification delta

## ADDED Requirements

### Requirement: Row resolution goes through one composite-key ladder

Every engine pass that re-associates an observed board row with a planned
construct — link ends, population peers, switch and demux peers, root fabric
dpnis, tenant containers — SHALL resolve through the single ADR-0015 ladder
surface, never through a pass-local label lookup. The ladder SHALL evaluate the
composite identity key in precedence order — structural anchor or wired peer,
then container, then label, then config read-back — and SHALL claim rows
injectively within a run: no two planned constructs resolve to one observed
row, and no observed row satisfies two claims.

#### Scenario: Two same-label wire-owner rows pair to their own edges

- **WHEN** a software fabric gives its forwarder two wire-owner dpnis in one
  container, both carrying the fabric name as label, and a prior run wired
  each to its own member
- **THEN** re-resolution pairs each row to the edge whose member end it is
  observed wired to, every pass re-runs clean, and the second run plans nothing

#### Scenario: Unwired collision rows assign injectively

- **WHEN** the same two wire-owner rows exist unwired on a fresh board
- **THEN** resolution assigns the rows to the two edges one-to-one by the
  deterministic tie-break, both members connect, and the chosen pairing is the
  pairing every later run re-derives from the observed wires

### Requirement: Indistinguishable rows are a published fungibility contract

When the full identity key collides — rows of one construct, one container,
equal config, no wire — the reconciler SHALL treat the rows as interchangeable
and any injective assignment as correct (ADR-0010: ordinals are not identities;
a downstream consumer keyed on the ordinal of a not-yet-wired object is outside
the contract). The first connect SHALL promote the chosen pairing into the
observable anchor that every later run resolves by.

#### Scenario: A swap of unwired equals is not drift

- **WHEN** two unwired, config-equal rows of one construct would be assigned in
  either order
- **THEN** both assignments converge to boards that differ in no observable
  judged by any pass, and neither ordering produces a plan on re-run

### Requirement: Ambiguity the board cannot resolve is refused, not picked

Where the identity key still collides and the rows are not interchangeable —
duplicate-label tenant containers, duplicate-label dpsw or dpdmux rows, or
collision rows whose config read-back differs — resolution SHALL return a typed
ambiguity refusal naming the colliding rows, and the pass SHALL act on nothing
it could misattribute. Silent first-match and order-dependent picks SHALL NOT
exist in any resolution site.

#### Scenario: A duplicate-label container refuses coherently

- **WHEN** the board carries two child containers with one tenant label
- **THEN** every pass that resolves that tenant returns the same ambiguity
  refusal naming both container ids, and no pass places, links, or prunes
  through either candidate

## MODIFIED Requirements

### Requirement: Edited intent re-associates to standing objects by the identity ladder

The `dpaa2-api` crate SHALL re-associate compiled constructs to observed
objects through the pure, stateless matching relation of ADR-0015 decisions
9–11 — the Rust twin of `models/intent/match.qnt` — for both its consumers:
edited-intent pairing and engine row resolution, from one definition site. The
relation keeps its staged form (anchor rung, config-gated label pass, rename
pass, leftover rung with `Ambiguous` refusal and least-handle tie-break) and
SHALL additionally: admit more than one observed row per construct name; scope
the label passes to (family, container) and bind them injectively; rank an
observed wired peer as a structural anchor beside the dpmac anchor set
(decision 9 generalized); and render the fungible-assign and refuse verdicts of
the per-construct collision policy (design D5 table) through the stage-0
duplicate refusal (singleton families, refused before any config is read) and
the leftover rung's fungible-assign and config-differing `Ambiguous` arms. The
label SHALL carry the bare construct name only — one dimension of the identity
key, never an encoding of the key.

#### Scenario: Anchor binds across a rename, a dpmac move rewires

- **WHEN** a board dpni anchored on `dpmac.7` is labelled `wan0` and the
  edited intent names the `dpmac.7` port `e0`
- **THEN** the anchor rung binds them with no rename consumed; and when
  the intent instead moves the port to `dpmac.8`, nothing binds — the
  old object is removed and a fresh one created

#### Scenario: A name swap emits two relabels, not a disruptive repair

- **WHEN** the board carries two unanchored dpnis labelled `wan0` and
  `e0` and the edited intent swaps their names, each config travelling
  with its object
- **THEN** the config-gated pass defers both contested sources, the
  rename pass cross-binds them, the match plan holds exactly two
  renames with nothing created or removed, and a second match run once
  those relabels are carried consumes no rename

#### Scenario: Indistinguishable leftovers refuse by name

- **WHEN** two unanchored board objects of one family have drifted labels
  and different configs and the intent still names two constructs
- **THEN** the relation refuses `Ambiguous` for that family and binds
  nothing — no guess reaches a match plan

#### Scenario: The wired peer outranks the label

- **WHEN** a container holds two rows with one label and one is observed wired
  to the planned construct's unique peer end
- **THEN** the ladder pairs that row to that construct regardless of id order,
  and the free row remains available to the remaining claim

#### Scenario: The dry-run renders no false refusal for a lawful collision

- **WHEN** a plan preview runs over a board whose collision rows the policy
  table marks fungible
- **THEN** the preview prices the pending work and reports no rewire refusal
  for rows the ladder can pair
