# Review brief: mc-portal-backend epic

Slug: `mc-portal-backend` (epic bead `dpaa2-controlplane-lah`, ADR-0004
executed; roadmap row #10). Reviewed span: 145 commits attributed by the
`Change: mc-portal-backend` trailer, 9064bf8 (proposal, 2026-11-06) through
4fb1195 (8.3 close-out, 2026-11-28). The span is NOT contiguous: it
interleaves with `portal-carried-surface` (34 commits — #17's carry slices,
OUT of scope here, reviewed at its own archive), the interface-descriptor-ir
tail (21 commits, already reviewed+archived), one `veil-backend-probe` and
one `adr-0016` process commit. Attribution is mechanical:
`git log --grep='^Change: mc-portal-backend$'`. The user REBASED the series
several times (2026-11-06 .gitattributes carry, a validation-runner fix,
autosquash rounds); hashes recorded in beads/memories before each rebase
are stale — VERIFY SEALS BY TITLE, never treat a rebuilt hash as churn.
Tasks 39/39 ticked. All lah.* child beads CLOSED; epic `lah` itself OPEN
("eligible for close" — closes with the change at archive, a main-loop
close-out item, not a finding). NOT pushed (~204 ahead of origin/main,
origin +6 — push policy is a standing user call, out of scope).

Net churn (summed per-commit numstat over the 145 commits — includes
re-edits, NOT net diff): ~278 distinct files; crates/dpaa2-hal
+11,738/−2,807 (core/ frame/command/handle/firmware/portal + families/,
trybuild witnesses); crates/dpaa2-mc +7,517/−837 (portal backend, engines +
family plugs, dispatch, wire legs); crates/dpaa2-verify +10,512/−1,424
(wire-primitive driver reshape, byte-differential, livediff, teardown
planner/walker, suite lints); crates/dpaa2-api +529/−109 (wire-primitive
port, Error::NotCarried, admission rule-10 fix); crates/dpaa2-trace
+256/−11 (NEW crate, ADR-0027); crates/dpaa2-tools +1,040/−114
(--southbound, compile_on_board/ensure_gate lift); data/ +6,653/−277
(ledger + error corpus IR residents, evidence rows, fixtures);
models/board +16,959/−2,016 (18 new suite rows: V-FLIP-{DPIO,DPMAC,DPNI,
DPSW,DPDMUX,DPSECI,DPCON,DPMCP,DPBP,DPRC-1,DPRC-2}, V-LIFE-{DPIO,DPNI,
DPSECI,DPDMAI,DPDCEI}, V-MVP-1, V-CONTENTION-1, V-ROLLBACK-1 revs 5–11,
stage-admission.sh, harness-lib.sh); models/{core,intent,main.qnt}
+110/−26 (rule-10 twin fix, INTENT_I7 move, one authorized trace
re-freeze); docs/adr +168/−10 (ADR-0027 NEW; ADR-0011, ADR-0024, ADR-0026
amended); docs/findings/mc-response-surface.md +491/−60; docs/baseline
+20/−10 (mc-status rows); scripts/checks +10/−9; CLAUDE.md +1
(dpaa2-trace crate line); .gitattributes +56; openspec/changes +1,362/−166.

Mechanical lint findings are NOT the target. Targets: the change's core
promise (restool out of the execution path for all ten gated families —
pure sans-io codec, closed sealed vocabulary where a non-whitelisted id is
unrepresentable, unsafe confined to portal.rs, typestate handles, one
differential campaign where every flip is an authored ledger row citing
real evidence), equivalence honesty (five-signal gates actually executed
per family; divergences recorded directionally, never papered over),
policy parity on the ioctl path, the journal as a byte-faithful trace
source (ADR-0027 residence), the self-application discipline (project
rule 6: fixpoint + twin-side re-derivation on every new judgment), and
doc/spec alignment across the D1–D19 amendment trail.

## Grounding facts (verified 2026-11-28, re-verify only if main moved)

- Group→bead map: 1.x = lah.2–lah.5; 2.x = lah.6–lah.9; 3.x = lah.10–
  lah.12 (3.2 stragglers lah.11.1–.11); 4.x = lah.13/lah.14 (dep-blocked
  on interface-descriptor-ir, delivered as IR residents); 5.1 = lah.15
  (prework lah.15.1–.3, waves lah.15.6.x/.7/.8.x), 5.2 = lah.16/lah.16.1,
  5.3 = lah.17, 5.4 = lah.18, 5.5 = lah.19, 5.6 = lah.20; 6.1 = lah.21
  (+.1–.4), 6.2 = lah.22 (+.1/.2/.4; lah.22.3 closed wont-do), bhd (batch
  renderer), 6.3 = lah.23 (+.1/.2), 6.4 = lah.24; 7.1 = lah.25, 7.2 =
  lah.26, 7.3 = lah.27 (+.12–.29), 7.4 = lah.28 (+.1–.3, rbp wire round);
  8.1 = lah.29, 8.2 = lah.30 (+.1–.6), 8.3 = lah.31. Sitting records live
  on lah.25/.26/.27/.28/.30 comments; the full 8.2 saga (revs 5–11) is on
  lah.30's REV-N comments.
- The campaign result: ten families flipped in order dpio (2026-11-22),
  dpmac (11-23), dpni (11-24), dpsw (11-25), dpdmux (11-26), dpseci
  (11-26), dpcon/dpmcp/dpbp (batch, 11-27), dprc (11-28). Each flip =
  carry slice (#17) + wire round + sitting + authored ledger flip citing
  evidence. V-MVP-1 rev 7 PASS full-portal (41/41 replay, banked
  ffc1269-era, verify by title). V-ROLLBACK-1 rev 11 PASS 8/8 — the
  ADR-0024 overcommit witness landed and the deferral retired (banked
  95eceb3). V-CONTENTION-1 = named unknown row, not a pass (8.1,
  a3786d0-era). Tier-C families (37 rows + dpmng) stay restool BY DESIGN
  (roadmap #13); the ledger's end state is 10 families portal, tier-C
  restool.
- **Deliberate decisions findings must not "fix"** (each recorded on a
  bead comment, in design.md, an ADR, or a sealed commit body):
  1. ADR-0004 is executed, not amended; no kernel change; the §8 escape
     hatch stays parked. restool remains the verify-side oracle FOREVER
     (campaign-sequencing ruling, beads asq + lah.25).
  2. D4 verb-owner dispatch (the token's family owns the verb; dprc
     carries child lifecycle + wiring) — reworded in-flight at 3.2,
     settled; refined by R-3.7-3 (recorded under #17).
  3. `Error::NotCarried` retirement is RE-ANCHORED, not due: the variant
     outlives this campaign for (a) the bare PortalMc intent-port surface
     (owner = bead t4s), (b) the fixed-path rescan (R-3.7-2), (c) tier-C
     until roadmap #13. D13 amended (cacb061, verify by title); the old
     5.2 record said "retires at 7.4" and was superseded. A finding
     demanding retirement now re-litigates a user ruling.
  4. Ledger projection = a transcribed const re-derived by a cfg(test)
     check; `include_str!`-at-runtime and build.rs generation were
     REJECTED by the user (5.2 grilling, lah.16). No IR text ships in a
     binary.
  5. MC option-flag vocabularies stay bit-free enums in dpaa2-api; bit
     values live in adapter const fns; no bitflags crate (grilling
     2026-11-05). `CommandId` spelled out (CmdId rejected); vendor-cited
     names (params[], CMD_V1, le16/le32, LEN) are exempt from the
     full-words rule (user 2026-11-06).
  6. lah.22.3 (create_args portal-side flag parser) CLOSED wont-do per
     its own at-7.4 instruction — no sitting ever triggered it; the
     typed refusal stays. Not an unshipped promise.
  7. get_res_ids (0x15c): encoded, gated, user-blessed as the FIRST
     unwitnessed flipped row; the instance capture is owed on bead djr
     (the 8.2 capture held zero 0x15c1 frames — emitter walks child
     containers, none stood; recorded honestly). A finding demanding the
     capture re-litigates; the open bead is the record.
  8. Rule-10 remedy (lah.30.5, ca2551f): feasibility compares static
     brackets only (Observed, both twins); the one-time re-freeze of
     vfabricRefusedTrace Counted(5)→Observed(5) was USER-APPROVED and
     scoped to that single trace — the other 9 traces were restored and
     their pre-existing drift (Dpdmux ceiling entry, empty sharedUplinks
     at any HEAD freeze) is noted on the bead, deliberately unfixed.
  9. The fail-closed admission guardrail (refuse globally-priced draw on
     Unknown ceiling) was built, found to collide with REF_INVENTORY
     Dpcon=Unknown (ADR-0013 §7 single-sourcing, 37 tools tests), and
     REVERTED by ruling; deferred to bead 2ft with the diff parked in
     session scratch. A finding proposing the guardrail re-litigates.
  10. ADR-0011 decision 1 amended in-change: a drained global row absent
      from a NON-empty listing decodes Counted(0); an empty listing
      stays Unknown (lah.30.4 ruling after the HAL/SDK/reconciler
      least-surprise grilling).
  11. V-ADMIT-1.sh's stale compile-pre-empts-dpbp prose is DELIBERATELY
      untouched (refresh scheduled at its next rev; lah.30.5 record).
  12. The three-leaf banked verdicts name the suite via a `suite` field
      (diff --id path-keying) — a deliberate deviation from the six
      older `transcript`-field verdicts (lah.27.26). Not drift.
  13. DPCON-I3 (non-default dpcon priorities) is a named deferral
      recorded in the dpcon README row only — deliberate placement.
  14. Inclusive terms: new names/prose use allowlist; the repo-wide
      rename of EXISTING `whitelist` identifiers is bead 6h9 by user
      call — 4.1 deliberately stayed on existing identifiers. A finding
      flagging surviving `whitelist` identifiers duplicates 6h9.
  15. The 27 refusal variants still rendering raw Debug are bead c76
      (operator-voice sweep, 3 parcels) — recorded, not new.
  16. D14 divergence rows are DIRECTIONAL and deliberate (restool
      collapses, portal keeps candidates; never-reached-the-firmware;
      typed-over-silent-success; busy/timeout ambiguity with no
      copy-back). The suite re-derives both legs and fails a stale
      record. Divergences are the design, not defects.
  17. Flip-row citation honesty: dead-open evidence cited only where
      witnessed (dpsw); dpdmux/dpseci rows omit it deliberately. The
      dpseci caam EEXIST dmesg was RULED an external artifact (bead cwn
      carries the planner-awareness question).
  18. Fixtures cite V-DPSW-5/V-DPDMUX-4 captures because V-DPSW-2/corpus
      is empty on disk — recorded at 3.1; \xNN doubled-backslash rule =
      R3, proof on lah.21.
  19. 6.1 left capture.rs's stale GET_CONTAINER_ID comment from the
      sealed dpsw era deliberately untouched (0x8311 =
      dpmng.get_version; lah.21 record).
  20. One-Writer-Exempt trailer commits are the sanctioned mechanism for
      cross-crate atomic ripples; partial seals with a linked open
      blocker were sanctioned mid-campaign (bead wo6, the adr-0016
      process commit in the span).
  21. Board evidence archives OUTSIDE the checkout (~/dpaa2-board-
      evidence, path stamped in VERDICTS.json); the repo carries
      conclusions and committed scripts, never dumps. Committed
      generated suite scripts are never regenerated in place.
  22. 8.3 settles NO COVERAGE row — the flips were whitelist-parity
      differentials; consumer-rig re-fencing rides new bead v9g (4fb1195
      body). tasks.md 8.3's "COVERAGE rows this change settles" resolved
      to "none" — the commit body is the record, not a gap.
  23. xmw (restool misreads a dpsw/dpdmux-wired dpni as disconnected)
      and khr (held-victim skip never fires) are OPEN tracked bugs
      discovered/carried by this change's prework — pre-existing,
      beaded, not new findings.
  24. The V-LINK-5 batch script is asserted to BREAK the bhd
      conservation law rather than skipped (deliberate); 12 drifted
      plans sit under an exact PLAN_DRIFT allowlist, 2 of them semantic
      (V-DPCI-1 link_up, V-DPRC-1 driver_bound) with the re-bless
      decision parked as an open user call — see carry 6.
  25. All protected decisions of prior epic reviews (interface-
      descriptor-ir's 16 items, matcher-unification, dpsw-hardening,
      plan-rollback and earlier) bind this review exactly as before.
- **Pre-logged carries** — the passes CONFIRM, locate precisely
  (file:line), and disposition rather than re-discover:
  (1) `openspec/specs/mc-portal-transport/` is UNTRACKED at HEAD,
  created 2026-11-28 19:29 (3 minutes after the 8.3 seal), and differs
  from the change's delta spec. Classify its origin (openspec CLI side
  effect vs a premature archive sync); the base-spec sync is
  /opsx:archive's delta-vs-base assessment and must not be
  short-circuited — disposition likely "remove before archive" or
  "confirm identical to what archive would write".
  (2) Epic bead `lah` OPEN with all children closed — confirm nothing
  else rides it; main loop closes it at archive.
  (3) GATE bead `b70` ("#10 starts only when the dpdmux wake clears")
  still OPEN though #10 is complete — confirm it is vestigial and shape
  the close.
  (4) The deferral ledger: every finding-shaped leftover should map to a
  recorded bead — 2ft (guardrail + REF_INVENTORY dpcon), c76 (voice
  sweep), djr (get_res_ids instance), t4s (choreography endgame, drift
  pin in wire.rs composite_* tests), 6h9 (allowlist rename), jrr
  (descriptor-registry seed, deferred), 94k (VFIO consumer-rig dossier),
  v9g (consumer-rig re-fencing), 2f9 (locked-dprc semantics), cwn
  (dpseci kernel singleton), ixr (dpio seat pricing), 4m0, 4nx, 5u1,
  9zr, dla, asm, qtk, flx (API-tightness ledger). Passes name the bead
  per leftover; a leftover with NO bead is a real finding.
  (5) Bead 0gc ("unlabeled dprc create_cont inexpressible by Label —
  DECIDE BEFORE 7.4") does not appear open: locate where the decision
  landed (7.4 shipped CreateContainer{flags:None} with no label) and
  confirm it is recorded, not silently absorbed.
  (6) Open user calls parked only in session memory (V-LINK-5 re-bless
  vs leave retired-inline; the 2 semantic PLAN_DRIFT re-blesses; the
  offload-tripwire hook reword; mise pin; restool sibling re-pin to
  d9fbfc6/lf-6.6.52): judge which need a durable repo/bead record vs
  stay user-tracked session state. Don't re-litigate the calls.
  (7) `Asserted<McPortal>` startup-witness claim (2.4: "5.1's McControl
  should hold Asserted as its startup witness") — confirm the shipped
  PortalMc actually holds it and the firmware assertion runs before any
  other command, including on the wire-primitive path.
  (8) The 8.2 fix chain landed THREE engine fixes under sitting pressure
  (557a9e8 child-leg draw count + aged-board fixture; c8e67b0 D1
  overcommit naming + drained-row decode; ca2551f rule-10 brackets):
  confirm each carries its offline regression pinned to the rev that
  exposed it (rev-6/rev-9/rev-10 pins), per the aged-board-fixture and
  vacuity rules — these are the self-application checks rule 6 demands.
  (9) The vacuity discipline (lah.30.6, d60f119): every suite grep has a
  preflight or a reasoned LIVE_ONLY tag, mutation-verified both ways;
  README "## Sitting vacuity" 3 rules; V-ROLLBACK-1 kill-class tags revs
  5–10. Confirm the lint executes in the floor (detectors-live-in-
  quality-floor rule) and covers ALL suites, not just V-ROLLBACK-1.
  (10) dpaa2-trace residence (ADR-0027): zero-dependency leaf below
  dpaa2-api; captures + attempts; the tee sits below the retry layer so
  N refusals + 1 answer journal as N+1 attempts / 1 capture (D18).
  Confirm the dependency direction and that no field joined Attempt
  without a consumer.
- Gates recorded green at each seal (commit bodies): quality-floor.sh
  end-to-end, per-crate cargo test counts, descriptor-ir regen no-diff,
  byte-differential conservation partition (Clean 90,609 / Chatter 8,504
  / Undecodable 1 / zero Diverged / UNCOVERED allowlist empty at 6.1 —
  counts moved as later encoders landed; the pinned sums at HEAD are the
  law). Pass 1 re-runs the offline set and records headline counts.
- The four spec deltas: `mc-portal-transport` (NEW capability, 143
  lines), `mc-backend` (125), `mbt-harness` (128), `provisioning-cli`
  (32). Every scenario claims an executing check — Pass 4 names it per
  scenario (fixture, lint, test, gate step, or banked sitting record).
- Out of scope: portal-carried-surface content (its own change/review;
  the held-destroy trio teb.9/.10/.11 resolved there); the
  portal-trace-conformance change (proposed, unimplemented); the
  interface-descriptor-ir tail commits (reviewed at its own archive);
  veil-backend-probe (bead uf1, in progress elsewhere); the banked
  capture corpora content (judged at their sittings); re-running board
  suites (offline verification only); push policy and the 6
  origin-divergent commits; `.beads.gate.lock`, `.claude/agents/`,
  `models/helpers/__pycache__/`, `tmp/` untracked entries (session
  tooling / user record); the beads Dolt sync mechanics; everything
  prior epic reviews already judged that this change did not touch.

## Passes

### Pass 1 — Residue, deferrals, and verify re-run
Agent: Explore (medium). Budget ~50k. Runs first; feeds the other four.
Re-run every offline verify obligation: `scripts/checks/quality-floor.sh`
end to end; `cargo test` workspace headline counts (name any non-green
suite); a second `sh scripts/checks/descriptor-ir.sh` proving export
idempotence (zero diff over data/); `pnpm openspec validate
mc-portal-backend`. Sweep the change-touched files for scaffolding:
`todo!`, `unimplemented!`, `dbg!`, `#[allow(dead_code)]`, commented-out
code, and stale wording predating the late rulings — any claim that
NotCarried "retires at 7.4" (superseded, protected item 3), any claim the
ledger is a markdown document (it is an IR resident), any remaining
"CmdId" spelling in prose, any text promising the create_args parser
(protected item 6). Confirm the one unsafe module claim: `grep -rn
"unsafe" crates/` resolves to portal.rs (and pre-existing sanctioned
sites only). Locate the ten pre-logged carries precisely (file:line or
bead id) and classify each. Confirm the epic added no unmarked
`ponytail:`-class simplification. Verify by `git status` that the tree is
clean apart from the named untracked entries, and classify carry 1's
untracked spec dir (diff it against the change delta and against what the
archive sync would produce).

### Pass 2 — Transport core soundness (hal + data)
Agent: software-architect. Budget ~80k. After Pass 1; parallel with 3/4/5.
Scope: `crates/dpaa2-hal/` entire (core/ frame, command, handle,
firmware, portal; families/; tests/ incl. trybuild witnesses),
`data/dpaa2/` ledger + error-corpus residents and their `_fixtures/`,
`scripts/checks/descriptor-ir.sh` growth. Mandates:
(a) **Closed vocabulary by construct**: a non-whitelisted command id is
unrepresentable outside the crate (Frame constructor fence, sealed
Family/Verb, the E0624/E0277 witnesses); the family_verbs! macro stays
one layer deep; the sweep enumeration is total (a verb cannot exist
unswept); api_version/chatter verbs are correctly table-resident rather
than family verbs (the dpio/dpcon/dpmcp idiom).
(b) **Codec purity and decode discipline (D2/D12)**: encode/decode pure,
stack-only, no allocation on the path; decoders read declared fields
only, keep unknown bits, decode_operands returns Option and never
guesses (14 fallible verbs); every encoder cites mc_v10 at the pinned
vendor tag; fixtures assert extracted fields against harvested bytes,
never whole response frames.
(c) **Typestate law**: Handle open-witness, &mut per command, !Clone,
consuming close returning the verdict (handle back on transport
refusal), Drop = leak auditor that sends NOTHING; the five compile-fail
witnesses still assert the stated errors; `Asserted` mintable only by
the exact-version read (carry 7).
(d) **Ledger + error-corpus integrity (D5/D14)**: schema refuses a
portal row without evidence, a version conflict, an unknown verb, a
missing row; the cargo checks re-derive rows from compiled sums (never
trusting the JSON); the end state is exactly 10 families portal /
tier-C restool; evidence ids on flip rows resolve to real banked
records; the error corpus is total over the errno domain, its five
divergence classes exhaustive, and the replay re-derives BOTH legs
(twin-side discipline) failing stale records both directions.
(e) **Errno judgment (D9)**: the static disambiguation is a pure
function over verb-type facts (Verb::REQUIRES capability mask,
sweep-re-derived); -EACCES/-EPERM collisions resolve only via proven
static facts; the ambiguous residue stays typed as both candidates.

### Pass 3 — Backend composition, policy parity, and harness machinery
Agent: software-architect. Budget ~90k. After Pass 1; parallel with 2/4/5.
Scope: `crates/dpaa2-mc/` (portal backend, engines + family plugs,
dispatch, wire legs, retry), `crates/dpaa2-api/` delta (wire-primitive
port, NotCarried, admission fixes), `crates/dpaa2-trace/`,
`crates/dpaa2-tools/` delta, `crates/dpaa2-verify/` (byte-differential,
livediff driver, teardown planner/walker, suite lints, batch renderer).
Mandates:
(a) **Engines + plugs (D13)**: composition lives in dpaa2-mc as fixed
engines over per-family trait plugs; sessions scoped per call, no token
caching; one family cannot borrow another's verbs; the three cited dpni
guards carried as policy; NotCarried surfaces exactly at the re-anchored
producers (protected item 3).
(b) **Dispatch + selection (D5/D6)**: verb-owner projection from the
transcribed const with the cfg(test) drift check; mixed family refuses;
the single global force-restool lever overrides everything; --southbound
is invocation-only (parse refusal on topology keys); the D8 route-names-
target law (a ledger-routed family is a fixpoint, never an un-flip).
(c) **Policy parity (D9/f59)**: the bounded busy retry carries to the
ioctl path; the startup probe rides the collision retry (the 8a8ddda fix
— bare open was rev4g's kill class); exhaustion surfaces the
restool-equivalent typed refusal.
(d) **Journal + trace (D10/D18, ADR-0027)**: dpaa2-trace is a
zero-dependency leaf; the tee sits below retry (N+1 attempts / 1
capture); Recording drains through CaptureSource after each successful
mutating verb; hal exposes bytes as a plain read with no observer seam.
(e) **Differential + teardown machinery (D7/D15/D16/D17/D19)**: the
byte-differ canonicalizes the token through the typed codec then diffs
full-width unmasked; the conservation partition is total with pinned
sums re-derived from compiled sums; the harness actuates ONLY the
wire-primitive port (no intent-port composites in suites); verdicts read
back alone, raw restool output in transcripts; teardown mints destroy
only from confirmed unbound state, nets the trace's own destroys (the
de7d9ef fix), and a failed unbind stops that ladder only; the
settle-window finding class distinct from divergence; the family-observe
differential (D19) non-vacuous where a resident exists and a named gap
where not.
(f) **Admission fixes under rule 6**: the three 8.2-era engine fixes
(child-leg draw, drained-row Counted(0), rule-10 static brackets) each
pinned by an offline regression citing its exposing rev, with the
aged-board fixture present and the converged-operand-re-admits fixpoint
pin live; Quint twins amended in lockstep (quint-is-the-spec — sum
shapes, not just traces), with only the one authorized trace re-frozen.

### Pass 4 — Spec/docs alignment
Agent: spec-align. Budget ~70k. After Pass 1; parallel with 2/3/5.
Scope: `openspec/changes/mc-portal-backend/{proposal,design,tasks}.md`,
the four spec deltas vs shipped code; `docs/adr/0027-*.md` (new),
ADR-0011/0024/0026 amendments, ADR-0004 untouched claim;
`docs/ROADMAP.md` row 10; `docs/baseline/mc-status.md`;
`docs/findings/mc-response-surface.md`; `data/README.md`. Verify every
scenario of the four deltas names its executing check and that check
exists and runs — name the fixture, lint, test, gate step, or banked
sitting record per scenario; for one-time proofs (board confirmations)
name the banked verdict row. Verify design.md is a coherent end-state
after the amendment trail: D13's NotCarried re-anchor (cacb061) vs D5's
text, the D16 rewrite, the 7.x order amendment in Open Questions
(settled, should read as answered), no surviving "retires at 7.4" or
md-ledger wording. Verify the ADRs are atemporal, cite stable IDs only
(no commit hashes — adr-no-commit-ids), and the ADR-0024 deferral
retirement + ADR-0011 decision-1 amendment match what shipped. Verify
tasks.md ticks tell one story (8.3's "COVERAGE rows this change
settles" = none, recorded; annotate-at-bank rule: any sealed task text
naming an overturned decision carries a supersession note). Verify
ROADMAP row 10 records the demotion honestly (tier-C still restool,
#13's scope intact). Disposition Pass 1's doc-side hits.

### Pass 5 — Campaign evidence integrity (board record)
Agent: software-architect. Budget ~70k. After Pass 1; parallel with 2/3/4.
Scope: `models/board/` delta — the 18 new suite rows, VERDICTS.json
entries, README ledger rows, stage-admission.sh, harness-lib.sh, the
committed batch suites, the ledger flip rows' evidence ids in
`data/dpaa2/lx2160a/`. Mandates:
(a) **Five-signal honesty per family**: for each of the ten flips, walk
the ledger row's evidence ids to real artifacts — offline byte-diff,
decode fixtures, error rows where the family has them, the banked
sitting verdict, the flip commit. Name any signal satisfied only by
prose. get_res_ids is the blessed exception (protected item 7).
(b) **Verdict re-derivation**: banked verdicts carry what the twin-side
discipline needs (source hashes, diff --id keying); the recorded
re-derivations (main loop re-derived every sitting verdict offline) are
reproducible in principle from the committed records — spot-check one
flip family and V-MVP-1.
(c) **Scripted-operator rule**: every operator act in the 8.2 chain is a
committed script archiving its record (stage-admission.sh the first
instance); no manual command lists survive as the record of what ran.
(d) **Vacuity discipline reach** (carry 9): the every_suite_grep lint
runs in the floor, covers all suites, and the LIVE_ONLY reasons are
real; kill-class tags on V-ROLLBACK-1 revs 5–10 match the recorded
history (staging/finding/race/race/finding/voice).
(e) **Named unknowns stay unknowns**: V-CONTENTION-1 renders as
unknown-with-trigger (never a pass); DPCON-I3, the dpdmux-counters gap,
and the dpseci nonzero-options capture stay named deferrals where
recorded; the ADR-0024 retirement cites rev 11, not an earlier short
witness.

## Ordering

1 → {2, 3, 4, 5 concurrent} → synthesis. Pass 1's classification feeds
all four: 2/3 judge code/data hits, 4 dispositions doc hits, 5 judges
board-record hits.

## Report schema (every pass; include verbatim in each pass prompt)

One finding per row, no essays:
**ID** (PASSn-Fm) · **file:line** (absolute) · **category** (stale / dead /
duplicate / constraint-hole / equivalence-break / guard-drift / leak —
logic on the wrong side of the sans-io or authored/generated seam /
doc-drift / simplify) · **superseded-by** (task number, bead comment, or
commit that made it stale — MANDATORY for stale claims; a staleness claim
without a superseding event is dropped) · **severity** (breaks-a-claim /
misleads-a-reader / carries-cost) · **disposition** (delete / amend /
fold / new ADR note / follow-up bead) · **verification** (exact
grep/command/test confirming the fix).
Duplication findings cite BOTH sites (file:line pairs) and state the fold
mechanism plus readability cost in one line — remembering the protected
deliberate shapes (hand-authored restool arms beside macro-generated
portal arms, the batch renderer's scoped argv duplication under its
cross-rendering guard, the per-family encoder repetition that keeps
mc_v10 citation anchors).
Fixed footer: what was read, what was deliberately not read, open
questions.

## Synthesis mandate (change-judge, ~60k)

Deduplicate and rank findings across passes (1 and 4 share doc-side hits;
2 and 3 share the hal/mc seam; 3 and 5 share the harness/board seam);
drop unanchored staleness claims and any finding that "fixes" a protected
decision (the twenty-five grounding items and everything prior reviews
protected); deliver:
1. The merged findings ledger, most severe first, with dispositions —
   the ten pre-logged carries MUST each appear with a final disposition
   (confirmed-fix-worthy → bead shape, or recorded-acceptable → where
   recorded).
2. A verdict on the core promise: is restool out of the execution path
   for the ten gated families with the closed vocabulary unrepresentable
   outside the whitelist, unsafe confined, every flip an authored ledger
   row citing evidence that resolves, and the incident lever a real
   rollback — yes or no, evidence rows.
3. A verdict on equivalence honesty: did every family pass a five-signal
   gate whose artifacts exist; are the recorded divergences directional
   records rather than silent gaps; do the rule-6 self-application
   checks (fixpoint pins, twin-side re-derivation, conservation sums)
   actually execute at HEAD — yes or no, evidence rows.
4. Proposed follow-up work as bead-shaped items (title + why +
   acceptance) for a just-in-time openspec change — the review itself
   changes nothing. Candidates to judge, not rubber-stamp: carry 6's
   memory-only user calls; any constraint hole Pass 2 finds; whether the
   V-MVP-1 full-portal run deserves a repeatable offline replay check;
   the untracked base-spec directory's disposition; any evidence id that
   does not resolve.
No guidelines deliverable. At most nominate a rule amendment if a finding
shows an existing rule failed to prevent a defect (candidates: the 8.2
chain burned revs 7/8 on a structural race before the ordering hook — is
there a reusable pre-sitting race-determinism check beyond the README
rule; the rev-6 draw-count defect shipped through sealed groups with
green gates — judge whether the aged-board-fixture rule's scope should
have caught it earlier).

## Budgets

P1 50k · P2 80k · P3 90k · P4 70k · P5 70k · synthesis 60k ≈ 420k total
across 5 pass agents + judge. A pass exceeding ~1.5x its budget stops
and reports partial.
