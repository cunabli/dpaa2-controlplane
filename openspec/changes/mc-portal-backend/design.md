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
wherever they point, so the dprc verb list (`family_verbs!`) holds the child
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
explosion with no operational story). Dispatch projects the ledger per
family under D4's verb-owner crediting: a family rides the portal only
when every one of its rows says portal, a mixed family is refused by the
compiled check, and the projection is a transcribed const re-derived
from the exported ledger by a `cfg(test)` check — no IR text ships in a
binary. An uncarried method surfaces one typed not-carried refusal
(`Error::NotCarried`). The variant outlives this campaign: with every
gated family on the portal it remains the honest refusal for the bare
`PortalMc` intent-port surface that dispatch composition bypasses (the
composites move into core choreography under bead
dpaa2-controlplane-t4s), for the fixed-path rescan (a kernel bus write,
no MC frame), and for the tier-C families restool still carries
(roadmap #13). It retires when the last of those producers goes, not at
this change's close.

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

**D8 — Campaign: one family at a time, calibration first, then
risk-descending, dprc last.** Each step gates exactly one family: the
differential's baseline leg runs the ledger (production truth, all
restool on the campaign's first day), and the candidate leg runs the
ledger with exactly one family routed to an explicitly named backend, so
a divergence attributes to the newest encoders. The one-family delta is
a mechanical check, not a convention: the candidate's projection differs
from the ledger's on exactly the routed family. A route names its target
rather than toggling, so a family the ledger already routes there is a
fixpoint (the candidate equals the ledger), never a silent un-flip. The first family calibrates the gate instrument itself: the
family fully sayable at the wire goes first — portal encoders landed,
its create and destroy frames banked in the corpus, a lifecycle trace on
disk (dpio) — because a first-sitting failure must attribute to the gate
machinery, never to encoders no captured frame answers for. dpmac gates
second on the proven instrument once its create/destroy arms land:
corpus-coverage scoping left them unharvested (the DPL instantiates
every DPC-enabled MAC, so no sitting ever captured a dpmac create) and
the boot-reification goal — intents reified from a minimal DPL at boot —
requires them. The rest follow in
descending risk so real errors surface earliest on a trusted instrument.
dprc stays last — its verbs carry every family's wiring. Board
confirmations batch several families per sitting (sittings are the
scarce resource; the offline gate did the volume).

**D9 — Error mapping lands first; the uapi path types refusals by
static disambiguation.** The enumerated MC status → typed refusal table
stays prerequisite: the restool side of the "equivalent error surfaces"
gate is only checkable against it. On `/dev/dprc.N` the kernel maps an
MC refusal to a bare errno and never copies the response frame back,
and errno values collide across the kernel fence and the firmware
(`-EACCES` is the allowlist fence or `AUTH_ERR`; `-EPERM` is the
`CAP_NET_ADMIN` check or `NO_PRIVILEGE`) — so the portal derives the
refusal type from static facts (`docs/findings/mc-response-surface.md`
§4.4): a constructible word is proven to pass the allowlist by the
whitelist sweep, so its `-EACCES` is firmware `AUTH_ERR`; the IR's
`cap_net_admin` row fact plus a one-time startup capability self-read
(beside the firmware-version witness) decides `-EPERM`, and a
capability-lacking verb is refused preflight in `dpaa2-mc`, never sent.
An errno no static fact settles is a typed ambiguous outcome carrying
both candidates, never a guess. Device-node errors, busy, and timeout
stay transport refusals; the f59 bounded busy retry carries to the
ioctl path in `dpaa2-mc` policy. The capability fact rides the verb
type: each verb declares its required-capability mask (a kernel-shaped
bitmask; `CAP_NET_ADMIN` is the only populated bit) beside its command
id in the family vocabulary, the test sweep re-derives every mask
against the whitelist rows, and judgment call sites take the fact from
the verb type, transcribing nothing.

**D10 — Introspection rides the Recording journal.** The portal backend
holds every frame as a value (the codec is pure), so the plan-rollback
Recording idiom extends with the `dpaa2-trace` capture vocabulary
(ADR-0027): a zero-dependency leaf below `dpaa2-api` whose `Capture`
holds the frame pair, the `family`/`verb` names stamped from the types,
and a run-scoped `seq` stamped at the tee. The backend tees every attempt
below its retry layer (D18); `Recording` drains them through the
`CaptureSource` seam after each successful mutating verb and embeds the
whole session's captures (open..close) in that verb's journal row.
`dpaa2-hal` stays policy-free with no observer seam — it exposes the
frame bytes as a plain read. The eBPF tap stays exactly the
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

**D12 — Decode is type-level verbs, the mirror of the encode
discipline.** Response decode is the previously un-tasked mirror of the
3.x encode work (`docs/findings/mc-response-surface.md`): each verb is a
type with an associated readback — `send<C: Verb>(c) → C::Readback` —
so decoding a response with the wrong verb's layout is unrepresentable.
Decoders read declared fields only and keep unknown bits: the uapi
returns the caller's buffer with undeclared bytes echoing the command,
and layouts carry undocumented bits. Fixtures assert extracted fields
against harvested corpus response bytes, never whole frames. The six
transform-laden verbs implement decode by hand, each pinned by a
capture fixture. A per-family vocabulary macro declares the verb list
once and generates the types and the sweep enumeration, so an unswept
verb cannot exist; macros stay one layer deep so compile-fail witnesses
name real types. No derive machinery for readback structs — hand-written
offset reads keep the `mc_v10` citation anchors, read from the pinned
vendor tag, never a drifted checkout. The value-level command sums
retire when the last family migrates; the byte-exact fixtures, sweep
counts, and ledger checks are the behavior anchors that prove each
migration equivalent.

**D13 — Composition is generic engines plus per-family plugs, in
`dpaa2-mc`.** `dpaa2-hal` stays single-exchange pure. The portal
`McControl` owns composition as fixed engines — the census walk, the
parent-resolution walk (its own shape, judged at settled state, free to
differ from restool's recursive scan), and the actuation wrapper
(resolve container → open → guards → verbs → explicit close,
leak-audited) — each generic over a per-family trait plug: detail
reads, create recipes (create + label + plug), and restool's
outcome-affecting client guards carried as cited policy while
print-side quirks drop. Sessions are scoped per method call with no
cross-call token caching: level-triggered observes reopen, and a cache
invites invalidation against concurrent actors. Plugs speak type-level
verbs, so one family cannot borrow another's. No runtime strategy
objects (backend dispatch is D5's ledger seam) and no guard framework
before a third bespoke guard appears. A method not yet carried returns
one typed not-carried refusal.

**D14 — The error gate replays an authored corpus; divergence is
recorded and directional.** No refusal trace is capturable: the kernel
converts an MC refusal to a bare errno and never copies the frame back
(`docs/findings/mc-response-surface.md` §4.4), so both backends' typed
errors are pure functions of the same errno and the corpus is authored,
total over the errno domain — one family-independent errno table plus
per-family policy rows (the dpni NO_MAC_FILTER refusal, the dpmac
counter-refusal semantics), never a sampled per-family trace matrix.
The table is an IR resident with a three-link provenance chain per row:
the firmware status enumeration as the kernel's status enum spells it,
the kernel's status-to-errno conversion, and restool's errno-to-status
reverse guess; the evidence field accepts source citations or harvested
witness ids, so a provoked-refusal sitting upgrades rows in place.
Equality is judged on the typed `dpaa2-api` error after each leg's full
mapping. A row's verdict is `equal` or one of five recorded divergence
classes, each naming what the reader faces: `ambiguity-preserved`
(restool collapses an ambiguous errno to a guess; the portal keeps both
candidates); `never-reached-the-firmware` (the portal types the refusal
at its true seam — its own capability preflight or the kernel fence —
where restool reports a firmware error for a command the firmware never
saw); `typed-over-silent-success` (the portal types a refusal restool
buries in a success exit); `kernel-or-firmware-busy` and
`kernel-or-firmware-timeout` (the kernel hands both causes the same
errno and never copies the frame back, so no userspace observer can
tell which side refused — and no triage is needed: every candidate is
the same retryable condition and the bounded retry is the remedy; the
row records both candidates, and splits into kernel- and firmware-
verdicts only when an observer that can decide — a captured status
word, a frame copy-back — lands as evidence on the row). A divergence
outside the enum fails the suite, and so does a recorded divergence
that replays equal — the suite re-derives both legs from the row,
never trusting the record (the twin-side re-derivation discipline). The fidelity claim lives in the mapping
layer; the CLI keeps graceful operator error handling, and
operator-facing surfacing of the divergence record rides the
differential surface (D7), not this gate.

**D15 — The byte-differential canonicalizes through the typed codec and
settles a conservation law.** The offline differ never masks bytes: both
the banked capture frame and the portal-rendered frame pass the typed
header codec, which re-encodes the session-contingent token field to a
canonical value, and the diff is then full-width verbatim — a token
written at a wrong offset still fires on the unmasked stray. Token
entropy is preserved intra-corpus: a captured frame's token must equal
the token minted by the OPEN response of its own bracket, and the
portal's token its own OPEN; cross-session token equality is noise and
is never compared. Matching is the header command id (mnemonic via the
IR verb catalogue) plus unmasked operand equality, with the 3.2 label
MASK rule inherited; an unmatched portal frame reports the nearest
same-id candidate's family, verb, and first diverging byte. Reporting
stays byte-indexed: field-name reports require per-verb layout rows,
which ADR-0026 excludes until the recorded trigger (per-verb masks
proliferating beyond labels) fires. The verdict is a total partition
with pinned sums — every corpus frame lands in exactly one bucket
(matched, bracketing chatter, unrenderable-by-the-portal, out-of-gate,
unattributed), every portal-renderable verb in exactly one (matched,
diverged, uncovered), the renderable set re-derived from the compiled
sums so a new encoder cannot skip the gate. The laws: bucket sums equal
the pinned corpus totals, matched counts agree from both sides,
unattributed is zero, every unrenderable verb is a restool-backed
ledger row, and the uncovered set equals its pinned allowlist exactly —
a new uncovered verb fails until named, a stale entry fails as covered
(the D14 stale-record discipline). Residue anywhere fails the gate even
when every matched frame diffs clean: what the gate does not assert is
named and counted, never silently dropped.

**D16 — The harness actuates through a wire-primitive port; the online
argv rendering retires.** The board harness predates the backend seam:
its adapter rendered model actions to restool command lines beside the
canonical restool backend. The core carries two ports at different
altitudes: the intent port (`McControl`, composite verbs choreographed
for convergence — its creates stamp and plug, its destroys sync) and
the wire-primitive port this decision adds — one model-action-granular
step in, typed outcome plus auxiliary evidence out. Suites are
primitive sequences asserting the in-between states, so the online
driver actuates the primitive port, never the intent port, through a
harness-level strategy with two live implementations: the
backend-routed actuator carrying a forcing projection (whole run or
one family onto either backend — the campaign shape is the ledger
default with one family routed to a named backend (D8); the run flag takes the 5.5
`--southbound` naming and is named in the transcript, suites naming
actions never transports), and the fake-backed actuator offline suites
plug in. The wire-primitive mandate scopes to suites: the livediff lock
probe and dead-open probe actuate intent-port verbs by ruling — bead
lah.28.1 ("the intent verbs production drives containers with") and
ruling R-3.3-2 on bead teb.9. The portal implementation is the macro-generated skeleton
over the hal's typed verbs — already primitive-granular and
typestate-fenced, so the closed vocabulary stays the fence and no raw
escape hatch opens; the restool implementation lives in dpaa2-mc
beside the intent adapter, reusing its command builders so restool
ergonomics stay single-sourced. Family and trait symmetries are
exploited wherever real (macro-derived arms, one surface shape across
families) and never where the backends genuinely differ — a restool
primitive is one restool invocation, not one MC frame (bracketing
chatter is restool's nature; D7 and D15 absorb it), and the asymmetry
stays visible in the types rather than papered over. `McControl` is
untouched; dpdbg/dprtc and dpci/dpdmai/dpdcei create and destroy, the
root bus rescan, and endpoint-pair connect/disconnect (an
interface-qualified endpoint newtype) land on the primitive port
restool-carried, the portal answering the typed not-carried refusal.
The batch-script generator keeps the argv renderer as its own: a
committed operator script is restool text by nature with no
backend-neutral form, so that scoped renderer preserves the
characterization and regenerates the committed suites byte-identically
while online safety vetting moves to typed-action granularity. Raw
restool `create_args` flag strings in committed plans pass through the
restool primitive unchanged; a portal-forced run meeting one refuses
typed, naming the limitation — the flag parser is built only when a
campaign suite needs portal-side overrides (no campaign suite needed
one; lah.22.3 closed wont-do). A resurrected argv driver
re-enters as a new strategy implementation, never a feature flag: a
flagged duplicate stays green against its own frozen fixtures while
the canonical restool knowledge moves on, and restool faithfulness is
only provable at a board sitting the retired path will never sit
again. Three preservations are law: conformance is decided on the
read-back alone, the typed actuation outcome staying auxiliary
evidence (the DPNI-I6/DPMAC-I8 law); the restool backend surfaces its
raw stdout and stderr beside the typed outcome, so transcripts keep
findings-grade refusal text; and a restool-forced run of a frozen
suite must reproduce its banked verdicts before any portal diff
counts — that anchor plus the tap referee (D10) replace the deleted
path's independence. The endgame — the intent port's composites
re-expressed as core choreography over the primitive port, one
adapter per backend — is a follow-up change with its own gates, never
a rider here.

**D17 — Automated runs tear down through a typed choreography.** The
live differential and every automated board run tear down with no
operator, so teardown is typed harness surface, not convention. A pure
planner derives the sequence from the run's own record (the trace and
the board names its creates bound) in the batch generator's trap order
(ADR-0003 §6, ADR-0008 §8): created objects newest first, each one's
ladder in turn — sever its dpmac edge, unbind its driver, unplug,
destroy, settle — then every boot edge the run severed is restored,
last. An object the trace itself removed needs no ladder: the planner
nets its creates against the reached model state, as it nets a boot
destroy against its recreate. A walker executes the plan over the existing ports: sever,
unplug, destroy, and restore ride the wire-primitive port (D16), unbind
and its confirmation ride the board's sysfs seam. The per-object safety
law: destroy is never issued for an object whose unbound state did not
confirm (the finding-49 class, D11, ADR-0007); the walker only mints a
destroy from that confirmation, so the law holds by construction. Every
teardown step lands in the transcript, and a step that fails is a named
outcome — that object's ladder stops short of destroy and the walk goes
on with the objects whose ladders are intact. The generator's shell
trap keeps rendering restool text for operator sessions; re-rendering
it from this planner is deferred (bead dpaa2-controlplane-t4s).

**D18 — The journal records every attempt with a typed outcome.**
`dpaa2-trace` holds one more record kind (ADR-0027): an `Attempt` — the
sent frame, the `family`/`verb` names, the run-scoped `seq` — whose
outcome is `Answered` with the response frame or `Refused` with the
positive errno of an ioctl that drew none. The outcome is raw numbers
only; typing a refusal stays `dpaa2-mc` policy (D9). A firmware status
rides inside the answered frame, so a refusal carries no status field.
`Capture` stays the answered-pair view: an answered attempt projects to
the `Capture` of the same `seq`, so a refused attempt is a seq gap in
that view. The tee sits below the retry layer, so a busy window of N
refusals and one answer journals as N+1 attempts and one capture. The
journal row and the wire step's record carry the attempts beside their
captures. Production consumers motivate it, not the test era: refusal
forensics, the contention measurement of task 8.1, and ADR-0027's otel
emitter class. Guardrail: no field joins the attempt until a consumer
reads it; the journal is run-scoped, so a later field costs nothing,
unlike a banked corpus.

**D19 — The board confirmation adds a portal-observe differential.**
The live differential's census instrument is restool-fixed on both legs
by design (one instrument, one bias), so the candidate leg never
exercises the observe verbs — open, get-attributes, the read-backs,
close: the surface a flipped family actually rides in production. Each
family's sitting therefore runs that family's observation once via
restool and once via the portal, both under the capture tap: the two
typed observations must be equal, and the portal's tapped frames must
re-render byte-identical under the offline byte-differential (D15 run
live). The wire differential proves actuation; the observe differential
proves the read path the flip changes.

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
status mapping (D9) → ledger generator red/green → calibration family
(dpio) through the five-signal gate → dpmac on the proven instrument →
high-risk wiring families
risk-descending → remaining leaves batched → dprc last → restool
demoted to oracle-only; the incident lever
is the standing rollback at every step (flip back = one flag, no
rebuild). The ADR-0024 witness re-arm and the contention row ride the
first suitable sitting after dprc migrates.

## Open Questions

- Which family goes first — settled at the 7.x grilling, amended at the
  7.1 re-grill: dpio calibrates the gate instrument (fully sayable at
  the wire with banked create/destroy captures), dpmac second on the
  proven instrument once its create/destroy arms land, then
  dpni/dpsw/dpdmux risk-descending, then the remaining leaves
  (dpseci/dpcon/dpmcp/dpbp), dprc last per D8.
- Whether the batched board confirmations need one sitting or two —
  decided by sitting logistics, not design.
