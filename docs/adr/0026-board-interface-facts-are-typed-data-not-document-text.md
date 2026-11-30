# ADR-0026: Board-interface facts are typed data, not document text

- **Status:** Accepted — minted in the `mc-portal-backend` task 4.1 surface
  grilling (bead `dpaa2-controlplane-lah.13` carries the superseded
  document-shaped alternative; execution rides epic
  `dpaa2-controlplane-iiy` as its own change, proposed just-in-time)
- **Date:** 2026-11-08
- **Supersedes / relates to:** ADR-0014 (linted enumerations — the one-way
  law for prose copies of checkable programs; this record settles the
  inverse defect, programs reading their facts out of prose); ADR-0021
  (names `docs/baseline/mc-ioctl-policy.md` "the single source of what the
  primitive may ever encode" — the authority stays, its canonical carrier
  moves to the IR and the markdown becomes that IR's rendering); ADR-0004
  §4 (the exact-firmware startup assertion this record declines to
  generalize away); ADR-0002 (the model as source of truth — the IR feeds
  Quint generation the same identifiers it feeds Rust); process rule 6
  (twin-side re-derivation — how code is checked against the IR)

## Context

The control plane consumes a body of facts about the MC interface that
has kernel and firmware counterparts: command ids and their version
nibbles, the fsl-mc-uapi whitelist rows (value, mask, size, token
discipline, capability flags), parameter field layouts, the provenance
that pins each fact to a vendor source, and the board evidence that
validated it. These facts are data. Their canonical carriers today are
text:

- `docs/baseline/mc-ioctl-policy.md` is generated as a markdown document
  and then parsed back by code — `dpaa2-verify`'s `ioctlpolicy` module
  reads its §2 tables, and `dpaa2-hal`'s whitelist sweep `include_str!`s
  the same file.
- Encode fixtures carry capture evidence as `file:line` comments beside
  inline byte arrays.
- Header citations ride doc comments.

A document is a rendering. When code parses it, the rendering has
silently become the canon, every later consumer anchors to that choice,
and a disagreement between vendor sources is detected only where a test
happens to look — the dpsw taildrop GET/SET whitelist row swap is the
standing example of the class: a cross-source inconsistency found by a
downstream sweep rather than refused at data entry. ADR-0014 keeps prose
honest against programs; it cannot make prose a sound input to programs.

## Decision

Board-interface facts live in a typed descriptor IR: CUE packages under
`data/`, namespaced by platform and silicon (`data/dpaa2/<soc>/…`, the
reference pair's `lx2160a` first) — one schema package, per-family
packages beneath their scope. A fact sits at the widest level it is true
at: the MC command vocabulary and layouts (keyed by firmware version) at
the platform level, the kernel whitelist and board evidence under the
silicon they were validated on. Version keys are data, not path levels:
a platform fact carries the MC firmware version as a schema-pinned
field, and a silicon namespace declares its kernel and restool pin once,
as provenance data required on every fact — the only path levels are the
platform and the silicon. The IR is one CUE module (`cunabli.dev/dpaa2`),
validated by `cue vet` and exported deterministically (`cue export`) to
checked-in JSON, one file per package in a `gen/` directory sibling to
each namespace. Rust, the Python helpers, and Quint generation consume
the JSON; nothing consumes CUE at build or run time, so the `cue` binary
(expected on PATH) is needed only when the facts change. CI re-exports
and fails on a diff.

**Facts are keyed by stable ids** (`family.verb`) usable as anchors from
beads, ADRs, and gate evidence.

**Constraints live in the schema, not in downstream tests:** ids fit
u16; the command word is a checked derived field
(`word = (base << 4) | version`); every verb resolves against exactly
one whitelist row; a portal-backed row requires evidence. CUE
unification makes a cross-source disagreement an evaluation error at
data entry — the taildrop class refuses at the IR, before any consumer
runs.

**Every fact carries provenance** (kernel commit, restool tag, MC
firmware version), and a board-validated fact carries evidence
references into the banked capture corpora.

**The ledger backend field names a transport, or proves none can.** The
migration ledger's backend value is a transport (`restool`, `portal`) or
the terminal value `unreachable`: a ruling that the verb's required
token cannot be minted on the silicon the export describes. The value
obeys two rules the schema enforces. Residence: `unreachable` is legal
only in a silicon export (`data/dpaa2/<soc>/…`), never in the
platform-neutral verb catalogue — on silicon that carries the block the
same rows are ordinary transport rows. Evidence: an `unreachable` row
carries structural-proof evidence ids — an invariant plus a witnessed
refusal — never captures of an act the silicon cannot perform; a row
without them refuses at data entry. A disposition is not a route: an
`unreachable` row has no runtime path and no rollback lever, and the
verb stays encoded in the typed sums so the undercounted-verbs check
still counts it. Minting instance: the four token-bearing dpaiop reads
in the `lx2160a` export, proven by `DPAIOP-I1` plus the witnessed
open-refusal (`V-DPAIOP-1`).

**Documents are renderings.** Markdown under `docs/baseline/` that
restates IR facts is generated from the IR. Code never parses a
document.

**Hand-written Rust owns the semantics; identity facts belong to the
IR.** Descriptor data — command words, versions, sizes, capability
requirements, backend assignments — originates in the IR and is
incorporated into Rust idiomatically: as transcribed consts whose
agreement with the export is re-derived by tests (process rule 6), or
by offline generation into committed code where a generator carries it
(the generator direction is seeded on bead dpaa2-controlplane-jrr).
Tests use the IR to check the incorporation, whichever mechanism
carries it. Semantic Rust — the sealed command sums, typestates, and
encoders — stays hand-written: every encoder is hand-cited to its
vendor header and byte-gated against board captures, and that
verification is the proof wholesale generation would discard.

## Rejected alternatives

- **TOML or YAML as the IR language.** Neither carries a constraint
  language; the facts are cross-referenced records whose invariants
  (word derivation, unique whitelist resolution, evidence obligations)
  would fall back to downstream tests — the exact failure mode this
  record removes. YAML additionally has no maintained Rust serde path
  and no stdlib Python reader; TOML degrades at the nesting depth the
  layouts need.
- **Generating encoder Rust from the IR** (the embassy `stm32-data`
  endpoint). Sound at a thousand chips extracted from vendor XML;
  backwards at sixteen families whose encoders are individually
  capture-gated and typestate-sealed.
- **Runtime version negotiation keyed by version ranges.** The control
  plane asserts the exact firmware at startup (ADR-0004 §4) against one
  pinned reference pair; ranges buy generality nothing consumes.
- **Keeping the markdown canon and adding more lint.** ADR-0014's law
  runs one way — prose copies of programs are linted against the
  program. Lint cannot turn a document into a typed input.

## Revisit triggers

- A second MC firmware release enters support: per-release overlays join
  the IR and unification carries the matrix (the `svdtools`-patch shape).
- A second board family enters support.
- Encoder volume outgrows hand verification: the per-family codegen
  decision gets its own record.
- The CUE toolchain fails its pin or stalls upstream: the fallback is
  schema-checked JSON with the constraints moved into cargo tests —
  worse, but the JSON consumers are untouched.
- A second consumer of parameter layouts as data appears (the #10
  byte-differ's field-mask rules are the likely first): layout facts
  join the IR, half-extracted and half-authored. The `mc_v10` cmd
  structs give field *placement* an extractor could read; the wire
  *semantics* (fill-order transforms such as the MAC byte reversal)
  live only in restool function bodies, and that authored half's only
  check is the encoder restating it — the copy-drift shape ADR-0014
  bans. Until the trigger fires, layouts stay expressed by the
  hand-written encoders and proven by their capture fixtures.

## Consequences

- The §1/§2 data of `mc-ioctl-policy.md` moves into the IR;
  `dpaa2-verify`'s md parsing and `dpaa2-hal`'s `include_str!` retire in
  favor of the exported JSON; `models/helpers/mc-ioctl-policy.py`
  shrinks to extractor and renderer. The md keeps its tables for the
  human reader with zero code consumers.
- The `mc-portal-backend` (#10) migration ledger (task 4.1) lands as an
  IR resident — rows keyed `family.verb`, the backend flip authored and
  schema-validated — instead of a generated document.
- Capture corpora become addressable by stable evidence ids; fixture
  comments may cite evidence ids instead of raw `file:line`.
- Portability is physical: a second silicon is a new namespace populated
  by the same extractors, and validated facts move into it
  bit-identically — deterministic export plus provenance, never an
  in-place edit of another namespace's data. A second firmware release
  joins as overlay packages under the same platform scope (its revisit
  trigger above), never a path level authored in advance.
- Execution: epic `dpaa2-controlplane-iiy` (IR-1 toolchain + schema +
  first resident; IR-2 consumer cut-over; IR-3 provenance and evidence
  armed), executed as change `interface-descriptor-ir`.
