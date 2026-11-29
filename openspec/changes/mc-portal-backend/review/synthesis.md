# Synthesis: mc-portal-backend epic review (HEAD 4fb1195, 2026-11-28)

Five passes, 21 raw findings, deduplicated to 13. Zero findings dropped for missing superseded-by (every staleness claim carried its superseding event) and zero findings re-litigated a protected decision — the passes were disciplined. Pass agreement is high: the two load-bearing defects (firmware assertion, gitignored test fixtures) were independently confirmed by two passes each.

## 1. Merged findings ledger (most severe first)

### Breaks-a-claim

**F-A — The firmware assertion never runs on the shipped portal path** (PASS1-F1 = PASS3-F2 = PASS4-F5)
- crates/dpaa2-mc/src/portal_backend.rs:518-541 vs openspec/changes/mc-portal-backend/specs/mc-portal-transport/spec.md:80-89.
- `PortalMc::open` drops the probe `McPortal::open` result unread, `HeldCapabilities::read` (:534) is the capability self-read not the version assertion, and `ReopeningPortal::carry` (:455-464) opens per command with no version gate. `Asserted` is minted only in hal tests and the sweep; `grep -rn Asserted crates/dpaa2-mc crates/dpaa2-tools` is empty. The spec delta's "read the firmware version before carrying any other command" is witnessed only at hal level (firmware.rs:219). Blast radius: a firmware the codec was not built for can be driven without refusal — the one startup safety gate the typestate design exists to provide is unplugged on the production path. It does NOT re-admit restool or weaken the closed vocabulary.
- Disposition: follow-up bead B1 (wrap the carrier in `Asserted::new` once per backend seat in `PortalMc::open`, or re-scope the spec claim to hal level — spec and code must agree before archive).

**F-B — Three rule-6 regression pins compile against gitignored files** (PASS1-F2 = PASS3-F3)
- crates/dpaa2-tools/tests/vrollback1_intents.rs:616,617,661,662 `include_str!("../../../results/V-ROLLBACK-1-rev10/…")`; `.gitignore:14 /results`; added by ca2551f.
- On a fresh clone `cargo test` and `cargo clippy --tests` fail to compile, taking down not just the rev-10 pin but the rev-6 and rev-9 pins in the same binary — all three 8.2-era self-application checks. The green gates at HEAD are machine-local green.
- Disposition: amend now (commit the four captures as tracked fixtures); bead B2 adds the mechanized guard (floor lint: every `include_str!/include_bytes!` target is git-tracked).

**F-C — `openspec validate mc-portal-backend` fails, blocking archive** (PASS1-F3 = PASS4-F2)
- specs/mc-portal-transport/spec.md:12, mc-backend/spec.md:70, provisioning-cli/spec.md:23 — three "must contain SHALL or MUST" errors despite SHALL appearing later in each body; trigger unconfirmed (run `openspec show mc-portal-backend --json --deltas-only`). Three base-spec failures (capacity-census/reconciler/rollback) are pre-existing, separate bead.
- Disposition: amend wording until validate exits 0 (B3); pre-existing base failures to their own bead.

**F-D — Campaign banks carry `"archive": null`; two ADRs cite machine-local `results/` paths** (PASS5-F1 ⊃ PASS4-F4)
- models/board/VERDICTS.json:1033,1046,1059,1346,1529 (every campaign-era bank) + docs/adr/0024-…:85 and docs/adr/0011-…:61-63. The flip transcripts are committed so the ten flips stand regardless; the batch sittings (V-MVP-1 rev 7, V-ROLLBACK-1 rev 11, stage-admission legs) have no durable raw-record pointer, and the ADR citations break both adr-no-commit-ids-class stability and protected item 21's own stamping convention. Nulls begin pre-campaign (2026-10-18); fix scoped to unstamped banks without re-litigating prior reviews.
- Disposition: bead B4 (tar to ~/dpaa2-board-evidence, stamp paths, re-point ADR citations at bank ids; see also the V-MVP-1 replay judgment in section 4).

### Misleads-a-reader

**F-E — Vacuity lint reach: one suite, and never in the floor** (PASS1-F4 = PASS5-F3)
- crates/dpaa2-tools/tests/vrollback1_intents.rs:827 reads only V-ROLLBACK-1.sh; models/board/README.md:187 claims "every suite"; quality-floor.sh never runs `cargo test`, so carry 9's "executes in the floor" fails even for the covered suite. The lint itself is mutation-tight both ways — good bones, wrong reach.
- Disposition: bead B5 (generalize over every suite with a preflight AND add a floor lane, or scope the README claim).

**F-F — Nested portal retry layers compound to 25 opens while the typed refusal reports attempts: 5** (PASS3-F1)
- crates/dpaa2-mc/src/portal_backend.rs:461 under :389-396; restool leg does exactly 5 (restool.rs:1636-1644). D9 "shared bounds" parity holds per layer, not in composition; no test pins the compound bound. Spot-check: no blessing found in the repo or the beads export (grep for the compound bound in .beads/interactions.jsonl: empty) — Pass 3's open question stays open on session records only.
- Disposition: bead B6 — ask the user whether a sitting record blesses it; then either document the product bound as deliberate (two distinct hazards) and make `PortalBusy.attempts` honest, or hoist the open retry under one bound. Either way add the compound-bound unit test.

**F-G — EACCES arm reads as a bare contradiction of the hal type it consumes** (PASS2-F3) — crates/dpaa2-mc/src/portal_judgment.rs:136. Amend: one comment citing D9 and the whitelist-sweep proof.

**F-H — Stale create_args sentence** (PASS1-F5 = PASS4-F1, superseded-by lah.22.3 wont-do) — design.md:334. Amend: append the supersession note.

**F-I — stage-admission.sh:55 still says "Board validation is pending"** (PASS5-F2, superseded-by the V-MVP-1 rev-7 bank). Amend header.

### Carries-cost

**F-J — Untracked `openspec/specs/mc-portal-transport/` is a premature archive-sync output** (PASS1-F6 = PASS4-F3 = carry 1) — content substantively identical to what archive regenerates; tracked siblings were written and restored at 19:31:42. Delete before archive; do not short-circuit /opsx:archive's own delta-vs-base sync. Verify `git status --short openspec/specs` empty.

**F-K — `Frame::set_param_u8/u16/u32` are `pub`** (PASS2-F1) — crates/dpaa2-hal/src/core/frame.rs:222-234. Command id stays fenced; D12's "typed codec is the only encoder" narrows to by-convention for bodies. Tighten to `pub(crate)` and log on bead flx (southbound API-tightness ledger). No caller outside hal today.

**F-L — get_res_ids owed-evidence rows cite mutable files by line** (PASS2-F2) — data/dpaa2/lx2160a/ledger.cue:242-261; the existence+line-count check cannot catch a silent re-point. Fold into bead djr (rows retire when the 0x15c instance capture lands); interim: anchor by test name.

**F-M — whitelist_sweep.rs api_version recorder pasted 9×** (PASS2-F4) — fold optional, ride the next sweep touch. Lowest priority; totality already count-pinned.

### Dropped / not findings
Nothing re-litigated the 25 protected decisions. Pass-confirmed non-findings stay where recorded: the seven-vs-five trybuild witnesses (recorded absorption, not drift), the 15/16 authored errno rows (header-recorded, D14-consistent), the six `suite:"transcript"` verdict internals (item 12), livediff intent-port probes (bead-cited carve-outs; see D16 doc amend below), the `#[allow(dead_code)]` test-module idiom, the marked ponytail sites.

## 2. Verdict — core promise: **YES, with one broken startup claim (F-A)**

| Claim | Evidence | Holds |
|---|---|---|
| restool out of the execution path for the ten families | `LEDGER_PROJECTION` pins exactly 10 portal families (dispatch.rs:39-50) with two-sided drift check (:679-694); tier-C restool by design; rescan rides restool outside the ledger always | yes |
| Closed vocabulary unrepresentable outside the whitelist | `Frame::command` pub(crate) + E0624/E0277 witnesses; family_verbs! one layer deep, mandatory decode arm; sweep total over 56+11+9+1 with negative control; `Rerender::Rendered` never yields a sendable Frame | yes |
| unsafe confined | single unsafe block at crates/dpaa2-hal/src/core/portal.rs:145 under scoped allow + SAFETY; workspace forbid | yes |
| Every flip an authored ledger row citing evidence that resolves | Pass 5 walked all ten: zero dangling ids, resolution mechanized in descriptor-ir.sh step 5 (floor-green), content spot-checks match byte-for-byte; get_res_ids the blessed exception with its owed trio resolving | yes |
| Incident lever a real rollback | `the_lever_sends_every_method_to_restool` (dispatch.rs:1284); D8 fixpoint route tests; forced-run CLI snapshot | yes |
| Startup version gate | **No** — F-A: no path from PortalMc sends GET_VERSION | **no** |

The one failed row does not readmit restool or open the vocabulary; it is a missing safety interlock on an otherwise-sound shipped path. It must be closed (code or spec re-scope) before archive.

## 3. Verdict — equivalence honesty: **YES at HEAD on this machine; durability qualified by F-B and F-D**

| Claim | Evidence | Holds |
|---|---|---|
| Five-signal gate per family, artifacts exist | Pass 5's per-family table: all ten resolve (dpsw/dpdmux/dprc with named, honest caveats); no signal satisfied only by prose | yes |
| Divergences directional, never silent | D14 replay re-derives BOTH legs and fails stale records both directions + misclassification (error_surface.rs:374-405); dpdmux counters gap machine-recorded in the transcript `gaps` field; V-CONTENTION-1 renders unknown-with-trigger, no VERDICTS entry | yes |
| Fixpoint pins execute at HEAD | admission_oracle.rs:127-142 + aged-board fixpoint vrollback1_intents.rs:675; cargo test 1,593/0/0 green | yes |
| Twin-side re-derivation executes | error_surface.rs + capture_corpus `check_uncovered` both-directions; dpio spot-check re-derivable from committed records alone (fnv1a64 matches across transcript/leaf/bank) | yes |
| Conservation sums execute | pinned totals re-derived from compiled rerenders: 39 files / 101,107 commands / zero diverged / UNCOVERED exactly {dprc.get_res_ids} | yes |
| …on a fresh clone | **No** — F-B breaks the build of the binary holding all three 8.2 pins; the batch sittings' hashed sources are machine-local (F-D) | **qualified** |

## 4. Ten carries — final dispositions

| # | Disposition |
|---|---|
| 1 | Confirmed-fix-worthy → F-J: delete the untracked dir before archive. |
| 2 | Recorded-acceptable: lah has nothing else riding it; main loop closes at archive. |
| 3 | Confirmed-fix-worthy (trivial, main-loop act): close b70 with reason "gate satisfied 2026-11-06, delivered 4fb1195". |
| 4 | Recorded-acceptable: all 19 named beads resolve; the four bead-less leftovers became F-A/F-B/F-C/F-E. |
| 5 | Recorded-acceptable: 0gc closed with the ruling; shipped as `CreateContainer(pub u32, pub Option<Label>)` (dprc.rs:714-715). |
| 6 | Mixed. V-LINK-5: durable (board_artifacts.rs:167-177), recorded-acceptable. Semantic re-blesses: **resolved by spot-check** — at HEAD `PLAN_DRIFT = ["V-LINK-5"]` only, V-DPCI-1/V-DPRC-1 drift is nonexistent (byte-identity regen test green), so the brief's "12 drifted plans / 2 semantic" was session-state, not HEAD; one user confirmation that the call is moot, else bead B7. restool pin: recorded in data/_fixtures/accept.cue:13-14, acceptable. Tripwire reword + mise: stay user-tracked. |
| 7 | Confirmed-fix-worthy → F-A / bead B1. |
| 8 | Recorded-acceptable in content (all three pins present, twin amended in sum shape), durability broken by F-B. |
| 9 | Confirmed-fix-worthy → F-E / bead B5. |
| 10 | Recorded-acceptable: zero-dep leaf verified; tee below retry pinned (N+1/1 test at portal_backend.rs:2297-2343); every Attempt field consumed. |

## 5. Proposed follow-up beads (for a just-in-time openspec change)

- **B1 — PortalMc mints Asserted at open.** Why: the spec's startup-assertion requirement is unexecuted on the shipped path (F-A). Acceptance: `grep -rn Asserted crates/dpaa2-mc/src` non-empty; a PortalMc test where a mismatched GET_VERSION makes open refuse with zero further frames carried; the wire-primitive path inherits the gate; spec delta and code agree.
- **B2 — Rule-6 pins build from tracked fixtures; the floor guards include targets.** Why: F-B silently breaks all three 8.2 regression pins on a fresh clone. Acceptance: the four rev-10 captures committed; `git ls-files` covers every include_str!/include_bytes! target under crates/ (mechanized as a floor lint); `cargo test -p dpaa2-tools` green in a fresh `git worktree`.
- **B3 — Validate green before archive.** Why: F-C blocks /opsx:archive. Acceptance: `pnpm openspec validate mc-portal-backend` exits 0; the three pre-existing base-spec failures filed as their own bead.
- **B4 — Campaign evidence archived and stamped; V-MVP-1 gains a committed transcript.** Why: F-D; and judging the V-MVP-1 replay candidate — yes, it deserves the same offline re-derivation path the flips have: the flips are re-derivable from committed transcripts, V-MVP-1 (the full-portal proof) is not. Acceptance: tarball in ~/dpaa2-board-evidence; no campaign-era `"archive": null`; ADR-0024/0011 cite bank ids not results/ paths; the V-MVP-1 rev-7 transcript committed with its fnv1a64 matching the bank, re-derivable offline like dpio's.
- **B5 — Vacuity lint covers every preflighted suite and runs in a floor lane.** Why: F-E; the README promise exceeds the guard. Acceptance: mutation both ways on a non-V-ROLLBACK suite fails the floor (unnamed `grep -q` added to V-MVP-1.sh fails; removed LIVE_ONLY entry fails).
- **B6 — Compound portal retry bound ruled, documented, and tested.** Why: F-F; 25 opens vs reported attempts:5 understates what ran and no record blesses it. Acceptance: a ruling recorded (bless or hoist); `PortalBusy.attempts` counts what ran; a unit test under the full `Retrying<Teed<ReopeningPortal>>` stack pins the total open count.
- **B7 (conditional) — PLAN_DRIFT semantic re-bless record.** Only if the user says the call is still live; at HEAD there is no observable drift (section 4, carry 6).
- **Amendment-only riders** (no separate beads; ride archive prep or named existing beads): F-G comment, F-H/F-I stale sentences, F-J deletion, F-K visibility + flx entry, F-L interim anchor on djr, F-M optional fold, and a one-sentence D16 carve-out in design.md naming the lah.28.1/R-3.3-2 intent-port probe exception (Pass 3 OQ3 — the absolute wording is the only remaining D16/code gap).

## 6. Rule amendment nominations (both earned by defects that shipped through green gates)

1. **Aged-board fixture scope.** The rev-6 draw-count defect shipped through sealed groups because admission-path unit tests ran only pristine-inventory fixtures; the aged-board fixture arrived post-hoc (557a9e8). Amend the rule's scope: any admission/pricing judgment suite MUST include at least one non-pristine (aged-board) fixture from its first seal, not from its first board kill. Cheap, mechanical, would have caught rev 6 offline.
2. **Pre-sitting race-determinism check for batch suites.** Revs 7/8 burned two sittings on one structural-race class before the ordering hook landed — the stop-after-repeated-same-class-kills rule fired only after the second kill. Nominate: a batch suite with ordering-sensitive steps passes an offline step-order determinism lint (shellcheck-suite lane) before its FIRST sitting. Weaker claim than 1 (the race class may not lint mechanically); worth proposing, user judges feasibility.

## 7. Open questions — resolved vs genuinely open

Resolved here: the 12-drifted-plans discrepancy (HEAD has exactly one, spot-checked at board_artifacts.rs:167-177; brief was session-state); Pass 2's fallible-verb count (mechanism confirmed, exact count immaterial); Pass 3's TimedOut catch-all (fold one line into c76 when it executes); Pass 4's observe-leg legibility (Pass 5 answered: gaps machine-recorded); Pass 5's `revision:1` internals (same --id artifact item 12 covers; optional one line on lah.27.26).

Genuinely open (user-facing): (1) who ran the 19:29 archive sync — disposition unchanged either way; (2) whether validate ever passed at a seal or a CLI upgrade tightened the SHALL check — fix regardless; (3) whether an archive-stamp policy ruling exists in session/bd records for the pre-campaign nulls — B4 is scoped to campaign banks so it proceeds either way; (4) whether a session record blesses the compound retry bound (B6 asks first); (5) carry-6 moot-or-live for the two semantic re-blesses (B7 conditional); (6) hash-level flip-commit confirmation (read-only pass; README titles match the brief's sequence — verify by title per the brief's own rule).

**Bottom line for the shepherding change:** close F-A, F-B, F-C, and F-J before /opsx:archive (they gate it or poison a fresh clone); B4–B6 and the amendment riders land in the follow-up change; the campaign's substance — ten honest flips with resolving evidence, a real lever, and live self-application checks — stands.
