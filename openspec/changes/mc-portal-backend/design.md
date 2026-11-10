# Design

## Context

See proposal.md — Why. The governing agreements: ADR-0004 (dual backend,
MC v10 pin, one unsafe module, §7 whitelist boundary, §8 verb-scope fork),
ADR-0021 (userspace reads ride the kernel whitelist; `portal.rs` already
carries the dpseci read debut this change generalizes), ADR-0006 (single
initiating writer), ADR-0024 (the overcommit witness this transport
re-arms). The `McControl` surface froze when #12 landed — one differential
campaign over a closed verb set. The #11/#12 sittings banked the `.mc`
capture corpora (`models/board/V-DPSW-2/corpus/`, `V-DPSW-5/corpus/`, the
dpdmux captures); the eBPF ioctl tap is a standing sitting asset
(dpsw-typestate D7). restool's `mc_v10/` tree is the only legible wire
format documentation; ADR-0004 §6 rejected linking it.

## Goals / Non-Goals

**Goals:**

- A userspace MC driver: encode → one ioctl → decode, with restool out of
  the execution path for every migrated family.
- Every gate that can run offline runs offline; board sittings are
  confirmation, batched.
- The journal becomes a byte-faithful trace source good enough for the
  follow-on `portal-trace-conformance` change to lift into the models.

**Non-Goals:**

- No kernel change (ADR-0004 §8 escape hatch stays parked; firing it is a
  new ADR and re-stamps every pair-scoped witness per ADR-0008).
- No general MC SDK: the whitelist fences the vocabulary; runtime verbs
  are consumer-owned; beyond-whitelist rows (dossier
  dpaa2-controlplane-94k) ride the VFIO consumer rig in a later change.
- No multi-firmware support and no type-level version plumbing — the
  startup assertion and the ledger's pinned-version column are the whole
  compatibility story; the revisit trigger is a second board. If the
  trigger fires, the version parameter belongs on the `Asserted` witness
  (an `Asserted<C, V>` bounding the command sums), never on the frame
  codec: compatibility is proven where firmware identity is proven.
- No async transport; no new `dpaa2-hal` dependencies; no new BPF code.

## Decisions

**D1 — Hand-written encoders, restool as datasheet.** Each encoder cites
the `mc_v10/` struct and line it mirrors; correctness comes from the
banked capture fixtures, not the transcription. Alternatives rejected:
linking the C flib (ADR-0004 §6 — restool behind a process boundary
already is that oracle); generating encoders from C headers (pulls
`#[repr(C)]` territory back in, more code than ~80 small encoders);
`zerocopy`-style derives (new dependency, same `repr(C)` drift, fixtures
gate both equally).

**D2 — Pure sans-io codec; the unsafe module moves finished frames.**
`Command → [u8; 64]` and frame → typed response as pure functions; stack
frames, no allocation on the path; `portal.rs` keeps the opt-out and the
ioctl call site only. Performance is a non-concern by construct (tens of
commands per converge, firmware-serialized portal).

**D3 — Typestate handles with family markers.** `Handle<Family, Open>`:
open-witness, command-by-token only while open, `&mut self` per command,
`!Clone`, explicit consuming close returning the MC's verdict, `Drop` as
leak auditor (a destructor ioctl could not report failure and would hide
actuation from the journal — ADR-0003 auditability). Tokens are bare u16s
on the wire; the marker makes cross-family token confusion a compile
error.

**D4 — Dispatch keys on the verb owner.** The family whose token carries
the command, never the target object or the id's mnemonic prefix:
connect/disconnect/create/destroy ride the DPRC token and are DPRC verbs
wherever they point, so the sealed `DprcCommand` sum holds the child
lifecycle and wiring verbs with each id cited to the owning family's
header (`DPCON_CMDID_CREATE`, …). The handle seam enforces the reading:
a command is only sendable on a session of its own family. Consequence:
migrating a leaf family does not move its wiring; dprc is the
highest-stakes migration and goes last.

**D5 — Ledger as dispatcher and scoreboard.** An IR resident under
`data/` (ADR-0026): rows keyed `family.verb`, one per catalogued adapter
and harness verb (writes and reads/observation both — the census read
verbs are the easy undercount), each carrying the pinned command version
unified against the verb catalogue, the backend, and gate-evidence ids.
The backend flip is authored data — a campaign decision per D8, never
derived from encoder existence — and the schema refuses a portal row
without evidence. The `cargo test` checks re-derive rows from the
compiled sums, never trusting the data file (rule 6, the
`ioctl_policy.rs` idiom); no markdown rendering until someone needs the
view. Runtime default = the ledger row; the only override is the global
force-restool incident lever (a per-family override is a state-space
explosion with no operational story).

**D6 — Selection is an invocation concern.** CLI/harness flag, never
topology.toml: intent is transport-neutral by the hexagonal seam
(ADR-0018). Rejected: a cargo feature for differential mode — the
differential needs both backends in one binary, and features multiply the
CI matrix; both backends always compile.

**D7 — The gate is per-command offline first, settled-state live second.**
The encode gate byte-diffs each portal frame against the banked capture
payload matched by mnemonic+operands — never per stream, because restool
brackets every verb with its own OPEN/GET_API_VERSION/CLOSE chatter while
the portal holds tokens. Sequence equivalence is judged only at observed
state, after the standing settle discipline (kernel probe/bind is
asynchronous; restool's spawn latency masked races the in-process portal
will expose — a pre-settle delta is a settle-window finding, not a
divergence).

**D8 — Campaign: one family at a time, leaves first, dprc last.** Each
step gates exactly one family against an otherwise-restool baseline so a
divergence attributes to the newest encoders. Board confirmations batch
several families per sitting (sittings are the scarce resource; the
offline gate did the volume).

**D9 — Error mapping lands first.** The enumerated MC status → typed
refusal table is prerequisite to the first migration: the "equivalent
error surfaces" half of the gate is only checkable against it. Transport
refusals (whitelist `-EACCES`, `EBUSY`, `ETIMEDOUT`, device-node errors)
stay typed distinct from firmware statuses; the f59 bounded busy retry
carries to the ioctl path in `dpaa2-mc` policy.

**D10 — Introspection rides the Recording journal.** The portal backend
holds every frame as a value (the codec is pure), so the plan-rollback
Recording idiom extends with the frame pair + decoded verb; `dpaa2-hal`
stays policy-free with no observer seam. The eBPF tap stays exactly the
D7 sitting asset it is, repurposed as the campaign's third witness
(journal says X; the kernel boundary saw X; restool sent Y) — never a
production feature.

**D11 — Safety posture.** The ioctl copies a 64-byte value frame — no
user pointers cross, so there is no kernel-memory blast radius; the
whitelist also fences out every DMA/IOVA-bearing command, so no sendable
command makes firmware touch a user-supplied address. The real crash
vector is MC lifecycle racing kernel drivers (the finding-49 class),
which is engine law above the transport (sever-first, typed teardown,
ADR-0007) and unchanged here. Malformed-but-whitelisted bytes are
prevented by the closed vocabulary + fixture gates: the portal never
emits bytes restool was not observed emitting.

## Risks / Trade-offs

- [Post-migration fixtures are self-referential: the tap recorded
  restool's payloads; a migrated family's new verbs have no independent
  oracle] → frozen corpus still guards regressions; the conformance
  change adds the model-admission check; noted in the ledger evidence.
- [Sustained root-portal contention under kernel traffic is unwitnessed]
  → named unknown with its own board row; bounded retry covers
  transients; no assumption recorded as fact.
- [Two decoders must agree on semantics (version pads, unknown bits)] →
  decode fixtures anchor both to the same meaning; unknown firmware bits
  ride the dpseci-style per-bit raw escape, never a panic.
- [Mixed-backend runs are normal mid-campaign; operators could be
  confused] → the run report names the backends used and the lever when
  active; the ledger is the single answer to "who rides what".
- [The single-version pin makes a firmware update stop-the-world] →
  deliberate (ADR-0004 consequence); the assertion refuses loudly.

## Migration Plan

Phase order inside the change: codec substrate + handle typestates +
status mapping (D9) → ledger generator red/green → first leaf family
through the five-signal gate → remaining leaves batched → pool/wiring
families → dprc last → restool demoted to oracle-only; the incident lever
is the standing rollback at every step (flip back = one flag, no
rebuild). The ADR-0024 witness re-arm and the contention row ride the
first suitable sitting after dprc migrates.

## Open Questions

- Which leaf family goes first (dpseci has the read-slice precedent;
  dpmac has the richest banked captures) — pick at apply time from corpus
  coverage; does not change specs or tasks.
- Whether the batched board confirmations need one sitting or two —
  decided by sitting logistics, not design.
