# Proposal

## Why

The MC interface facts — command ids and version nibbles, the fsl-mc-uapi
whitelist rows, provenance pins, board capture evidence — are data with
kernel and firmware counterparts, but their canonical carrier is text:
`dpaa2-verify` parses `docs/baseline/mc-ioctl-policy.md` §2 tables back
into code, `dpaa2-hal`'s whitelist sweep `include_str!`s the same
document, and fixture evidence rides `file:line` comments. The rendering
silently became the canon, and a cross-source disagreement (the dpsw
taildrop GET/SET row-swap class) is caught only where a test happens to
look instead of refused at data entry. ADR-0026 settles the fix: facts
move to a typed, constraint-checked IR; documents become renderings.

## What Changes

- A new top-level `data/` tree of CUE packages (module `cunabli.dev/dpaa2`):
  one schema package plus per-family fact packages, namespaced by
  platform and silicon — platform facts flat under `data/dpaa2/` with
  `mc_fw_version` as a schema-pinned field (no path level), silicon
  facts under `data/dpaa2/lx2160a/` with one kernel/restool provenance
  pin declared once (`provenance.cue`) and required on every fact
  (grilling calls banked on bead `dpaa2-controlplane-iiy.1`).
- Constraints enforced at data entry by `cue vet`: ids fit u16, the
  command word is the checked derived field `(base << 4) | version`,
  every driven verb resolves against exactly one whitelist row, a
  portal-backed row requires evidence.
- Deterministic `cue export` emits checked-in JSON, one file per package
  in a `gen/` sibling per namespace; Rust (`serde_json`/`include_str!`),
  python helpers (stdlib `json`), and Quint generation consume only the
  JSON. The `cue` binary is pinned via mise and needed only when facts
  change; CI re-exports and fails on a diff.
- First residents: the fsl-mc-uapi whitelist rows and the restool verb
  catalogue currently generated into `mc-ioctl-policy.md` §1–§2.
- Consumer cut-over: `dpaa2-verify`'s `ioctlpolicy` md parsing and
  `dpaa2-hal`'s md `include_str!` retire in favor of the exported JSON;
  `models/helpers/mc-ioctl-policy.py` shrinks to extractor and renderer;
  `models/core/ioctl_policy.qnt` is generated from the JSON. Code never
  parses a document again.
- Provenance and capture-evidence schema armed: per-fact provenance
  (kernel commit, restool tag, MC firmware version), stable evidence ids
  addressing the banked corpora under `models/board/`, the census
  extractor (`tmp/mc-portal-census/mc_census.py`) promoted into the repo,
  and the ~150 existing `file:line` fixture citations harvested into
  evidence rows — without relinking the 34-file corpus.
- Fences (ADR-0026): hand-written Rust stays the behavior canon, checked
  by twin-side re-derivation, never generated; parameter layouts stay
  out of scope (encoders + capture fixtures); no runtime version
  negotiation; no runtime CUE dependency.

## Capabilities

### New Capabilities

- `interface-descriptor-ir`: the typed descriptor IR — schema and
  constraint surface, namespace/portability rules, deterministic export
  seam, provenance and evidence obligations, and the export-diff gate.

### Modified Capabilities

- `mc-backend`: the whitelist authority a driven verb resolves against
  is the IR's exported whitelist, not `docs/baseline/mc-ioctl-policy.md`
  (the scenario under "The restool shim drives the dpsw verb set
  verbatim" names the md as the source; ADR-0021's authority keeps its
  force, its carrier moves to the IR).

## Impact

- New: `data/` (CUE packages, `cue.mod`, exported JSON), mise pin for
  `cue`, CI export-diff gate in the quality floor.
- Changed: `crates/dpaa2-hal/src/families/whitelist_sweep.rs` (md →
  JSON), `crates/dpaa2-verify/src/board/ioctlpolicy.rs` (md parsing →
  JSON), `crates/dpaa2-verify/tests/ioctl_policy.rs`,
  `models/helpers/mc-ioctl-policy.py` (becomes extractor + renderer),
  `models/core/ioctl_policy.qnt` generation path,
  `docs/baseline/mc-ioctl-policy.md` (becomes a rendering with zero code
  consumers), fixture comments in `crates/dpaa2-hal/src/families/*.rs`
  (may cite evidence ids).
- Downstream: `mc-portal-backend` task 4.1 (bead
  `dpaa2-controlplane-lah.13`) lands its migration ledger as an IR
  resident once this change delivers.
