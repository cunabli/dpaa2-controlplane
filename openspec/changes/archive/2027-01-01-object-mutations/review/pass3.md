# Pass 3 — Spec, docs and archive readiness

## Findings

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| PASS3-F1 | `openspec/changes/object-mutations/specs/object-commands/spec.md:299-300` ("SHALL take no consent option and SHALL never prompt") AND `openspec/specs/cli-command-tree/spec.md:117-123` ("The `object` commands SHALL assume a privileged operator and SHALL ask for no confirmation") | duplicate | n/a | carries-cost | amend: keep the tool-wide never-prompt law in cli-command-tree; the ADDED object-commands requirement keeps only what the base does not state (no intent file, no rollback, the exit codes, the help warning) or carries a one-line cross-reference. Fold mechanism: delete the overlapping clause from the delta body; readability cost near zero, the scenario set is untouched. | `grep -n 'never prompt' openspec/changes/object-mutations/specs/object-commands/spec.md openspec/specs/cli-command-tree/spec.md` shows the law stated once |
| PASS3-F2 | `openspec/changes/object-mutations/specs/cli-command-tree/spec.md:11-18` (scenarios "A synonym is refused", "A deletion synonym is refused") | unproven | n/a | breaks-a-claim | fix-in-change: no check types `object dpni ls` or `object dpni delete`. The closure tests (`crates/dpaa2-cli/tests/object/table.rs:171` `every_verb_comes_from_the_closed_vocabulary`, `:181` `the_tree_is_the_table`) prove the words are absent from the tree, and `tests/cli/run.rs:39` proves an unrecognized subcommand exits 2 — but only at the top level; the scenario's literal command is never executed, and "A deletion synonym is refused" is NEW in this delta. One trycmd case pair (e.g. `tests/cli/cases/object-dpni-delete.toml`, `object-dpni-ls.toml`) closes it. | the two cases exist, assert exit 2 and the unrecognized-subcommand sentence, and pass under the cli-contract lane |

No other finding. The four delta files validate against shipped code; the ADRs read atemporal and cite stable ids (bead ids, ADR numbers, suite names, baseline docs — no commit hash, no worktree path); the ADR-0030 matrix is held by `crates/dpaa2-cli/tests/object/table.rs:347` `the_matrix_is_the_roles_and_the_tree` (with the self-check `:354`) and the role-to-model pin `crates/dpaa2-verify/tests/ledger_lint.rs:195-225`; `docs/ROADMAP.md:42-43` rows 21 and 22 state what landed (including the honest V-DPSW-5 non-pass) and the row-22 content matches protected decision 1; the `CLAUDE.md:33` dpaa2-tools line now names the orchestration; task 3.8's claim is held by `tests/cli/help.rs:387` `every_option_states_its_default_one_way` and the root tasks 3.9.x by the `on_another_root_*` tests (`tests/object/families/dpni.rs:859`, `tests/intent/status.rs:247`, `crates/dpaa2-api/src/plan/connect.rs:1300`).

## Carries

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| CARRY-2 | Four passages, no bracketed note on any: (1) `proposal.md:34-36` "This change alters no business logic. Each verb calls a library operation that exists today; where the library carries no operation for a family and verb, the verb is absent and the gap is recorded, never filled here." (2) `proposal.md:38-41` "Out of scope: … and any library operation the families lack today." (3) `proposal.md:58-62` "**Crates**: `crates/dpaa2-cli` — verb traits, per-family argument and report types, table rows, error-code mappings … Two stated library exceptions: …" (4) `design.md:3-9` "This change extends that machinery in the frontend. In the library it adds one thing: the mutation …" | doc-drift | (1),(3): R49–R52 and tasks 1.1–1.1.4 (the verb traits are traits of the engine library per design D1 itself; dpaa2-tools +8,212, dpaa2-api +3,196, dpaa2-mc +661 landed). (2): task 3.5.2 (the wire seam's create gains the `dpio` shape — an operation the family lacked, filled here). (4): task 1.1.2 (the intent-run coordinator moved into the engine library as `orchestration/pipeline.rs`) and task 3.9.1 (the root contract method on every backend). | misleads-a-reader | fix-in-change: one bracketed supersession note per passage, in the style of the existing `[SUPERSEDED — …]` note at `design.md:313-315`. Nothing else in design.md states an overturned decision: D1–D7, the Non-Goals and the debts paragraph match the rulings and protected items 1–2. | `grep -n 'SUPERSEDED' openspec/changes/object-mutations/proposal.md` returns three hits at the passages; `grep -n 'SUPERSEDED' openspec/changes/object-mutations/design.md` returns the Risks note plus one in Context |
| CARRY-3 | `README.md:61-68` rows, `README.md:74-78` paragraph, `docs/adr/0029-…:85-91` decision 9, `api/README.md:103-106` invalid rule | voice | n/a | n/a | No fix. Per item: README rows — right against the table tests (row 62 "every family but dpaiop" holds because dpdbg gained a show, `tests/object/families/wire_reads.rs:126`; dpaiop list-only, `tests/object/table.rs:210`); plain words, no jargon. README paragraph — right against D2/D5 ("fails with its own error code when the board accepted an act and does not show it" = E0423/E0424 behavior, `wire_verbs.rs:674`; "A later intent apply may undo what they did" = the help warning, `tests/cli/help.rs:67`). ADR-0029 decision 9 — states exactly the shipped mutation (read, acts in order, per-accepted-act check, read again, judge; frontend maps the verdict), matching `orchestration/mutation/command.rs` and the exit-mapping tests; active voice, no jargon. api/README invalid rule — right: refused values are catalogue sentences (`tests/cli/help.rs:575` `no_help_text_is_written_in_the_source`; commit 'fix(cli): a bad --deadline or --timeout is refused in plain words'). No sentence is wrong or dev-jargon. | reads already done; the cited tests pass under the floor |
| CARRY-6 | Deltas vs `openspec/specs/` | doc-drift | n/a | breaks-a-claim if wrong | Archive-ready, one defect = PASS3-F1. MODIFIED x4, each a whole-requirement restatement: cli-command-tree "closed vocabulary" — base:27-40; "This change SHALL expose `list` and `show` only" deliberately replaced by full exposure, base scenario "A mutating verb is absent in this change" deliberately replaced by "A deletion synonym is refused" (the old scenario contradicts the new SHALL). cli-command-tree "One table" — base:42-56; body restated whole, base scenario "A family without a read has no show" (dpdbg) deliberately replaced because dpdbg gained a show this change, and "and this change exposes" deliberately dropped from the drift scenario. mc-backend — base:354-375; only "(the root constant today, `CONNECT_ANCESTOR`)" → "(the root container of the run)", scenarios verbatim (commit 'docs(spec): two requirements name the run's root, not a constant'). reconciler — base:725-746; the same one-parenthetical change, scenarios verbatim. ADDED x8 in object-commands: the base object-commands spec (3 requirements, all reads) states none of their SHALLs; cli-command-tree base states one of them (the never-prompt clause) = PASS3-F1. | `openspec validate object-mutations --strict` stays valid after the F1 trim; header grep matches base headers |
| CARRY-9 | `design.md:392-413` (Not offered; exposed by no verb), `crates/dpaa2-tools/src/orchestration/mutation/table.rs`, restool `scripts/ls-main` | unproven | n/a | breaks-a-claim if an act were missing | Promise HOLDS: no operator act needs restool. Act table below. The two weighed items: (a) `restool dprc sync` (ls-main :473, :722, :1023, :1197) — no dpaa2ctl verb (listed, user-accepted gap, `design.md:406-409` "Its rescan has no verb"); the same bus write is carried inside `intent apply` (`crates/dpaa2-api/src/contract/wire.rs:195-196` `Primitive::Rescan`, issued by the engine per `contract/mc.rs:619` "destroy … then a bus `sync`", implemented at `crates/dpaa2-hal/src/sysfs.rs:60-68` with the restool-parity citation), and the object verbs replace ls-main's sync-after-plug with the per-act read-back check (D2); V-OBJECT-1 (200/200 banked) showed the kernel takes plugged objects without a sync. (b) ls-delete's driver release (a sysfs `unbind` write, ls-main:1176-1178, not a restool command): carried by `object {dpni,dprc,dpsw,dpdmux,dprtc} unbind`; for the pool families there is no unbind verb — the listed, user-accepted gap `design.md:402` — and the blocked piece is a sysfs write, not restool, so the restool promise stands. Disposition: no fix; the rescan and pool-unbind gaps stay recorded where they are (protected item 7). | act table below; `grep -n 'rescan has no verb' openspec/changes/object-mutations/design.md` |

## Carry 9 — restool acts of ls-main and their dpaa2ctl carriers

| restool command (ls-main site) | Issued by | dpaa2ctl carrier |
|---|---|---|
| `dpmcp create` (:111) | addni/addsw/addmux companions | `object dpmcp create` (leaf: created plugged) |
| `dpio create` (:134) | companions | `object dpio create` |
| `dpbp create` (:153) | companions | `object dpbp create` |
| `dpcon create --num-priorities=2` (:165) | companions | `object dpcon create --num-priorities 2` |
| `dprc assign --object --plugged=1` (:117,:146,:159,:172,:369,:583,:830) | all add flows | the leaf create's own plug, or `object dprc assign <obj> --plugged true` |
| `dprc connect --endpoint1 --endpoint2` (:182) | addni/addsw/addmux | `object dpni|dpsw|dpdmux|dpci connect` (plugs unplugged ends first) |
| `dprc list [--full-path]` (:187,:1038,:1087) | listni/listmac/delete | `object dprc list`, `mc objects` |
| `dprc show <dprc>` (:126,:265,:1043,:1094) | all | `object <family> list --container`, `object dprc show` |
| `<family> info` (:203,:215,:242,:251) | listni/listmac | `object <family> show` |
| `dpni create` (:814) | addni | `object dpni create` |
| `dpni update --mac-addr` (:820) | addni | `object dpni config --mac` (survives the probe, design D3) |
| `dpsw create` (:551) | addsw | `object dpsw create` |
| `dpdmux create` (:348) | addmux | `object dpdmux create` |
| `dprc set-label` (:372,:586,:833) | add flows | `--label` on create, or `object <family> config --label` |
| `<type> destroy` (:1182) | delete | `object <family> destroy` |
| `dprc sync` (:473,:722,:1023) | add flows, delete (:1197 via raw sysfs) | none as a verb (accepted gap design.md:406-409); the act is carried inside `intent apply` (`wire.rs:195`, `sysfs.rs:67`) and the verbs' read-back checks make the sync-after-plug unnecessary (V-OBJECT-1) |
| `--mc-version` (:1292) | preflight | `mc version` |

Non-restool acts of ls-main: the sysfs driver unbind (:1176-1178) → `object <family> unbind` for dprc/dpni/dpsw/dpdmux/dprtc; absent for pool families (accepted gap design.md:402, and the blocked write is sysfs, not restool).

## Scenario-to-check table

object-commands ADDED (delta file `openspec/changes/object-mutations/specs/object-commands/spec.md`):

| Requirement | Scenario | Executing check | Exists |
|---|---|---|---|
| Created and destroyed | A create needs only what has no default | `tests/object/families/dpni.rs:289` `a_root_create_answers_with_the_new_interface_as_read_back`; `dprc.rs:252` | yes |
| Created and destroyed | A missing required option is a usage error | `wire_verbs.rs:206`; `dpsw.rs:505`; `dpdmux.rs:508`; `dpseci.rs:323` | yes |
| Created and destroyed | A family that cannot be created has no create | `dpmac.rs:483` `the_help_names_no_create_and_no_destroy` | yes |
| Created and destroyed | A family the board cannot create is list only | `tests/object/table.rs:210` `the_aiop_help_names_list_only_and_says_why` | yes |
| Created and destroyed | A family with no endpoint is created plugged | `wire_verbs.rs:154`; `pools.rs:307` | yes |
| Created and destroyed | The plug of a create can be skipped | `wire_verbs.rs:160`; `pools.rs:318`; `dpseci.rs:275` | yes |
| Created and destroyed | A second clock is refused before anything is sent | `wire_verbs.rs:311`; library `mutation/families/dprtc.rs:53`, `dpdbg.rs:53` | yes |
| Created and destroyed | A crypto interface the kernel would refuse is not plugged | `dpseci.rs:504` | yes |
| Created and destroyed | The same create unplugged, or in a child, is carried out | `dpseci.rs:523`, `:533` | yes |
| Created and destroyed | A family with an endpoint is created unplugged | `wire_verbs.rs:271` `a_communication_interface_create_has_no_plug` | yes |
| Connected and disconnected | A network interface is connected to a port | `dpni.rs:471` | yes |
| Connected and disconnected | A connect that leaves the plugged state alone | `dpni.rs:495` | yes |
| Connected and disconnected | An interface endpoint written second is a usage error | `dpni.rs:550` (asserts the "connect it from its own family" sentence) | yes |
| Connected and disconnected | A switch interface is connected to a port | `dpsw.rs:678` | yes |
| Connected and disconnected | An interface the switch does not have is refused | `dpsw.rs:717`; library `mutation/families/dpsw.rs:425` | yes |
| Connected and disconnected | The pairing the firmware cannot undo is refused | `dpdmux.rs:686` | yes |
| Connected and disconnected | An interface the demux does not have is refused | `dpdmux.rs:711`; library `mutation/families/dpdmux.rs:386` | yes |
| Connected and disconnected | A downlink cannot be disconnected | `dpdmux.rs:763`; library `dpdmux.rs:438` | yes |
| Connected and disconnected | Two communication interfaces are connected | `wire_verbs.rs:584` | yes |
| Connected and disconnected | Ends with different priority counts are refused | `wire_verbs.rs:629`; library `mutation/families/dpci.rs:228` | yes |
| Connected and disconnected | A communication interface cannot face itself | `wire_verbs.rs:645` | yes |
| Moved between containers | The destination is named | `dprc.rs:290`, `:317` | yes |
| Moved between containers | A missing direction is a usage error | `dprc.rs:331` `an_assign_takes_its_container_by_option_and_something_to_do` | yes |
| Moved between containers | An object is plugged where it stands | `dprc.rs:303` | yes |
| Moved between containers | A plug the kernel would refuse is not issued | `dprc.rs:680` | yes |
| Moved between containers | An assign that names nothing to do is a usage error | `dprc.rs:331` (second arm) | yes |
| Config | Two attributes change in one call | `dpni.rs:602` | yes |
| Config | A label on a family with no other attribute | `pools.rs:444`; `dpdmux.rs:626`; `wire_verbs.rs:468` | yes |
| Config | An attribute the family cannot set is refused by the parser | `dpsw.rs:550`; `dpseci.rs:400` | yes |
| Bind/unbind | A switch is taken from its driver | `dpsw.rs:845` | yes |
| Bind/unbind | A container is handed to VFIO | `dprc.rs:394` `a_bind_reads_back_the_driver_from_the_kernel` | yes |
| Read-back answer | A create shows the values the operator did not type | `dprc.rs:252`; `dpni.rs:289` | yes |
| Read-back answer | A family without a read still creates | `src/object/read_back.rs:1096`, `:1124` (no-read family and backend-without-the-read, both answer from the list) | yes |
| Read-back answer | An absent object is refused before any act | `src/object/read_back.rs:1069`; family tests `dpni.rs:422,:541,:586,:639`, `pools.rs:431,:469`, `dprc.rs:513`, `dpseci.rs:428`, `wire_verbs.rs:441`, `dpmac.rs:469`; library `mutation/command.rs:686` | yes |
| Read-back answer | A refusal that left the board as it was says so | `dprc.rs:446`; library `mutation/command.rs:738`, `verdict.rs:170` | yes |
| Read-back answer | An accepted act the board does not show is a failure | `dpni.rs:652` (mac_not_set path), `dpseci.rs:463`, `wire_verbs.rs:674` (disconnect arm, Exit::Refused E0424) | yes |
| Read-back answer | A later act waits for the earlier one to show | `dprc.rs:546-630` (override_not_taken / `a_bind_that_does_not_bind…`) | yes |
| Read-back answer | A refusal that changed the board says so (exit 4) | library `mutation/command.rs:746`, `verdict.rs:187`; frontend `wire_verbs.rs:674` connect arm (Exit::Failed E0423) | yes |
| Ask nothing, undo nothing | A destroy runs without confirmation | `dprc.rs:277` | yes |
| Ask nothing, undo nothing | A destroy that leaves the object listed is a failure | `src/object/read_back.rs:1113` `a_destroy_that_still_lists_its_object_exits_4`; library `verdict.rs:143`, `command.rs:726`, `verbs.rs:259` | yes |
| Ask nothing, undo nothing | A part-done bind is reported, not undone | `dprc.rs:427` | yes |
| Ask nothing, undo nothing | The warning is in the help | `tests/cli/help.rs:67` | yes |
| One act of the library | A backend that cannot carry the act refuses it | `crates/dpaa2-mc/src/portal_backend.rs:2237` + `crates/dpaa2-mc/tests/not_carried_surface.rs:38` | yes |
| One act of the library | A family carried only by the wire port is created | `wire_verbs.rs:154` (dpdbg among its families) | yes |

cli-command-tree MODIFIED:

| Requirement | Scenario | Executing check | Exists |
|---|---|---|---|
| Closed vocabulary | A synonym is refused (`ls`) | indirect only: `table.rs:171` + `run.rs:39` — no check types it | no → PASS3-F2 |
| Closed vocabulary | A deletion synonym is refused | indirect only, same pair | no → PASS3-F2 |
| One table | A family the board cannot create or read has only list | `table.rs:210` | yes |
| One table | The table cannot drift from the library | `table.rs:155` `the_rows_offer_exactly_the_mutating_verbs_the_library_carries` (no `#[ignore]`, pass 1) | yes |

mc-backend and reconciler MODIFIED (delta changes only the root parenthetical):

| Requirement | Scenario | Executing check | Exists |
|---|---|---|---|
| McControl ancestor-explicit | A cross-container connect names the ancestor | `crates/dpaa2-mc/src/restool.rs:2779`; run-root variant `crates/dpaa2-api/src/plan/connect.rs:1300` (task 3.9.3) | yes |
| McControl ancestor-explicit | Child-issued connect without the gate is a typed refusal | `crates/dpaa2-api/src/plan/connect.rs:1355` | yes |
| dpni↔dpni links representable | A cross-container link plans connect at the ancestor | `plan/connect.rs:1176`, `:1279`; `crates/dpaa2-tools/src/engine.rs:3359` | yes |
| dpni↔dpni links representable | An MC-refused pattern surfaces as a typed refusal | `plan/connect.rs:1355` and the `TopologyLockGate` mapping `families/dprc.rs:192-208` | yes |

## Pass 1 doc-side hits, dispositioned

- PASS1-F1 (flx entry says the runner prints a debug value): concur, amend the bead entry with a done line; the repo-side text is already right (commit 'fix(mc): a failed restool run says its exit code in plain words').
- PASS1-F2 (t4s `Acting` retirement condition incomplete): concur, amend the bead; no repo doc cites the stale condition.
- PASS1-F3 (frontend defaults from the adapter crate): doc side concurs with drop-to flx; design.md's two protected debts do not cover it and need no edit (a third debt of another kind; Pass 2 judges the code side).
- PASS1-F4 (floor runs `cargo doc` without `-D warnings`): concur drop-to flx; no spec or ADR claims the floor matches CI on this flag, so no doc edit here.

## Footer

**Read:** the brief and pass1 in full; proposal.md, design.md, tasks.md whole; all four delta spec files whole; the base requirements they modify (`cli-command-tree/spec.md:20-128`, `mc-backend/spec.md:348-382`, `reconciler/spec.md:718-752`) and the base object-commands spec (`:44-73` plus all headers); ADR-0030 whole; ADR-0029:60-114; ADR-0010:15-110 (grep window); ADR-0006:19-114 (grep window); ADR-0003 status and §6; README.md:40-84; api/README.md:85-124; docs/ROADMAP.md:37-47; CLAUDE.md crate lines; `tests/object/table.rs:140-229`; `tests/object/families/dpni.rs:541-585`; `tests/object/families/wire_verbs.rs:655-699`; ls-main:39-200 (grep), :1140-1239; targeted test-name greps across dpaa2-cli tests and dpaa2-tools orchestration.

**Deliberately not read:** `mutation.qnt` and `models/` (Pass 4); the board ledger row bodies and VERDICTS.json (Pass 4); snapshot file contents beyond the dpaiop and assign help snaps; the bodies of most tests whose names and assertion sites sufficed; ls-main:200-1136 except the grep windows; dpaa2-mc/dpaa2-api hunk classification (Pass 2).

**Open questions:**
1. ADR-0003's status line now reads "§6 amended 2027-01-01 by `object-mutations`". Two earlier amendment dates already sit in that line (pre-existing convention), but the brief's criterion says "no date of a past change". Synthesis call: convention or defect. If defect, the fix is dropping the date and keeping "by `object-mutations`".
2. The two synonym scenarios (PASS3-F2): if the judge reads the tree-closure test plus the generic unrecognized-subcommand case as a sufficient executing chain, F2 downgrades to no-finding; this pass reads the spec-as-Gherkin rule (project CLAUDE.md rule 5) as wanting the literal command typed once.
3. Whether `dpni connect` second-endpoint coverage for a bare `dpsw.0` (object, not interface) is exercised anywhere — `dpni.rs:550` covers the interface and a wrong-family object; not confirmed for a hub object identity. Not verified in source, so noted here rather than as a finding.
