# Synthesis — object-mutations epic review

## 1. Findings ledger (most severe first)

| ID(s) | What | Severity | Final disposition |
|---|---|---|---|
| PASS3-F2 | Two cli-command-tree delta scenarios ("A synonym is refused", "A deletion synonym is refused", `openspec/changes/object-mutations/specs/cli-command-tree/spec.md:11-18`) have no check that types the literal command; coverage is indirect (table closure + top-level unrecognized-subcommand). | breaks-a-claim | fix-in-change (item 4.2.3). Decided per project rule 5: the spec is a Gherkin behavioral test, so the scenario's command is typed once. |
| PASS2-F4 / CARRY-1(2) | `EdgeConnectOperands` has public fields (`mutation/edge.rs:33-40`); a dpci self-pair is representable by struct literal, `OtherEnd::new` checks an object the type then forgets, and the CLI couples check to operands with an `expect` (`object/families/dpci.rs:167-171`). Breaks D1/D3's "operands exist only for an admitted pair" for the edge form. | breaks-a-claim (a stated design invariant is not enforced by type) | fix-in-change (item 4.2.1): private fields + constructor mirroring `ConnectOperands::new`. |
| CARRY-4 | design.md:430-431 lists "no test counts the acts" for connect-on-plugged; an offline test on the fake closes it at small cost (fake gains a `plug_dpni:` audit entry beside `plug_dpsw:`/`plug_dpdmux:`, `fake.rs:1455-1459`). | carries-cost | fix-in-change (item 4.2.2): fake edit + no-second-assign test + strike the sentence from the gap list. Sweep entries (CARRY-4a, six lines): all rightly gaps, no fix. |
| CARRY-2 | Four passages state overturned decisions with no bracketed note: proposal.md:34-36, :38-41, :58-62; design.md:3-9. Superseded by R49-R52, tasks 1.1-1.1.4, 3.5.2, 1.1.2, 3.9.1. | misleads-a-reader | fix-in-change (item 4.2.4, markdown-only): one `[SUPERSEDED — …]` note per passage in the existing design.md:313 style. |
| PASS3-F1 / part of CARRY-6 | The ADDED object-commands never-prompt clause (spec.md:299-300) duplicates the base cli-command-tree law (base:117-123). | carries-cost | fix-in-change (item 4.2.4): trim the overlapping clause from the delta; scenarios untouched; validate --strict stays valid. |
| PASS4-F1 | design.md:447 ("cannot show a dpdbg create in a child") omits that no verb can ask it (`mutation/command.rs:365-370` refuses first). | misleads-a-reader | fix-in-change (item 4.2.4): add the clause. |
| CARRY-8 | Ledger row (models/board/README.md:114) records the lead and the no-re-sit condition; finding 52 (docs/upstream/findings.md:451-497) records neither the open question nor the condition. | misleads-a-reader | fix-in-change (item 4.2.4): one upstream-readable sentence in finding 52 naming the open question; the no-re-sit condition stays in the ledger row only. Ownership surfaced to the user (section 9), not decided. |
| PASS2-F5 | `peer_of` (`object/verbs.rs:497-503`) holds the dpmac-or-dpni constraint with a silent `_ =>` catch-all 20 lines from the parser that enforces it; a drifted parser hands the library a wrong peer without refusal. | carries-cost | fix-in-change (item 4.2.1, grouped with PASS2-F4: same connect-path hardening, one parcel). |
| PASS2-F3 | A third run-scoped-fact debt design.md does not list: the holder is re-derived by a full root-plus-children listing walk per act AND per check (`mutation/command.rs:128-159`, five walk sites), straining D2's fixed-read claim. | carries-cost | drop-to bead 4g87 (protected item 1 routes a third debt of this kind there). |
| PASS2-F1 | Frontend `created_standing` (`object/read_back.rs:178-210`) issues a third read and rewrites the verdict's `after` payload when a create partially fails; the library could hand the object itself. Verdict case unchanged; D2-adjacent. | carries-cost | drop-to bead 4g87, pending the beads check in section 9 (a ruling in R100-R139 may bless it). |
| PASS1-F3 + PASS2-F2 | Frontend defaults come from the adapter crate (`object/families/dpio.rs:12`, `dpcon.rs:12`); the mutation's bind check calls `dpaa2_mc::probe::observe_bind_probe` (`mutation/families/dpni.rs:17`). Same class as the flx layering entry, which names neither. | carries-cost | drop-to bead flx (primary) + one inherited fact each on 4g87. |
| PASS1-F4 | Floor runs `cargo doc` without `-D warnings` while CI sets `RUSTDOCFLAGS: -D warnings`; two dpaa2-mc `redundant_explicit_links` warnings pass the floor. Likely pre-date this change. | carries-cost | drop-to bead flx. |
| PASS1-F1 | flx entry "nested-cli 6.3.1" describes runner output this change already fixed ('fix(mc): a failed restool run says its exit code in plain words'). | misleads-a-reader | amend bead flx with a done line. |
| PASS1-F2 | t4s `Acting` retirement condition names one user group; three exist (engine wire primitives, object verbs, adapter pool/populate). | misleads-a-reader | amend bead t4s. |

## 2. The nine carries

1. **Structure calls of 3.5.1** — all five judged SOUND by Pass 2 (admit-before-plugs mirrors the interface form; `PairEnd` is layer-consistent; fake hooks typed; one constructor family with `create_on_the_wire` the single justified second sender). The one defect is `OtherEnd` not binding its check to the operands = PASS2-F4, fix-in-change. `PairEnd` promotion is a 4g87 fact.
2. **Overturned proposal text** — fix-in-change, markdown-only (item 4.2.4): four passages, each gets a supersession note. Nothing else in design.md states an overturned decision.
3. **Operator-facing text** — no fix. Pass 3 verified every sentence against code and the catalogue voice rules; none wrong, none jargon.
4. **No-assign gap** — fix-in-change (item 4.2.2). The six fake-difference sweep entries are rightly gaps.
5. **Self-application** — no row missing (Pass 4 table covers all six judgments). One fact to 4g87: the boot-only plug rule is Rust-side policy over modeled facts, a candidate law if typed-orchestration grows an orchestration model.
6. **Archive readiness** — ready with one amendment: PASS3-F1 trim. All four MODIFIED requirements restate whole bodies against matching base headers; the 8 ADDED duplicate no base SHALL except the never-prompt clause.
7. **Ledger beads true in source** — confirmed by Pass 1 entry by entry; two amendments owed (PASS1-F1, PASS1-F2) and two extensions (PASS1-F3, PASS2-F2).
8. **V-DPSW-5 probe lead** — the ledger row records lead and no-re-sit condition; finding 52 gets one sentence (item 4.2.4). Owner is the user's call (section 9).
9. **restool promise** — HOLDS. Pass 3's act-by-act table maps every ls-main restool command to a dpaa2ctl carrier; `dprc sync` is a user-accepted recorded gap whose act rides `intent apply` and is made unnecessary per-act by the read-back check (V-OBJECT-1 banked); the pool-family unbind gap is a sysfs write, not restool. No fix.

## 3. Verdict: core promise — **Yes**

| Evidence |
|---|
| Every library-carried mutating act is a verb: family-table equality test with no ignore (pass1, `tests/object/table.rs:155`); every family a row of one of three forms (PASS2 mandate b). |
| A verb is a checked library mutation with a typed verdict: every act wrapped in `Accepted`, consumed by exactly one of check/left_to_the_verdict/not_readable; one production `not_readable` = the container lock (PASS2 mandate c). |
| Frontend holds no act, order or judgment: PASS2 mandate a held; the one exception found (PASS2-F1) re-reads a payload only, never changes the verdict case, and is routed to 4g87. |
| No operator act needs restool: carry 9 table (pass3), V-OBJECT-1 200/200 banked. |
| Residual type holes (PASS2-F4, PASS2-F5) are enforcement gaps, not behavior breaks; both are fix-in-change. |

## 4. Verdict: structure law — **Yes**, conditional on item 4.2.1

| Evidence |
|---|
| One form per shape, no second copy, shared helpers only in the two named homes (PASS2 mandate b). |
| Laws called, never restated, on both sides (PASS2 mandate d; model twins anchored, `family.rs:113-168`). |
| Every judgment has model statement, Rust twin, fixpoint test and replay re-derivation (carry 5 table, pass4; mutation verdict replays 22 frozen traces, all 6 cases, all 7 verbs). |
| The condition: PASS2-F4 — the edge form's "unrepresentable invalid pair" claim is not yet enforced by construction. |

## 5. Verdict: archive readiness — **Yes**, after the markdown amendments

| Evidence |
|---|
| `openspec validate --strict` valid; four MODIFIED bodies are whole-requirement restatements against matching base headers (carry 6, pass3). |
| One duplicate SHALL to trim (PASS3-F1); four supersession notes owed (carry 2); one gap-list clause (PASS4-F1) and one gap strike (after 4.2.2). |
| Gap list otherwise agrees with the ledger row line by line (PASS4 mandate f); ADRs atemporal with stable ids (the dated status line is convention, section 8). |

## 6. Fix-in-change work, in dependency order

All beads are children of epic zkxr; lines go under tasks.md 4.2.

**4.2.1 — A connect takes only operands the family admitted** (PASS2-F4 + PASS2-F5, grouped: one parcel, same connect seam). Code parcel, small.
- Why: a self-pair is representable by struct literal and a drifted parser would hand the library a wrong peer silently; the design says neither can happen.
- Acceptance: `EdgeConnectOperands` fields private, constructor mirrors `ConnectOperands::new` and builds `OtherEnd` itself; the CLI `expect` in `object/families/dpci.rs` is gone; `peer_of` matches `Family::Dpni` explicitly or takes a parser-proven type; same-end unit test builds only through the constructor.
- Fold into: the unsealed commit that landed task 3.5's edge form (by title in the span log).

**4.2.2 — The fake counts plugs, so a connect on a plugged interface proves it issues no assign** (CARRY-4). Code parcel, small-medium.
- Why: the only gap an offline test can close stays on the board list; standing rule 7 says it must not.
- Acceptance: `dprc_assign`'s plugged branch pushes `plug_dpni:{object}` beside the existing audit entries; a dpsw-family test asserts zero assigns on an already-plugged peer and exactly one on an unplugged sibling; design.md's sentence struck; refusal-path tests stay green.
- Fold into: the unsealed commit that widened the fake hooks (task 3.5.x), else a standalone test commit.

**4.2.3 — A typed synonym is refused on the record** (PASS3-F2). Code parcel (test fixtures only), small.
- Why: two delta scenarios name commands no check ever types; rule 5 reads the spec as Gherkin.
- Acceptance: trycmd cases for `object dpni ls` and `object dpni delete` assert exit 2 and the unrecognized-subcommand sentence; green under the cli-contract lane.
- Fold into: the unsealed commit that landed the object command-tree tests, else a new test(cli) commit.

**4.2.4 — The change's documents say what landed** (CARRY-2 + PASS3-F1 + PASS4-F1 + CARRY-8 sentence, grouped: one markdown-only bead, no code agent). Small.
- Why: four passages state overturned decisions unannotated; a delta restates a base law; a gap entry and finding 52 understate what is known.
- Acceptance: `grep -n 'SUPERSEDED' proposal.md` hits the three passages and design.md's Context; the never-prompt clause appears once across delta and base; design.md:447 carries the no-verb clause; finding 52 carries the open-question sentence; `openspec validate --strict` stays valid.
- Fold into: supersession notes → 'docs(spec): object-mutations takes the rulings made at apply'; finding-52 sentence → 'docs: the object commands' gaps and the roadmap rows are recorded'; the delta trim → the commit that added the object-commands delta.

Plus two bead amendments the main loop does directly (no parcel): PASS1-F1 and PASS1-F2, text in section 7.

## 7. Facts dropped to beads (exact one-line appends)

**Bead 4g87 (typed-orchestration grilling inherits):**
- "Third run-scoped-fact debt: the holder of an object is re-derived by a full root-plus-children listing walk per act and per check (mutation/command.rs holding/holding_one, five call sites); the run value carries the holder beside the root, and a count-the-reads test on the fake pins the fixed read budget per verb."
- "created_standing (dpaa2-cli object/read_back.rs) re-reads a partially-failed create's object in the frontend because the library drops it from read_after; when the run value owns the reads, the library hands the error-named object to read_after and created_standing is deleted." (pending the R100-R139 check, section 9)
- "Frontend option defaults default_dpio_cfg and dpcon_default_priorities come from dpaa2-mc; when adapters hold single commands only, the defaults land in the library's types (D3)."
- "PairEnd (mutation/families/dpci.rs) is a mutation-local dpci name; promotion to the domain model is this change's call."
- "The boot-only plug rule of task 3.10 exists only as Rust policy over modeled facts; if an orchestration model with family payloads is grown, the rule is a candidate law."

**Bead flx:**
- "Done: the runner now prints 'failed with exit code 1' ('fix(mc): a failed restool run says its exit code in plain words', object-mutations 4.1, R166); the nested-cli 6.3.1 entry is closed."
- "Layering entry extension: dpaa2_mc::probe::observe_bind_probe is called by the library mutation's bind check (orchestration/mutation/families/dpni.rs); the backend-generic helper belongs beside the library's checks."
- "Pool/populate entry extension: dpaa2-cli object/families/dpio.rs and dpcon.rs take defaults from dpaa2_mc::pool (default_dpio_cfg, dpcon_default_priorities); the entry's caller list named only the engine."
- "The floor runs cargo doc without -D warnings while CI sets RUSTDOCFLAGS=-D warnings; two dpaa2-mc redundant_explicit_links warnings pass the floor — remove the links and give the floor the CI flag."

**Bead t4s:**
- "Acting has three user groups, not one: the engine's wire primitives, the object verbs (orchestration/mutation), and the adapter's pool and populate passes; retirement waits on all three — cross-reference bead 4g87, which does not mention Acting."

## 8. Dropped findings and why

- Pass 3 open question 1 (ADR-0003 status-line date): dropped — existing convention, not a defect. Spot-checked: ADR-0003's own status line already carries two earlier dated amendments (docs/adr/0003-…:3-5) and ADR-0015 carries three; the date is the amendment's own date in an established status-line style, not a citation of a change by date.
- Pass 3 open question 3 (bare `dpsw.0` as a connect second endpoint): resolved, no finding. Spot-checked: the peer parser refuses any bare object that is not dpmac or dpni in one branch (crates/dpaa2-cli/src/object/verbs.rs:485-491), and the `dpbp.1` case (tests/object/families/dpni.rs:559-565) exercises exactly that branch; a `dpsw.0` case would be a second sample of the same refusal.
- No pass finding attacked a protected decision, so nothing was dropped on that ground; PASS2-F3 is routed to 4g87 exactly as protected item 1 prescribes, and carry 9's rescan and pool-unbind gaps stay recorded per protected item 7.
- No staleness claim lacked a superseding event (PASS1-F1 and PASS1-F2 both cite theirs).

## 9. Decisions for the user

1. **Carry 8 owner:** who owns attacking the failed interface-driver probe offline (the lead behind both V-DPSW-5 Oopses)? The ledger row and the amended finding 52 hold the record; the work has no owner.
2. **PASS2-F1 beads check:** before the 4g87 fact is appended, the main loop checks rulings R100-R139 on the beads for one that blesses `created_standing`'s frontend re-read; if a ruling names it, the fact becomes "cited, keep" instead.
3. **Approve the fix set:** items 4.2.1-4.2.4 and the bead appends of section 7. Note on 4.2.3: this synthesis decided PASS3-F2 as fix-in-change per project rule 5 (spec as Gherkin); overrule if the indirect chain (table closure + generic exit-2 case) is read as sufficient.

## 10. Rule nomination

One: a design claim of the form "X is unrepresentable" names its enforcement (a private-field constructor or the test that builds the refusal) in the same sentence. PASS2-F4 existed because D1/D3 stated the invariant and nothing in the rules forced the edge form to enforce it by construction.

---

**Footer.** Read in full: review/brief.md, review/pass1.md, review/pass2.md, review/pass3.md, review/pass4.md (all under openspec/changes/object-mutations/review/). Spot-checked in source: docs/adr/0003-board-interaction-protocol-and-safety-envelope.md status line plus the ADR-0015 and ADR-0024 status lines (open question a); crates/dpaa2-cli/tests/object/families/dpni.rs:535-590 and crates/dpaa2-cli/src/object/verbs.rs:465-509 (open question d and the PASS2-F5 parser/mapper pair). Not read: beads (rulings R100-R139 unverifiable by the judge, hence decision 2), git log (commit titles for folds are named from the brief and passes; the 3.5-era fold targets are identified by task), ls-main, mutation.qnt, snapshots, and all other source the passes owned.

## Main-loop notes after the synthesis (checked on the beads and in git)

- **Decision 2, answered.** `created_standing` was accepted as a frontend fix during task 3.5 (bead `zkxr.37`, note 'FRONTEND FIXES ACCEPTED') and its audit point was judged no defect there; standing rule 38 names it. No user ruling placed the re-read in the frontend rather than the library. PASS2-F1 stands as a fact for bead 4g87.
- **Pass 2 open question 2, answered.** The engine library's first call of `dpaa2_mc::probe::observe_bind_probe` is this change's ('feat(tools): an accepted act is checked against the board'); `main` has no such caller in dpaa2-tools. PASS2-F2 is a debt this change added.
- **Pass agent spend against the brief's budgets** (whole-agent tokens, reading included): Pass 1 126k (budget 40k), Pass 2 232k (80k), Pass 3 156k (70k), Pass 4 194k (70k). Every pass ran over 1.5 times its budget and none stopped to report partial; each report is complete against its mandate.
