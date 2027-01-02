# Pass 3 — Coherence, reduction and consolidation

## Answer to the user's question

The change removed the dualism *below* the order: every create order now has
exactly one statement, a typestate row in
`crates/dpaa2-api/src/families/verbs.rs` (19 rows: 13 ruled creates, 5 legacy
creates, 1 connect). Before, the order create–label–plug was written by hand in
the engine, in each backend's composite helper, in the fake, and once more
generically in the mutation (`main`'s `create_on_the_wire`,
`crates/dpaa2-tools/src/orchestration/mutation/command.rs:384-404`). All of
those hand statements are gone: restool, dispatch and the fake each issue the
row act by act through their own `WireControl::actuate`, and the mutation
drives the same row with its checks (`create_by_row`,
`orchestration/mutation/command.rs:421-471`). That is what landed: one
statement of *what order*, enforced at compile time.

What did NOT land is one way *in*. Two doors into a backend remain: the
reconciler calls the ten `McControl` row-issuer methods through the run
(`orchestration/run.rs:87-205`), and the plumbing sends one `Primitive` at a
time through `WireControl::actuate` (`run.carry`). Each backend and the fake
still repeats the ten thin methods, and the backend still picks legacy or
ruled row by route. Worse, the dualism extends past the ten: each of the 17
`McControl` single changes has a `Primitive` twin, so one logical act has two
sends — and they differ (a `dprc_connect` on the `McControl` door ends in a
bus sync; the same connect on the wire door does not; finding PASS3-F2).

The typestates are in `families/verbs.rs`: one `create_verbs!` row per family
action, each stage leading to exactly one next stage, a `compile_fail` witness
for the forbidden plug-before-label. `McControl`'s role today is: 13 reads,
17 policy-carrying single changes (sync, destroy-confirm-by-re-observe), and
10 thin row issuers that exist only to keep call sites and the route choice
where they were. The ten are now pure ceremony — restool's own `dpbp_create`
is three lines: build the row, issue it over its own `actuate`
(`crates/dpaa2-mc/src/restool.rs:2236-2239`). The machinery for their removal
exists; the row-by-route choice (stage 8's to end) is the one hard blocker.

## Planned against landed: the three rows

### Row 1 — `McControl` methods: planned 41 → 27, landed 41 → 40

- **Why it did not land.** The plan's 27 = 13 reads + 14 single changes (the
  miscount Pass 1's F8 found; the trait has 17 single changes), i.e. the ten
  row issuers were to go. Option c (user ruling at stage 6) kept them when the
  six blockers surfaced; only `root` was deleted (the run owns the root now).
- **Code today.** `contract/mc.rs` `trait McControl`: 40 methods; the ten
  issuers implemented four times (restool.rs:2074-2373, dispatch.rs:262-508,
  `contract/fake.rs`:1181-1739, portal_backend.rs mostly `not_carried` plus
  `connect` at :2051).
- **Target.** 30 after mandate (h) (reads + single changes); 13 after row 3.
- **Cost/risk in this change.** Blocked by the row-by-route choice until
  stage 8; see the design section. Risk of forcing it now: per-route wire
  parity is unprovable while legacy and ruled rows coexist.

### Row 2 — the ten sequences move to the run: planned moved, landed forwarded

- **Why.** Same ruling. The run gained the ten as one-line forwarders
  (`orchestration/run.rs:92-204`, each `Acting::new(&self.mc).method(..)`),
  so "the run is the only caller" holds, but the sequence *bodies* stayed on
  every backend because only the backend knows its route and its row.
- **Code today.** Ten forwarders on `Run` + ten impls × 4 backends; dispatch's
  ten additionally branch on `on_portal` and hand the whole verb to restool
  off-portal (dispatch.rs:264, :367, :378, :393, :409, :433, :480, :501).
- **Target.** `Run::create(shape, label, container, plug)` building the one
  ruled row and issuing it over `WireControl`; backends lose the ten.
- **Cost/risk now.** The run cannot reproduce today's per-route orders
  (dispatch-portal issues ruled `DpioCreate`, restool issues `LegacyDpioCreate`
  — Pass 1 F1), so the "same wire" guard cannot be met before stage 8.

### Row 3 — ways into a backend: planned one, landed two (the centre)

**Twin map: 17 single changes ↔ `Primitive` variants.**

| `McControl` single change (contract/mc.rs) | `Primitive` twin (contract/wire.rs) | Policy the method adds beyond the primitive |
|---|---|---|
| `dprc_connect` :375 | `Connect` :179 | restool: trailing `sync` (restool.rs:2113) |
| `connect_switch_port` :764 | `Connect` (sub-indexed endpoint) | restool: sync |
| `connect_demux_port` :784 | `Connect` | restool: sync |
| `set_mac` :411 | `SetMac` :146 | restool: sync |
| `set_label` :420 | `SetLabel` :204 | restool: sync |
| `dprc_set_label` :532 | `SetLabel` (dprc object) | none |
| `dprc_disconnect` :429 | `Disconnect` :189 | deliberately NO sync (restool.rs:2146-2158) |
| `destroy` (dpni) :435 | `Destroy` :215 | restool: sync |
| `pool_destroy` :627 | `Destroy` | restool: sync |
| `destroy_dpseci` :658 | `Destroy` | sync + confirm-by-re-observe (restool.rs:2308-2322) |
| `destroy_dpsw` :704 | `Destroy` | sync + confirm (restool.rs:2347-2361) |
| `destroy_dpdmux` :732 | `Destroy` | sync + confirm (restool.rs:2377-2391) |
| `dprc_create` :485 | `CreateContainer` :128 | id parse (shared) |
| `dprc_destroy` :499 | `Destroy` | none |
| `dprc_assign` :510 | **two twins**: `Assign` :152 (move) / `SetPlugged` :170 (plug) — the combined move+plug form, one restool command, has **no** twin (PASS3-F3) | |
| `dprc_unassign` :523 | `Unassign` :161 | none |
| `dprc_set_locked` :540 | `SetLocked` :197 | none |

Primitives with no single-change twin: `Create` (its twins are the ten rows'
first act) and `Rescan` (sync is private backend policy today;
`Rescan` is the verify oracle's, wire.rs:244-245, production rescan rides the
portal bus write, ruling R-3.7-2).

**Who uses which door.** Passes: the `McControl` door only — the run's one-act
verbs (`run.rs:209-288`) plus the 19 direct `run.mc()` destroy/unbind/bind/
disconnect/set-MAC calls Pass 1 counted (2.9). Mutation: mixed — wire door
for create rows, label, destroy, connect, disconnect
(`mutation/command.rs:256-266, :478-515`), `McControl` door for the plug
(`plug` → `run.dprc_assign`, command.rs:344) and all reads. Harness
(dpaa2-verify): wire door. Rollback reversal: `McControl` door (not re-read
this pass; see footer).

**One door evaluated** (reads + one act carrier, run the only sender):
- *restool*: sync and destroy-confirm must move into `actuate` (per-primitive
  policy, legal — the backend may read to confirm its one change and the
  rescan is architecture.md's named exception) or become flow acts
  (`Primitive::Rescan` + a confirm read in the mutation/pass). A ruling, not
  machinery.
- *portal*: loses nothing for the 17 — its single changes already call
  `self.step(&Primitive...)` (e.g. portal_backend.rs:2080-2086); only the
  `connect` row's one-session pairing is affected (blocker 4).
- *fake*: its `take` already carries every primitive (fake.rs:438); it deletes
  ~17 methods.
- *Acting*: shrinks to the `KernelControl` half of the `verbs!` table;
  act-naming for wire acts already exists (`VerbFailure` names act, created
  object and landed acts).
- *Recording*: deletes its `McControl` act wrappers (~recording.rs:115-465);
  the wire door already journals **the same rows** — "the row its McControl
  twin appends, or None" (recording.rs:470-521, ruling R-5.2-6). Journal
  vocabulary unchanged.
- *Banked records*: no banked file changes, but sync placement and portal
  session count change the *next* recorded sequences against banked ones —
  re-banking is forbidden in this review (protected decision 4).
- *Tests*: the ~67 dpaa2-mc call sites (count below) change receiver; the
  dpaa2-tools pass tests that stub `McControl` single changes move to
  actuate-level fakes; argv-order assertions survive except where a sync
  moves.

**Does the earlier "too risky" judgment still hold?** Half. The machinery risk
is paid: rows exist, backends issue them over their own actuate, Recording's
wire door journals identically. What remains is *policy residence* (sync,
destroy-confirm, session pairing) — behaviour-visible, therefore outside this
change's bar (the only behaviour change allowed is stage 8's label-before-
plug). **Recommendation:** keep option c for this change; land one-door as its
own change after stage 8, two steps — ten issuers first (wire parity provable
once only ruled rows exist), then the 17 single changes after a grilling on
where sync and destroy-confirm live. Evidence: the twin map above (17/17 have
primitive twins; the only gaps are PASS3-F3's combined assign and the policy
column), and recording.rs:467-468's "one verb-to-record mapping".

## Removal of the ten methods: design and cost

**Design.** One generic issuer in dpaa2-api beside the rows:
`pub fn issue_on<W: WireControl>(wire: &W, verb: impl Issue) -> Result<_, VerbFailure>`
wrapping `verbs::issue(verb, |act| wire.actuate(act.as_command()?).outcome?)`
— the exact closure restool (10×), dispatch (`issue_create`, dispatch.rs:152)
and the fake (fake.rs:438) each hand-write today. The run then gains
`create(&self, shape: CreateShape, label, container, plug)` mapping shape to
the ruled row (the `match` already written once in
`mutation/command.rs:395-411`) and issuing through `self.mc` (which, recording,
journals by `wire_record`). The ten `McControl` methods, their ten `Run`
forwarders and their ~40 backend impl bodies are deleted.

**The six blockers, priced from the code:**

1. **Row choice by route.** dispatch-portal issues ruled `DpioCreate`
   (dispatch.rs:417) while restool and the fake issue `LegacyDpioCreate`
   (restool.rs:2277, fake.rs:1603); four more families are legacy everywhere.
   The run cannot know the route (dispatch hides it behind `on_portal`).
   Cost before stage 8: per-route wire parity unprovable. Cost after: zero —
   only ruled rows remain and the `match` collapses. **The gating blocker.**
2. **dpaa2-mc order tests.** Call sites of the ten in dpaa2-mc: inline test
   modules — dispatch.rs 21 (:1079-:2067), restool.rs 10 (:3701-:4485),
   wire.rs 10 (:1071-:1301), probe.rs helper 4 (:88-:99); integration —
   tests/contract/mod.rs 10, tests/shim.rs 10, tests/portal.rs 2. **Total 67.**
   Receiver change: `mc.dpbp_create(..)` →
   `verbs::issue_on(&mc, LegacyDpbpCreate::new(..))` — dpaa2-api is a
   dependency of dpaa2-mc, so reachable. Assertions unchanged (same acts, same
   argv order) for the nine creates. The exception is `connect`: assertions
   that pin the trailing `dprc sync` spawn (tests/contract/mod.rs:412,
   tests/shim.rs:485, wire.rs:1301-:1323) change with blocker 3's ruling.
3. **restool's rescan after a connect.** `McControl::connect` = row + `sync()`
   (restool.rs:2098-2109); `actuate` never syncs (one argv per primitive,
   wire.rs:226-257). Under the issuer the sync either (a) moves inside
   restool's `actuate` for `Connect` (policy stays in the backend — the named
   exception), wire unchanged; or (b) becomes an explicit `Primitive::Rescan`
   flow act (a twin exists; on dispatch it rides the portal bus write,
   R-3.7-2 — actually *better* than spawning restool). Cost: one user ruling
   plus the three test edits above. Wire difference: none under (a); under (b)
   the rescan moves from a restool spawn to a bus write on mixed routes.
4. **Portal one-session plug+connect.** portal_backend.rs:2051-2078 sends
   Assign then Connect inside one `in_dprc(root, ..)`. The issuer sends two
   actuates = two dprc opens (the `Connect` arm at :1286 opens its own).
   Cost: +1 portal OPEN/CLOSE pair per connect; correctness unchanged; any
   future banked portal record of a connect would show the extra pair, so it
   waits for a change allowed to re-bank. Note this method is also the second
   statement of the connect order (PASS3-F1/N7).
5. **Dispatch.** (i) The whole-create handoff to restool (dispatch.rs:264 etc.)
   has *dissolved as a wire concern*: restool's own methods now issue the row
   act-by-act through the same actuate, so per-act issuance on an all-restool
   route produces the identical spawn sequence — the early return only picks
   the row and keeps gathering. (ii) The non-default dpio refusal
   (dispatch.rs:412-416) moves into the portal's `actuate` of
   `Create{shape: Dpio(..)}` — small, typed, one test (dispatch.rs:1648)
   changes receiver. (iii) Frame gathering: `issue_create` drains each leg's
   attempts in act order into `gathered` (dispatch.rs:129-161, ADR-0027);
   plain `WireControl::actuate` (:171-181) bypasses `leg()`, and
   `drain_attempts` then concatenates restool-before-portal (:225-230), losing
   per-act interleaving on a mixed-route verb. Cost: the run (or a thin
   dispatch wrapper) drains after each act — mechanical, but it touches the
   ADR-0027 residence seam, so it needs its line in the design doc.
6. **`Acting` and `Recording`.** Mostly paid. Recording's wire door journals
   the same records as the McControl wrappers (recording.rs:470-521); no
   journal row changes. Acting's act-naming is replaced by `VerbFailure` →
   `ActError` (the conversion pattern exists in `create_by_row`,
   command.rs:430-470); the ten rows leave the `verbs!` table in
   `contract/act.rs:327-386`. Cost: ~10 table rows and their facade expansion
   deleted; the `every_mutating_verb_names_its_act` test (act.rs:556) loses
   ten of its ~33 rows.

**Afterwards.** `McControl` holds 13 reads + 17 single changes (30). The name
survives but blurs — it is then "reads plus policied single acts". After
row 3's one door it is reads only and should be renamed (`McObserve` or the
reads folded toward `WireRead`). **Recommendation: do with stage 8** — same
change or its immediate successor; blocker 1 vanishes there, blockers 3-5 are
one ruling plus ~15 test edits, blocker 6 is a deletion. Do NOT do it in this
change (wire parity unprovable, behaviour deltas forbidden). Do now only the
groundwork: the shared `issue_on` helper (PASS3-F4), which deletes the ten
hand-written carry closures without moving any seam.

## Mandates (a)-(e), (g), in brief

- **(a) One statement per order:** holds for all 18 create rows. Second
  statements of the connect order: the portal's `connect`
  (PASS3-F1 = N7) — and the fake's `connect` states *nothing* (no row, no
  plug; Pass 1 open question 4), a gap not a duplicate. The dpio route
  divergence is Pass 1's F1, held for stage 8.
- **(b) The verb is pure:** `verbs.rs` performs no IO; all create rows come
  from one macro form (`create_verbs!` + `legs!`), the connect row is bespoke
  (acceptable at n=1; a `link_verbs!` macro when a second connect row
  appears). The conditional plug cannot be skipped by a caller using
  `issue()`; PASS3-F8 notes the one escape (driving `Stage::landed`
  directly). One `compile_fail` witness (dpbp) suffices: every row is
  generated by the same macro, so the refusal is structural.
- **(c) Two drivers of one row:** they differ in (1) row choice by route
  (F1/stage 8); (2) the mutation's plug is idempotent (reads first, skips if
  plugged — command.rs:340-348) where the backend driver always sends it
  (identical on a fresh create); (3) the mutation adds reads/checks, no extra
  acts; (4) the trailing sync differs by door (PASS3-F2). One driver with a
  check hook serves both: `create_by_row` *is* that driver; the backends' ten
  copies are the hook-less instantiation — the (h) design.
- **(d) Contract:** 13 reads / 17 single changes / 10 issuers, per Pass 1;
  `WireControl` overlap mapped in row 3. N3, N7, N9, N17 judged in the notes.
- **(e) Reduction:** product code went UP (+1,164 lines, +798 code;
  Pass 1 §2) — the verb table, the run, the act vocabulary and moved tests
  outweigh dpaa2-mc's −2,809. **Variance went DOWN:** each create order went
  from four independent statements (engine, backend composite, fake,
  mutation's generic hand sequence on `main`) to one row plus a route flag;
  the mutation's hand-built create–label–plug (main command.rs:384-404) and
  the backend composite helpers are gone. The honest verdict for order (C):
  less variance bought with more code; the code reduction arrives with
  stage 8 (legacy rows) and mandate (h) (the ten × 4 impls).
- **(g) Layout of N1:** split `passes/mod.rs`'s 4,218 test lines as: inline
  `#[cfg(test)] mod tests` at the bottom of each pass file (`links`,
  `healing`→`ports`?, `pool`→`pools.rs`, `population`, `switched`→
  `switches.rs`, `demuxed`→`demuxes.rs`), plus two whole-file modules
  declared in `passes/mod.rs`: `#[cfg(test)] mod fixtures;` (the shared
  fixtures `matrix` borrows from `switched`) and `#[cfg(test)] mod matrix;`.
  **Constraint found in the detector:** `typed-verbs.sh`'s `files()`
  (scripts/checks/typed-verbs.sh:37-51) excludes only files *directly*
  declared by a `#[cfg(test)] mod x;` line in a scanned file — a
  `passes/tests/` directory would have its submodules scanned as product and
  fail the floor. The proposed shape (inline + two direct whole-file mods) is
  detector-safe and mirrors the tree; `mod.rs` lands ≈180+2 lines.

## Ranked consolidation list (mandate f)

1. **Legacy beside ruled rows** — `families/verbs.rs:336,:348,:357,:366,:374`
   vs :332,:344,:352,:362,:370; callers restool.rs:2236-2301, dispatch.rs:369-436,
   fake.rs:1576-1626. Fold: stage 8 flips every caller to the ruled row and
   deletes the five legacy rows (~45 table lines + test branches). Readability
   cost: none — the table halves. Protected until stage 8; the largest single
   deletion available.
2. **The ten thin methods** (mandate h above) — contract/mc.rs + run.rs:87-205
   + 4 backend impl sets vs one `Run::create` over `issue_on`. Deletes ≈10
   trait methods, 10 forwarders, ~40 impl bodies (~350 product lines) and
   later ten `verbs!` table rows; edits 67 test call sites. Cost: blockers 1-6
   as priced. **Do with stage 8.**
3. **The duplicated carry closure** — restool.rs ten sites (:2081,:2094,:2107,
   :2237,:2251,:2266,:2278,:2301,:2340,:2370), fake.rs:438, dispatch.rs:157.
   Fold: `issue_on` free fn beside `verbs::issue`. Deletes ~12 closures;
   readability cost nil; groundwork for item 2. **Do now in this change**
   (PASS3-F4).
4. **The portal's hand-written connect** — portal_backend.rs:2051-2078 vs the
   `DpniConnect` row verbs.rs:417-480. Fold: issue the row through a
   session-scoped carry (or accept two sessions). Deletes the second order
   statement (O2 gap); cost: +1 portal open or session plumbing; user's call
   (PASS3-F1). **Do with stage 8 / surface-for-user.**
5. **`Acting` per-call wrapping in the run** — run.rs wraps `Acting::new`
   at every call (×17) while act.rs:262 still says Acting "goes away when the
   engine drives wire primitives directly" (Pass 1 F5). Fold now: none
   (construction is free); fold later: Acting dies with row 3. Amend the
   comment only. Readability cost of folding early: high; skip.
6. **`orchestration/pool.rs` vs `passes/pools.rs`** — pool.rs:1-295 (with dead
   `create_dpio_seat`, Pass 1 F4) beside passes/pools.rs. Fold: move the live
   dispatch sequences into `passes/pools.rs`, delete the dead fn with its
   test (user call, F4). Deletes a file and ~30 doc-pointer lines; cost:
   one larger pass file. **Do later** (after F4's user call).
7. **The backend-acts detector** — typed-verbs.sh:122-125 matches only helper
   names this change deleted (`composed_create`, `create_and_plug`,
   `pool_create`, `stamp_label`, `assign_plugged`, `After::`), so it can
   never fire on new code (PASS3-F6c). Fold: delete the detector at stage 8
   (the rows are the real guard) or re-point it at a structural pattern.
   Deletes ~6 lines + one lane; readability cost: none.
8. **Fake's `connect` against the row** — fake.rs:1199 issues no row, sets no
   plug, while restool issues `DpniConnect` (restool.rs:2102). Fold: the fake
   issues the row through its `take`. Deletes the divergence (one backend out
   of three exercising O2); cost: fake-visible plug state changes some test
   boards — Pass 5's to price. **Surface-for-user with Pass 5.**

## Findings

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| PASS3-F1 | `crates/dpaa2-mc/src/portal_backend.rs:2051-2078` vs `crates/dpaa2-api/src/families/verbs.rs:417-480` | duplicate — the plug-then-connect order stated a second time, in the portal's own method (O2 has one row and two statements; the one-session pairing is the reason). Fold: issue the row via a session-scoped carry; deletes the hand pair; readability cost: session plumbing or +1 portal open | n/a | carries-cost | surface-for-user (one-session was deliberate); hold-for-stage-8 otherwise | `grep -n 'Assign(root' crates/dpaa2-mc/src/portal_backend.rs` returns 0 once the row is the issuer |
| PASS3-F2 | `crates/dpaa2-mc/src/restool.rs:2108,:2113,:2134,:2143,:2163` vs `crates/dpaa2-tools/src/orchestration/run.rs:297-345` and `mutation/command.rs:478-515` | duplicate — one logical act, two sends that differ: the `McControl` door ends connect/set-MAC/label/destroy with `sync`, the wire door (`actuate`) never syncs. A mutation's connect leaves no rescan where a pass's does | n/a | carries-cost | surface-for-user: rule where the rescan lives (backend `actuate` policy, or an explicit `Primitive::Rescan` flow act) before mandate (h) executes | compare `mc.connect` vs `connect_objects` spawn lists in the wire tests, `crates/dpaa2-mc/src/wire.rs:1301-1323` |
| PASS3-F3 | `crates/dpaa2-api/src/contract/mc.rs:510-516` vs `crates/dpaa2-api/src/contract/wire.rs:152-178` | constraint-hole — `dprc_assign(container, object, child, plugged)` is one restool command doing move+plug; its wire twins are two primitives (`Assign`, `SetPlugged`); the combined form has no twin, so one door cannot express it in one act | n/a | carries-cost | hold-for-stage-8 — input to the one-door design (add a combined primitive or rule two acts equal) | `grep -n 'Assign {' crates/dpaa2-api/src/contract/wire.rs` |
| PASS3-F4 | `crates/dpaa2-mc/src/restool.rs:2081,:2094,:2107,:2237,:2251,:2266,:2278,:2301,:2340,:2370`; `crates/dpaa2-api/src/contract/fake.rs:438`; `crates/dpaa2-mc/src/dispatch.rs:157` | simplify — the carry closure `|act| self.actuate(act.as_command()?).outcome?` is hand-written 12 times. Fold: one `issue_on(wire, verb)` free fn beside `verbs::issue` in `families/verbs.rs`; deletes the 12 closures; readability cost nil; groundwork for (h) | n/a | carries-cost | fix-in-change | `grep -rn 'as_command()?).outcome' crates` shows the one helper only |
| PASS3-F5 | `crates/dpaa2-api/src/contract/recording.rs:515` (`_ => return None`) against `families/verbs.rs:386-404` | constraint-hole — a dpci/dpdcei/dpdmai/dprtc/dpdbg create carried on the wire door journals no `ActuationRecord`, while a dpbp create does (`:509-511`); the five tier-c rows (N3) are invisible to the run's undo ledger | n/a | carries-cost | surface-for-user: add five record arms, or rule that tier-c mutations are unjournaled (they have no reconciler pass) | a test: a recorded fake carrying `Create{shape: Dpci}` appends a row, or the ruling is written at recording.rs:484 |
| PASS3-F6 | `scripts/checks/typed-verbs.sh:122-125` (backend-acts), `:131-135` (flow-acts) | guard-drift — (a) flow-acts' erase `run[.][a-z_]+[(]` passes any receiver *named* `run`, whatever its type; (b) flow-acts names only create/label/plug/connect — the 19 direct destroy/unbind/bind/disconnect/set-MAC calls (Pass 1 §2.9) and a `Primitive::Destroy/Disconnect` built in a flow are invisible; (c) backend-acts matches only helper names this change deleted, so it can never fire again — a green lane that guards nothing | (b) in part: default D2, Pass 2's to judge | misleads-a-reader | (a),(b) drop-to seed bead `dpaa2-controlplane-4g87` with stage 8; (c) amend now: delete or re-point the detector | `TYPED_VERBS_ENFORCE=0 scripts/checks/typed-verbs.sh` after seeding a `composed_create`-free two-act method shows the miss |
| PASS3-F7 | `crates/dpaa2-api/src/families/verbs.rs:262` (`fn landed(self, _applied: Applied)`) | constraint-hole — a leg stage advances whatever the carry answered; a flow driving `Stage` by hand can step past an act it never carried. `create_by_row` uses this lawfully (it carries out-of-band); nothing else does today | n/a | carries-cost | keep; one sentence in the module doc naming the escape and its one lawful user | `grep -n 'landed(Applied::Done)' crates` lists `issue` and `create_by_row` paths only |
| PASS3-F8 | `crates/dpaa2-tools/src/orchestration/run.rs:87-205` ×4 backends (restool.rs:2074-2373, dispatch.rs:262-508, fake.rs:1181-1739, portal_backend.rs) | duplicate — the ten row issuers stated once per backend plus ten forwarders; fold = mandate (h)'s generic issuer; deletes ~350 product lines and later ten `verbs!` rows; readability cost: the route/row choice must first die (stage 8) | option c (protected: presence is not a defect; this row prices the consolidation only) | carries-cost | hold-for-stage-8 (execute with or immediately after it) | `grep -c 'fn .*create' crates/dpaa2-api/src/contract/mc.rs` drops by 9 and `connect` by 1 |

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| NOTE-1 | `crates/dpaa2-tools/src/orchestration/passes/mod.rs:172-4389` | simplify — layout ruled under mandate (g): inline tests per pass file + `#[cfg(test)] mod fixtures;` + `#[cfg(test)] mod matrix;` declared in `mod.rs`; a `passes/tests/` directory is ruled OUT because `typed-verbs.sh` `files()` (:37-51) would scan its submodules as product | n/a | carries-cost | fix-in-change, per the (g) shape | 65 `#[test]` before and after; `mod.rs` ≤ ~185 lines; the floor stays green |
| NOTE-3 | `crates/dpaa2-api/src/families/verbs.rs:386-404`; caller `mutation/command.rs:406-410` | confirmed, justified — the five rows replace `main`'s one generic hand sequence (`main` `mutation/command.rs:384-404`), required by the exhaustive `CreateShape` match; each has exactly one product caller, the mutation; no backend or fake re-states their order (O1 gained five families). Residue: they journal nothing (PASS3-F5) and the stage list omission is Pass 4's doc-drift | n/a | carries-cost (the journal gap only) | keep; PASS3-F5 carries the residue | `git grep -n 'DpciCreate::new' crates` shows command.rs:406 only |
| NOTE-7 | `crates/dpaa2-mc/src/portal_backend.rs:2051-2078` | confirmed — O2 not met on the portal; judged as PASS3-F1 | n/a | carries-cost | = PASS3-F1 | = PASS3-F1 |
| NOTE-9 | `crates/dpaa2-api/src/contract/act.rs:453-467` (`by_reference!`); `contract/wire.rs:291-295,:432-436` | confirmed, sound — the `&B` forwarding impls for `McControl`/`KernelControl` are *generated from the one `verbs!` table* (no second statement); the `WireControl`/`WireRead` `&B` impls are two 4-line hand twins. They exist so the run can hold a borrowed backend; standard blanket impls, no hole found | n/a | carries-cost (the two hand twins, trivially) | keep as is | `grep -n 'for &B' crates/dpaa2-api/src/contract` lists the four |
| NOTE-17 | `scripts/checks/typed-verbs.sh` | confirmed — the narrowing left holes; judged per pattern as PASS3-F6 (a)(b)(c). The root-lookups lane adds a fourth, smaller hole: a function taking `root: DprcId` *without* a backend/run beside it passes the signature scan (:115) by design | n/a | misleads-a-reader | = PASS3-F6 | = PASS3-F6 |

## Footer

**Read.** In the reviewed tree, in full: `review/brief.md` (including the
widened amendment), `review/pass1.md`, `docs/architecture.md`, CONTEXT.md
"Library layers", `families/verbs.rs`, `orchestration/run.rs`,
`orchestration/mutation/command.rs`, `contract/act.rs`, `contract/wire.rs`,
`contract/mc.rs`, `scripts/checks/typed-verbs.sh`. In part:
`contract/recording.rs` (the wire door and `wire_record`), `restool.rs`
(:2040-2400, :180-290 of wire.rs), `dispatch.rs` (:120-530),
`portal_backend.rs` (:2040-2110), `fake.rs` (grep-level). On `main`, for
comparison: `orchestration/mutation/command.rs:350-420`. By grep: the ten
methods' call sites across dpaa2-mc, `CreateShape` tier-c sites, Recording's
impls.

**Deliberately not read.** The pass bodies in `orchestration/passes/*`
(Pass 2's scope); the test diffs and ledgers (Pass 5); the delta specs, ADRs
and defaults text (Pass 4); `plan/rollback.rs` (whether the rollback reversal
uses the `McControl` or the wire door — asserted from recording.rs comments
only); portal_backend.rs's full actuate arm and retry policy; `fake.rs` beyond
the grepped lines. Nothing was built or run; no tracked file was changed.

**Open questions.**
1. Where does the restool rescan live in the one-door world — inside
   `actuate` as backend policy (the named exception) or as an explicit
   `Primitive::Rescan` flow act (PASS3-F2)? This ruling gates mandate (h)'s
   execution and decides the three connect test edits.
2. Do tier-c creates need journal rows (PASS3-F5), given no pass converges
   those families and mutations are never rolled back?
3. Which door does the rollback reversal use? If `McControl`, it joins the
   callers-by-door map's left column and the one-door change must migrate it
   too — Pass 2/synthesis should confirm.
4. Does the portal's `actuate` of `Create{shape: Dpio(non-default)}` refuse
   today, or does dispatch.rs:412 hold the only guard (blocker 5.ii)? Not
   read; one grep for the synthesis.
