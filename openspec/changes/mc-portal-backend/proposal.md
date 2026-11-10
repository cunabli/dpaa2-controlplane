# Proposal

## Why

The control plane still executes every MC command by shelling out to restool
v2.4 and parsing its text output — a process spawn, a parser, and a
human-oriented rendering standing between the reconciler and the firmware.
ADR-0004 planned the replacement from the start: a native Rust ioctl
transport ("restool without restool") landing only after the Tier-A models
stabilized and the `McControl` surface froze. Both preconditions are now
met (#11/#12 delivered; the surface is a closed verb set), and the #11/#12
board sittings have already banked the byte-level capture corpora the
encode gate needs. This change builds the transport and migrates the
families off restool, per family, each gated differentially (ADR-0004 §3).

## What Changes

- `dpaa2-hal` grows the full MC v10 command codec: pure sans-io
  encode/decode (`Command → [u8; 64]` frame → typed response) for the
  whitelisted control-plane verb set, as sealed per-family type-level verbs
  (design D12) — a non-whitelisted command id is unrepresentable (the
  closed-vocabulary pattern of the since-retired `DpseciRead`, generalized). The one existing unsafe module (`portal.rs`) grows
  only write capability on the same ioctl call site; unsafe stays confined
  there (ADR-0004 §5). No kernel change (ADR-0004 §8).
- Typestate portal handles: open-witness tokens parameterized by family
  marker (`Handle<Dpni, Open>`), `&mut self` per command, `!Clone`,
  explicit consuming close with `Drop` as leak auditor — use-after-close,
  double-close, cross-family token confusion, and concurrent commands on
  one fd all unrepresentable.
- MC v10 single-version: startup firmware assertion refuses any firmware
  the codec was not built for; each family×verb's pinned command version
  is recorded in the migration ledger (restool selects versions at
  runtime; the portal pins them).
- The enumerated MC status → typed-refusal mapping lands before the first
  family migrates, so portal refusals render identically to restool's on
  the frozen error traces.
- `dpaa2-mc` grows the portal-backed `McControl` implementation beside the
  restool shim, dispatching per family by verb owner (the command
  mnemonic's family prefix, never the target object). Retry/tolerance
  policy (the bounded busy-portal retry) carries to the ioctl path.
- The family×verb×backend migration ledger: generated,
  `cargo test`-checked (the `mc-ioctl-policy.md` pattern), recording
  pinned command version and gate evidence per row; it compiles into the
  dispatch default. Read/observation verbs are swept into the ledger from
  all adapter and harness paths — a migrated family with an unimplemented
  read verb is a red row.
- Per-family migration campaign, one family at a time against an
  otherwise-restool baseline, leaves first and dprc last, each family
  gated by the five-signal template: offline per-command byte-diff against
  the banked capture corpora, decode fixtures, error-mapping rows, one
  batched board confirmation (same plan through both backends → identical
  observed census after the standing settle discipline, equivalent typed
  refusals), ledger flip with evidence.
- Backend selection as an invocation concern: a `--southbound` selector on
  the CLI and harness with the ledger as default, plus one global
  force-restool incident lever. Never in the topology intent document.
- The actuation journal (plan-rollback's Recording idiom) extends with the
  raw frame pair and decoded verb per portal command — the introspection
  seam, and the trace source the follow-on `portal-trace-conformance`
  change lifts into the Quint models. The existing eBPF ioctl capture tap
  serves as the campaign's independent referee; no new BPF machinery.
- Carried coverage: the ADR-0024 mid-run overcommit witness re-arms on
  this transport (its named trigger fires). Sustained root-portal
  contention under kernel-side traffic is recorded as a named board
  unknown with its own row. The consumer-rig rows (dossier
  dpaa2-controlplane-94k) stay parked for the VFIO change.

## Capabilities

### New Capabilities

- `mc-portal-transport`: the native MC-portal ioctl transport — the pure
  frame codec over the whitelisted control-plane verb set, the typestate
  handle lifecycle, the single unsafe ioctl call site, the startup
  firmware-version assertion, and the enumerated status mapping.

### Modified Capabilities

- `mc-backend`: a second `McControl` backend (portal) beside the restool
  shim; per-family verb-owner dispatch driven by the generated migration
  ledger; policy parity on the ioctl path; the journal's frame-level
  extension.
- `provisioning-cli`: the `--southbound` invocation selector and the
  global force-restool incident lever.
- `mbt-harness`: the differential campaign driver — backend forcing, the
  two-run observed-state diff with the standing settle discipline, the
  offline per-command byte-diff gate against the banked capture corpora,
  and the capture tap as cross-backend referee.

## Impact

- Crates: `dpaa2-hal` (codec + portal module growth), `dpaa2-mc` (portal
  backend, dispatch, ledger), `dpaa2-api` (no trait change — the frozen
  `McControl` is the premise), `dpaa2-tools` (selector flag),
  `dpaa2-verify` (differential driver, board rows).
- Docs: `docs/baseline/mc-status.md` (mapping rows),
  `docs/baseline/mc-ioctl-policy.md` siblings for the ledger;
  `docs/ROADMAP.md` row #10; ADR-0004 remains intact (no amendment — this
  change executes it).
- End state: restool demoted to datasheet (cited `mc_v10/` anchors) and
  campaign oracle; no build or runtime dependency on it for migrated
  families; the board keeps it as an optional audit tool (ADR-0003).
- Follow-on (separate change, sequenced after the first migrated family):
  `portal-trace-conformance` — lifting journaled live runs to the model
  action alphabet with refused-step-is-a-finding disposition, plus its ADR.
