# data/ — the board-interface descriptor IR

This tree holds board-interface facts as typed data (ADR-0026): one CUE
module, `cunabli.dev/dpaa2`, validated by `cue vet` and exported to JSON.
Rust, the Python helpers, and Quint generation read the JSON; nothing
reads CUE at build or run time.

## Layout

- `dpaa2/schema.cue` — the schema, hand-written. Its constraints refuse
  bad facts at data entry (u16 ids, the derived command word, exactly one
  whitelist row per verb, evidence on portal-backed rows). Every platform
  fact carries the single MC firmware version the portal is built for
  (ADR-0004 §4).
- `dpaa2/*.cue` — the platform facts: per-family verbs and the restool
  invocations.
- `dpaa2/lx2160a/*.cue` — the silicon facts: the kernel whitelist, the
  kernel and restool pin, the verb resolution check, `evidence.cue`, the
  board capture-evidence rows that arm the whitelist, and `ledger.cue`,
  the authored migration ledger (one row per catalogued verb; a portal
  flip cites gate evidence).
- `dpaa2/lx2160a/conformance/` — promoted conformance traces, journal-born
  JSON typed by `#PromotedTrace` in `schema.cue` (ADR-0025 §4, ADR-0026).
  Its `_fixtures/` holds `kitchen_sink.json`, the pinned drift file, and
  `refuse_*.json` files, each with a `.expect` sidecar naming the vet
  error; the Rust parse test refuses the same files.
- `dpaa2/gen/`, `dpaa2/lx2160a/gen/` — generated JSON, one file per
  package. Never edit these; the gate re-exports and fails on a diff.
- `_fixtures/` — vet fixtures: `accept*.cue` must vet green, each
  `refuse_*.cue` must fail. Vet needs `-c` (concrete mode); plain vet lets
  a missing required field pass.

The fact files are written by `models/helpers/mc-ioctl-policy.py
--extract` from the vendor trees, except `evidence.cue`, which
`models/helpers/mc_census.py --evidence` writes from the banked capture
corpus, and `ledger.cue`, authored campaign state edited by hand. The
generated files carry a do-not-edit header.

## Changing a fact

1. Edit `schema.cue`, or re-run `models/helpers/mc-ioctl-policy.py
   --extract` against the pinned vendor trees.
2. When a fixture citation in `crates/dpaa2-hal/src/families/*.rs` changes,
   re-run `python3 -I models/helpers/mc_census.py --evidence`, then vet and
   export as usual.
3. Run `sh scripts/checks/descriptor-ir.sh` (vet, fixtures, export, drift).
4. `git add` the CUE and the regenerated `gen/` JSON; the drift check
   compares against the index and fails on untracked files under `data/`.

## Documents are renderings

`docs/baseline/mc-ioctl-policy.md` and `models/core/ioctl_policy.qnt` are
generated from the exported JSON by a no-argument run of
`models/helpers/mc-ioctl-policy.py`. Edit the IR, then re-render; never
edit the rendering.

The `cue` binary (0.17.1) is expected on PATH; the repo pins no toolchain
for it — how it gets there is the environment's business, by user call.
`mc_census.py --evidence`
expects the sibling restool tree (`src/restool` next to the repo checkout).
