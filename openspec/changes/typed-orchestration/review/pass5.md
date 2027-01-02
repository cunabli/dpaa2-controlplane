# Pass 5 — The wire guard and the test ledger

## 1. Answers first

- **Command order is unchanged** in all 30 cells (ten sequences, three routes). I read both sides; I ran no test.
- **Four cells have no test that fails if the order changes on that route**: `connect`, `dpmcp_create`, `dpcon_create` and `dpio_create` on the portal. All four were unpinned on `main` too. For the three creates the gap matters more now, because dispatch picks between two rows that differ only in order (F1). For `connect` see F2.
- **Three restool inputs or outcomes differ from `main`** without changing the order: N4, N5 and F3.
- **The ledger is accurate.** No edit lacks a line, and no assertion was removed or loosened without one. One line names the wrong test (F10).
- **The partial row holds in code, but nothing executes its rollback** (F4). The journal file also drops the partial marker (F5).

## 2. Mandate (b): the wire guard

**Routes**
- **R**: the restool backend.
- **P**: the portal through dispatch, every family on the portal. This is the product ledger.
- **H**: dispatch handing the whole method to restool. That happens under the restool lever, or when the family and dprc both ride restool.

**Acts**: `C` create, `L` label, `G` plug, `X` connect, `S` restool `dprc sync`.

**Short names**
- `table` = `the_verb_table_renders_the_restool_steps`, `crates/dpaa2-mc/src/wire.rs`:1260. It calls `pool_and_switch_creates_render_their_verb_rows` (:1059) and compares whole sequences.
- `lever` = `the_lever_sends_every_method_to_restool`, in `crates/dpaa2-mc/src/dispatch.rs`. It pins the carrier only.

Every H cell is pinned by `lever` (it goes whole to restool) plus the R pin of the same row.

| Sequence | Route | Before (`main`) | After (row) | Equal | Pinned by |
|---|---|---|---|---|---|
| create_dpni | R | C L | C L (`DpniCreate`, no plug) | yes | `table`; `create_renders_create_then_stamp_only`, `crates/dpaa2-mc/tests/shim.rs`:337 |
| | P | C L | C L (`DpniCreate`) | yes | two legs: `a_migrated_dpni_creates_on_the_portal_while_dprc_labels_plugs_and_wires_on_restool`, `dispatch.rs`:1164; the label: `create_returns_the_read_back_id_and_stamps_the_label`, `crates/dpaa2-mc/tests/contract/mod.rs`:133 |
| | H | C L | C L | yes | `lever` + R |
| create_dpni_in | R | C L G | C L G (`DpniCreate`, plug) | yes; argv differs at the shim's own root, N4 | `table`; `create_dpni_in_renders_cfg_container_stamp_then_child_plug`, `crates/dpaa2-mc/src/restool.rs`:3744 |
| | P | C L G | C L G (`DpniCreate`) | yes | by the row: `table` compares its acts, and dpni has only one row. The route's own tests do not tell L from G |
| | H | C L G | C L G | yes | `lever` + R |
| connect | R | G X S | G X (`DpniConnect`), then S | yes | `table`; `connect_plugs_then_issues_edge_then_sync`, `shim.rs`:483 |
| | P | G X, one session | G X, same method, not a row | yes (body untouched) | **unpinned**. `connect_succeeds`, `contract/mod.rs`:410, checks only `Ok` |
| | H | G X S | G X S | yes | `lever` + R; carrier also at `dispatch.rs`:1186 |
| dpbp_create | R | C G L | C G L (`LegacyDpbpCreate`) | yes | `table`; `dpbp_create_renders_bare_container_stamps_and_plugs`, `restool.rs`:3691; `pool_create_in_a_child_plugs_in_that_child_not_the_root`, :3717 |
| | P | C G L | C G L (`LegacyDpbpCreate`) | yes | `an_all_portal_composite_drains_every_legs_frames`, `dispatch.rs`:2064 |
| | H | C G L | C G L | yes | `lever` + R |
| dpmcp_create | R | C G L | C G L (`LegacyDpmcpCreate`) | yes | `table`. `restool.rs`:3785 checks the create argv only |
| | P | C G L | C G L (`LegacyDpmcpCreate`) | yes | **unpinned** |
| | H | C G L | C G L | yes | `lever` + R |
| dpcon_create | R | C G L | C G L (`LegacyDpconCreate`) | yes | `table`. `restool.rs`:3803 checks the create argv only |
| | P | C G L | C G L (`LegacyDpconCreate`) | yes | **unpinned** |
| | H | C G L | C G L | yes | `lever` + R |
| dpio_create | R | C G L | C G L (`LegacyDpioCreate`) | yes | `table` (new coverage). `restool.rs`:3835 and :3870 check the create argv only |
| | P | C L G, shape `None` | C L G (`DpioCreate`), shape `Some(default)` | yes; same operands, N6 | **unpinned on the route**. The row's own order is pinned on the fake, see below |
| | H | C G L | C G L | yes | `lever` + R |
| create_dpseci_in | R | C G L | C G L (`LegacyDpseciCreate`) | yes | `table`; `create_dpseci_in_renders_create_then_plug_then_stamp`, `restool.rs`:4202 |
| | P | C G L | C G L (`LegacyDpseciCreate`) | yes | `a_flipped_dpseci_create_plugs_then_labels_on_restool`, `crates/dpaa2-mc/tests/portal.rs`:1181. Its plug and label legs ride restool; the issuer and row are the same |
| | H | C G L | C G L | yes | `lever` + R |
| create_dpsw_in | R | C L | C L (`DpswCreate`) | yes | `table`; `create_dpsw_in_renders_create_then_stamp_without_plugging`, `restool.rs`:4363 |
| | P | C L | C L (`DpswCreate`) | yes | `a_flipped_dpsw_creates_on_the_portal_and_labels_on_restool`, `dispatch.rs`:1195, plus `create_dpsw_in_returns_the_ref_labelled_and_unplugged`, `contract/mod.rs`:229 |
| | H | C L | C L | yes | `lever` + R |
| create_dpdmux_in | R | C L | C L (`DpdmuxCreate`) | yes | `table`; `create_dpdmux_in_renders_create_then_stamp_without_plugging`, `restool.rs`:4473 |
| | P | C L | C L (`DpdmuxCreate`) | yes | `a_flipped_dpdmux_creates_on_the_portal_and_labels_on_restool`, `dispatch.rs`:1221, plus `create_dpdmux_in_returns_the_ref_labelled_and_unplugged`, `contract/mod.rs`:252 |
| | H | C L | C L | yes | `lever` + R |

- **Why the three portal creates are unpinned.** The dispatch test double logs `(carrier, family)`, so label and plug both read `("restool", Dprc)`. The portal contract cases collect label frames and plug frames in two separate lists.
- **Where the `DpioCreate` order is held.** The mutation scenario `a_label_that_does_not_take_fails_the_create_naming_the_label` (`crates/dpaa2-tools/src/orchestration/mutation/lifecycle.rs`, asserting "nothing plugs it") runs for dpio through `wire_row_tests!(IoPortals)`. It pins the row, not dispatch's choice of it.

## 3. Mandate (a): ledger audit

**Method.** I compared every `fn` body in test regions and in `crates/*/tests` between `main` and the branch, ignoring whitespace. Moves were matched: `engine.rs` to `passes/mod.rs`, and `pool.rs` and `populate.rs` to dpaa2-tools. I then read each diff line that touches an assertion outside the moved files and `wire.rs`, which I read whole.

| Bead | Edits found | Against the ledger |
|---|---|---|
| q11a.2 | six tests and two doctests added | matches |
| q11a.3 | six `composite_*` tests deleted, one table test and its helpers added, one comment in `restool.rs` | matches. Every old assertion survives; the pool loop, which read `c[0..2]`, is now whole-sequence equality. The comment edit left a broken sentence (F9) |
| q11a.4 | three tests arm a switch later | matches, see N11 |
| q11a.5 | `with_root` added to one test; comments; one sample; three tests added | matches |
| q11a.6 | 24 tests moved, the VFIO test rebuilt, default-path edits | matches. The rebuilt VFIO test keeps its three assertions |
| q11a.7 | three `root_answers_*` tests deleted, two `root()` assertions dropped, the run passed everywhere, connect-ancestor calls cut from three to one | matches. Its counts are exact: 24 tests in `dprc_convergence.rs` and 7 in `convergence.rs` take a run. One further test in each changes only its module path |
| q11a.8 | path changes, `engine` to `passes` | matches except F10 |

The q11a.8 claim "bodies byte-identical (gate diffed them)" was not re-derived commit by commit.

## 4. Mandate (c): the fake

- All nine creates run through `issue_create`, which sends each act through the fake's own wire `take`. `connect` does not (F7).
- Each fault switch has one documented meaning, and each comment now says the switch also covers a fake create's act.
- `LabelSet` and `WireLabelSet` are two switches for one act, split by door (`McControl::set_label` and wire `SetLabel`). This was so on `main`. It folds away if Pass 3 recommends one door.
- **No switch makes a label or plug *refuse*.** They only make it "accepted and not done". So the fake cannot produce a stopped create, which is why F4 has no test.

## 5. Mandate (d): journal and rollback

- **Completed row: identical.** `append` still stores the same record and attempts, with `partial: None`. This is pinned for dpbp at `shim.rs`:261. The journal file rows (`crates/dpaa2-verify/src/intent/promotion.rs`, `entries`) keep the same two fields, so banked journals read as before.
- **Partial row: only after the create landed.** `record_stopped` writes only for `Error::Stopped` with a created object, and that error is built only when `created.is_some()`. All nine creates call it. One is tested (dpbp, on restool).
- **Error readers see the same cause and code.**
  - `named` (`crates/dpaa2-api/src/contract/act.rs`) unwraps the stopped error for every create, so `error.cause` is the bare cause again.
  - Where the wrapped error can still reach the CLI, `code`, `code_while_acting` and `Reason::from` each delegate to the cause.
  - The report still names the planned object (`crates/dpaa2-cli/src/report/journal.rs`).
  - I found no reader that sees a different code.
- **Behaviour that changes, as the spec asks:** a create stopped after landing now leaves a row, so a failed apply rolls that object back where `main` left it.

## 6. Mandate (e): coverage lost in the move

- Nothing the six `composite_*` tests, the VFIO test or the connect-ancestor cases pinned is lost.
- The three `root_answers_*` tests pinned a deleted accessor. They were also the only tests found building dispatch, and very likely restool and the portal, on a root other than `dprc.1` (F6).

## 7. Findings

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| PASS5-F1 | `crates/dpaa2-mc/src/dispatch.rs`:380, :395, :417; weak pins at :1630, :1348 and `crates/dpaa2-mc/tests/contract/mod.rs`:431, :448 | guard-drift. On the portal, no test fails if dispatch swaps the legacy row for the ruled one on dpmcp or dpcon, or the reverse on dpio. Two dispatch test names claim an order their log cannot show: `a_flipped_dpio_creates_on_the_portal_and_labels_and_plugs_on_restool` and `a_flipped_dpseci_creates_on_the_portal_and_plugs_then_labels_on_restool`. dpseci is saved by `portal.rs`:1181. Stage 8 changes exactly this choice | n/a (same gap on `main`) | breaks-a-claim | fix-in-change: extend `an_all_portal_composite_drains_every_legs_frames` (:2064) to all five pool creates; it already records the verb of each leg | swap `LegacyDpmcpCreate` for `DpmcpCreate` in `dispatch.rs`: a test must fail |
| PASS5-F2 | `crates/dpaa2-mc/src/portal_backend.rs`:2051-2081; only test `crates/dpaa2-mc/tests/contract/mod.rs`:410 | guard-drift. The portal's plug-then-connect has no order or frame assertion, and it is not a row (N7), so the row table does not cover it. This is the product route for a port connect | n/a (same on `main`) | breaks-a-claim | fix-in-change: one test in `portal.rs` reading the `Assign` and `Connect` frames in sent order | swap the two sends: a test must fail |
| PASS5-F3 | `crates/dpaa2-mc/src/restool.rs`:1473 (`created_ref`), reached from :2080, :2093, :2339, :2369 | equivalence-break, output parsing only. (1) For dpni, `main` required `dpni.<n>` as the whole output; now the first `dp*.<n>` token is taken and its ordinal is filed as a dpni, so `dpbp.3` becomes `dpni.3`. (2) For dpsw and dpdmux, an id too large for 32 bits now fails before the label; `main` labelled first. Neither is known to occur with real restool output. `main`'s pool creates were already as loose as (1) | n/a | carries-cost | fix-in-change: `created_ref` refuses a token of another family, which also tightens the pool creates | a unit test: `created_ref(Family::Dpni, "dpbp.3")` is an error |
| PASS5-F4 | `crates/dpaa2-mc/tests/shim.rs`:209; `crates/dpaa2-api/src/contract/recording.rs`:102 | unproven. The rollback scenario says "rollback destroys that object". The only check is `assert_eq!(reverse(&rows[0].record), reverse(&completed))`, one line after `assert_eq!(rows[0].record, completed)`, so it cannot fail. No test runs a rollback over a partial row, and eight of the nine partial-row sites are untested | n/a | breaks-a-claim | fix-in-change: give the fake a switch that refuses the label act, then run the pipeline under the rollback policy and read the board back. Cover each create once | the new test fails when `record_stopped` is emptied |
| PASS5-F5 | `crates/dpaa2-verify/src/intent/promotion.rs`:486-500; field at `crates/dpaa2-api/src/plan/rollback.rs`:182 | constraint-hole. The file form of a journal row carries record and attempts, not `partial`; `rebuild` calls `append`. A partial row written and read back becomes a completed one. Outside tests nothing reads the field | n/a | misleads-a-reader | surface-for-user: carry `partial` in the file as an optional field (banked files stay readable), or drop the field and keep the row | `git grep -nE '\.partial\b' -- crates` shows a product reader, or the field is gone |
| PASS5-F6 | deleted `root_answers_*` tests; roots used at `crates/dpaa2-mc/src/restool.rs`:2080, :2098 and `crates/dpaa2-mc/src/dispatch.rs`:266, :369 | guard-drift. No dpaa2-mc test found builds dispatch or restool on a root other than `dprc.1`, yet a create with no container and a plain connect still use the backend's own root. The run holds a second copy, and only `crates/dpaa2-cli/src/board.rs`:205-223 keeps them equal. The `dprc.5` tests run on the fake | task 6.1, 'refactor(tools): the run holds the root and is the only caller of a verb' | carries-cost | fix-in-change: one restool test and one dispatch test at `dprc.5` for `dpbp_create(None)` and `connect` | `git grep -n 'DispatchMc::new(' -- crates/dpaa2-mc` shows a test at `dprc.5` |
| PASS5-F7 | `crates/dpaa2-api/src/contract/fake.rs`:1199 against `crates/dpaa2-api/src/families/verbs.rs`:417 | constraint-hole. The fake's `connect` records the edge and never plugs the dpni, while every real backend plugs first. A pass that relied on the plug, or lost it, would look the same on the fake. Same on `main`. Answers Pass 1's open question 4: yes, it should plug as the row does | n/a | carries-cost | drop-to stage 8 (tasks 8.1 to 8.3), which makes an unplugged needed object a judged state. Expect audit-count tests to change, since a dpni plug is audited | after the change, a connected root dpni reads back plugged on the fake |
| PASS5-F8 | `crates/dpaa2-api/src/contract/fake.rs`:1498 (plug), against the label match at about :2176 | equivalence-break, in the fake only. A child dpni create now plugs through `dprc_assign`, which finds the row by object without its container. Root dpnis count from 1 and pool objects from 0 in separate counters, so both can be `dpni.1`. The plug then hits the root row and refuses: "fake: dprc.2 does not hold dpni.1". On `main` the create pushed a plugged row and could not fail this way. The label arm was fixed for this case; the plug arm was not. Found by reading, no failing test seen | task 3.1, 'refactor(api): the fake board creates through its own single changes' | carries-cost | fix-in-change: prefer the row held by `container`, and keep the refusal when only another holder has the object | test: one root dpni, one pool object, then `create_dpni_in(child)` succeeds |
| PASS5-F9 | `crates/dpaa2-mc/src/restool.rs`:3692-3693; `crates/dpaa2-api/src/plan/connect.rs`:1277 | stale. (1) The edited comment reads "create → plug → stamp is the create, plug, label is the legacy pool row". (2) `connect_ancestor_is_the_root_for_any_pair` no longer passes any pair | (1) task 2.1; (2) task 6.1, which cut the function to one parameter | misleads-a-reader | amend (1); for (2) delete the test, since `connect_ancestor_is_the_run_root_on_another_root` covers it, with a ledger line | both texts grep to 0 |
| PASS5-F10 | notes of bead `dpaa2-controlplane-q11a.8`, against `crates/dpaa2-tools/tests/status/port.rs`:52, :80 | doc-drift. Ledger: "converged_kernel_port: engine::ensure and engine::observe become passes::". Diff: the two `observe` edits, "engine::observe(&backend, &backend)" to "passes::observe(&backend, &backend)", are in `displayed_values_never_reach_the_plan`, which has no line. Path change only | n/a | misleads-a-reader | amend the bead note | the note names both functions |
| PASS5-F11 | `openspec/changes/typed-orchestration/specs/rollback/spec.md`, requirement text, against `crates/dpaa2-api/src/families/verbs.rs`:104 and :417 | doc-drift. The requirement says "A verb that failed after one of its acts landed SHALL leave a row". A connect whose plug landed and whose connect was refused leaves no row and returns the bare cause, because only a create counts. The scenario speaks only of creates. Behaviour equals `main` | n/a | breaks-a-claim | amend: say "a create verb", in both delta specs | the requirement and its scenario name the same verbs |
| PASS5-F12 | `crates/dpaa2-api/src/contract/recording.rs`:172-176 against the same requirement | doc-drift. The spec says "The layer SHALL NOT alter, reorder, or refuse a verb". A layer opened with no root refuses a plain connect before sending it. The run always sets the root, so no product path meets it | task 6.1 | misleads-a-reader | drop-to Pass 2's judgment of N10: make the root a constructor argument, which removes the refusal | `Recording::new` takes a root, or the spec names the exception |

## 8. Notes

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| NOTE-4 | `crates/dpaa2-mc/src/restool.rs`:1724-1730, :2086; `main` pushed `--container` always | equivalence-break, **confirmed, not reachable in product**. The one product caller is `crates/dpaa2-tools/src/orchestration/population.rs`:393, always with a child. `create_dpni` has always omitted the flag at the root, so the two now agree. What restool does without the flag was not checked against its source | n/a | carries-cost | fix-in-change, one assertion in `table`: `create_dpni_in(root, ..)` sends no `--container` | the assertion exists |
| NOTE-5 | `crates/dpaa2-mc/src/restool.rs`:1473-1479 | equivalence-break, **confirmed for dpni only**. Before: "could not parse created dpni id from `…`". After: "no object id in `…`", or "no ordinal in created `…`". For dpsw and dpdmux both texts are the same as on `main`; the note is wrong there (the real difference is F3). The variant stays `Error::Parse`, so the code is unchanged, and no test or doc names the old text | n/a | misleads-a-reader | keep the one text; correct the note | `git grep -n 'could not parse created dpni id'` is empty |
| NOTE-6 | `crates/dpaa2-mc/src/portal_backend.rs`:939-942 (shape `None`) and :1108-1126 (shape `Some`); default at `crates/dpaa2-api/src/families/dpio.rs`:204 | **confirmed equal by code.** Both build `CreateDpio(DpioCreate { LocalChannel, 8 })` and send it on the same container's session, so the create frame has the same operands. The default is unchanged by its move. Tests cover the two halves, not the meeting point: `flagless_creates_send_the_restool_default_operands` (:3316) pins `None` to (LocalChannel, 8), and `a_dpio_shape_sends_its_channel_mode_and_priority_count` (:3651) pins a shaped create with (NoChannel, 3). No test sends the default shape and reads the frame | n/a | carries-cost | fix-in-change: in :3316, also send `Some(Dpio(default_dpio_cfg()))` and compare its frame with the `None` one. No new golden record is needed | the test fails if the default's priority count changes |
| NOTE-8 | `crates/dpaa2-mc/src/dispatch.rs`:1074, :1633, :1645; `crates/dpaa2-mc/src/wire.rs`:1104; `crates/dpaa2-mc/tests/contract/mod.rs`:436 | **confirmed, harmless.** Path only, same value, no assertion touched, and each site has its ledger line. It is four functions, not three; the `wire.rs` one was itself new in stage 2. The old path was deleted, so "unmodified" could not hold | task 5.1 | carries-cost | keep; the bar should read "no assertion or sequence modified" | `git diff main..HEAD -- crates/dpaa2-mc/tests/contract/mod.rs` shows one line |
| NOTE-11 | (1) `crates/dpaa2-api/src/contract/fake.rs`:3108; (2) `crates/dpaa2-tools/src/orchestration/mutation/families/dpsw.rs`:353; (3) `.../families/dpdmux.rs`:308 | **confirmed, all three still test their name.** (1) The object is created plugged, then the assign is ignored and the row must not move. Armed earlier, the create's own plug would be skipped and the row would start unplugged. (2) and (3) The object carries its create label, then a config's label is ignored and must fail. Armed earlier, the object would have no label, a different starting state. The dpseci and pool twins already armed after the create on `main`. One meaning per switch: an assign act does not take; a wire label act does not take | task 3.1 | carries-cost | keep as is | the three assertions are unchanged in the diff |

## 9. Verdict for the synthesis

1. **Command order unchanged on every route: yes**, by code, 30 of 30.
2. **Pinned by a test on every route: no**, 26 of 30. F1 and F2 close the four, by extending one test and adding one.
3. **Do F1 before stage 8.** Stage 8 flips the row choice, and on the portal only the dpbp and dpseci flips would be noticed today.

## Footer

**Read.**
- In full: the brief from the Pass 5 mandate on, twice, since it changed on disk during the pass; `pass1.md`; the seven bead notes; the diffs of `dispatch.rs`, `restool.rs`, `wire.rs`, `portal_backend.rs`, `fake.rs`, `recording.rs`, `act.rs`, `error.rs`, `rollback.rs`, `connect.rs` and `crates/dpaa2-mc/tests`; `families/verbs.rs`; the product half of `wire.rs`; the rollback delta.
- In part: the portal create and connect arms and their tests, the dispatch tests, the restool create tests, `mutation/command.rs`, `mutation/lifecycle.rs`, four mutation family diffs, the CLI error and journal readers, `promotion.rs`, and the integration test diffs.
- By script: every test function body on both sides.

**Deliberately not read.**
- The moved pass tests line by line (path and run edits only, by the ledger), and the pass bodies (Pass 2).
- The mutation family diffs beyond dpsw, dpdmux, dpseci and pool; I saw only the names of the changed tests there.
- The hal frame encoders, and restool's C source.
- Nothing was built or run. No file was changed.

**Open questions.**
1. F5: should the journal file carry the partial marker, or should the field go? Nothing in the product reads it.
2. The comment at `crates/dpaa2-mc/tests/portal.rs`:1175-1179 says the hal names no dpseci object type, so no all-portal dpseci create is tested. `portal_backend.rs`:815 maps one. Can the all-portal contract now include dpseci?
3. F8 was found by reading. Does any planned stage 8 test create a root dpni before a child dpni on the fake?
