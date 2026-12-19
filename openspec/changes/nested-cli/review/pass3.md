# Pass 3 — Spec and docs alignment (nested-cli at 40474ea)

All paths are relative to the repository root.

## Scenario → executing check map

- Checks are in `crates/dpaa2-cli/tests/` unless a prefix says otherwise.
- "floor" means a step of `scripts/checks/quality-floor.sh`.
- "sitting" means a banked 5.10 verdict (40474ea).
- Every named check was confirmed present by a file read or a function-name grep.
- All of them run under `cargo test --workspace` in the floor. Pass 1 counted 2257 passed and 0 failed.

### cli-command-tree
| Scenario | Check |
|---|---|
| First level lists the four parents | trycmd `cli/cases/help.toml` + insta `cli/help.rs::every_command_has_a_help_snapshot` |
| Removed flat command is a usage error | `cli/run.rs::a_removed_flat_command_is_a_usage_error` + trycmd `cli/cases/removed-flat-command.toml` |
| A synonym is refused | `object/table.rs::every_verb_comes_from_the_closed_vocabulary` + `cli/help.rs::the_command_tree_passes_clap_self_check` |
| A mutating verb is absent | `object/table.rs::the_tree_is_the_table` |
| A family without a read has no show | `object/table.rs::the_tree_is_the_table` + dpdbg help snapshot |
| Table cannot drift from the library | `object/table.rs::the_rows_are_library_families_in_library_order` + `the_tree_is_the_table` |
| A bare number is refused | `object/identity.rs::a_bare_number_names_the_form` (+ `a_label_or_a_malformed_number_names_the_form`) |
| Identity of another family refused | `object/identity.rs::an_identity_of_another_family_is_refused` + per-family `show_takes_only_a_*` |
| Config option accepted on every command | `intent/check.rs::every_intent_command_reads_the_configuration_file_option`, `the_configuration_file_option_is_global`, `there_is_no_intent_option` |
| Option name reused is refused | `cli/help.rs::every_option_name_has_one_meaning` (+ self-test `the_option_walk_names_a_reused_name`) |
| Global option after the subcommand | clap global args + in-process tests passing globals after the subcommand (e.g. `mc/version.rs::mc_version_carries_the_three_numbers_in_json`). No dedicated equality test: weak, but exercised |
| Help shows the library default | per-command insta help snapshots |
| A command never waits on input | NO named check (PASS3-F5). src reads no stdin; trycmd runs the real binary with no TTY |
| Board-free command opens no board | `cli/run.rs` help/usage tests with no provider + trycmd `intent/cases/check-*.toml` on the boardless real binary |
| Tests run the product's own path | by construction: every in-process test calls `dpaa2_cli::run` via `tests/common` |
| Command found where its name says | `cli/layout.rs::every_command_has_a_module_at_its_path` (+ self-test) |
| Commands do not reach into each other | `cli/layout.rs::commands_do_not_reach_into_each_other` (+ self-test; see PASS2-F1 for its blind spot) |
| New command is one row and one module | structural (the commands macro table); held indirectly by the two layout tests |
| Attribute name written once | `src/report/mod.rs::an_attribute_has_one_name_in_json_show_and_list` |
| Single-file frontend is gone | the layout tests + the 5.9 cutover; `cli/layout.rs::the_tests_folder_holds_only_folders` |

### cli-output-contract
| Scenario | Check |
|---|---|
| Default is table in a pipe | trycmd `intent/cases/check-valid.toml` + in-process defaults |
| Both forms carry the same facts | paired table/JSON tests per command (e.g. `intent/apply/mod.rs`, `mc/*`) |
| Verbose output does not disturb result | `cli/run.rs::acceptance_wire_level_diagnostics_leave_stdout_one_json_document` + `default_verbosity_leaves_stderr_empty` |
| List never wraps a nested collection | `object/families/lists.rs` + list snapshots |
| Show nests by indentation | dpsw/dpdmux show snapshots |
| Unknown reading is not a zero | `dpmac.rs::an_expected_row_that_did_not_come_reads_unknown_never_zero`; `dpdmux.rs::show_of_a_demux_with_gated_sizes_reads_unknown_never_zero` |
| Undeclared field fails the schema | floor `cli-contract.sh` (`cue vet -c` over every JSON snapshot; 36 output refusal fixtures) |
| Option and key agree | PARTIAL: the macro test covers JSON key ↔ table label; the promised option ↔ report-key test is absent (PASS3-F4) |
| Plain serial terminal gets no escape | `cli/run.rs::a_plain_serial_terminal_gets_no_escape` + color truth table in `src/report/color.rs` |
| NO_COLOR wins | `cli/run.rs::no_color_wins_over_a_color_terminal` |
| Forced color in a pipe | `cli/run.rs::forced_color_into_a_pipe_emits_only_basic_styles`; `json_is_never_colored` |
| (ASCII guarantee) | `cli/ascii.rs::committed_snapshots_are_printable_ascii` |
| Failed command still leaves its Trace | `cli/trace.rs::a_failing_command_still_writes_the_exchanges_before_the_failure` |
| (--trace changes nothing) | `cli/trace.rs::the_option_changes_no_output_and_no_exit`, `an_unwritable_file_refuses_before_the_board_is_asked` |
| Help free of process references | `cli/help.rs::help_carries_no_process_references` + floor `process-refs.sh snapshots|literals` |
| Reserved port explained in plain words | `intent/plan/refusals.rs::a_port_on_a_reserved_dpmac_is_refused` + `error/refusal.rs::every_filled_detail_reads_as_plain_words` |

### cli-error-codes
| Scenario | Check |
|---|---|
| New refusal cannot ship uncoded | `src/error/mapping.rs::the_comparison_names_a_variant_with_no_row` + `error/refusal.rs::the_samples_cover_every_variant` |
| Code cannot be withdrawn silently | `error/catalogue.rs::every_published_code_stays_in_the_catalogue`, `the_comparison_names_a_removed_renamed_or_renumbered_code` |
| Script reads refusal without prose | `error/refusal.rs::a_refusal_set_is_one_json_document_with_an_entry_per_refusal` |
| Firmware refusal keeps raw status | `mc/wait_ready.rs::a_firmware_refusal_is_one_error_document_with_its_status`, `an_error_without_a_firmware_status_has_a_null_one` |
| Explain works without a board | trycmd `cli/cases/explain.toml` + `cli/explain.rs` (4 tests) |
| Negative answer is not a failure | `intent/status.rs::a_diverged_board_answers_no_without_an_error` |
| Refusal changes nothing | `intent/apply/refusals.rs::the_default_allowance_refuses_a_disruptive_plan`, `an_over_budget_intent_is_refused_before_any_command` |
| Mid-run failure distinguishable | `intent/apply/failures.rs::a_rollback_names_what_it_undid_and_what_remains`, `every_apply_that_exits_non_zero_prints_its_coded_report` |
| Unopenable device refuses every board command | `cli/board.rs::a_board_command_is_refused_when_the_device_does_not_open` (walks all leaves) + sitting (5.5.1) |
| Unreadable pending rebind fails status | `intent/status.rs::an_unreadable_rebind_check_fails_with_the_library_code` |

### object-commands
| Scenario | Check |
|---|---|
| Family lists by firmware name | `object/families/lists.rs::list_shows_only_the_objects_of_its_family` (all 16) |
| Empty family lists nothing, exit 0 | `dprc.rs::list_of_a_family_with_no_object_is_the_header_alone` |
| Port shows full surface | `dpmac.rs::show_of_a_converged_kernel_port_reads_its_full_surface` + sitting |
| Switch shows its interfaces | `dpsw.rs::show_reads_attributes_options_interfaces_and_counters_of_a_live_switch` + sitting |
| Absent object is a coded failure | per-family `show_of_an_absent_*_is_a_coded_refusal` (7 files) |
| A read needs no intent | `object/dispatch.rs::a_read_needs_no_intent_file`, `a_dpni_or_pool_show_needs_no_intent_and_leaves_no_mark` |
| Reads leave no mark | `object/dispatch.rs::a_read_leaves_no_mark` (via --trace) |
| Declared MAC reads overridden / no file needed | `dpmac.rs::the_configuration_file_tells_an_overridden_mac` |
| Custody managed / unknown | `pools.rs::show_of_a_declared_label_reads_managed_custody`, `show_without_a_configuration_file_reads_unknown_custody` |
| Invalid config file fails the read | `pools.rs::show_with_an_invalid_configuration_file_is_a_coded_failure`; `dpmac.rs::an_invalid_configuration_file_is_a_coded_failure` |
| Failed attribute read fails the command | `dpni.rs::show_of_a_child_dpni_whose_link_read_fails_is_a_coded_failure`; `wire_reads.rs::a_read_the_board_cannot_give_fails_the_show_with_its_code` |

### mc-commands
| Scenario | Check |
|---|---|
| Objects listed by container | `mc/objects.rs::mc_objects_lists_each_container_as_a_block`, `mc_objects_lists_the_root_once` |
| Unmeasured ceiling is unknown | `mc/capacity.rs::mc_capacity_is_null_where_unmeasured` |
| Forced route is reported | `mc/backend.rs::a_forced_restool_backend_routes_every_family_to_restool` |
| Silent firmware times out, exit 1 | `mc/wait_ready.rs::a_board_that_never_answers_reports_not_ready` |

### system-integration
| Scenario | Check |
|---|---|
| The unit runs one command | `packaging/systemd/dpaa2-provision.service:33`. Inspection only, no automated check (PASS3-F6) |
| Converged board gets names repaired | `systemd/service/apply.rs::a_converged_board_gets_its_names_repaired` |
| Plan previews both halves | `systemd/service/plan.rs::the_plan_lists_the_file_and_the_rename_and_writes_nothing`, `the_board_half_is_the_plan_intent_plan_shows` |
| Refused convergence performs no host step | `systemd/service/apply.rs::a_refused_convergence_performs_no_host_step` (+ `a_failure_while_converging_performs_no_host_step`) |
| Failed udev trigger fails host step | `systemd/service/apply.rs::a_udev_trigger_that_fails_fails_with_the_host_code`, `a_udev_that_cannot_reload_fails_with_the_host_code` |
| MODIFIED naming-by-MAC scenarios | carried: `crates/dpaa2-tools/tests/link_gen.rs` + prior board evidence (unchanged in this span) |

### provisioning-cli (delta)
| Scenario | Check |
|---|---|
| Check needs no board | trycmd `intent/cases/check-valid*.toml`, `check-invalid*.toml` (see CARRY-7 on the "each refusal" claim) |
| Plan applies nothing | `intent/plan/*` on the fake board |
| Plan shows a refusal | `intent/plan/refusals.rs::an_intent_above_a_ceiling_is_refused_with_the_amounts` |
| Apply writes no host file | `intent/apply/converged.rs::apply_writes_no_link_file_and_takes_no_link_option` |
| Status answers by exit code | `intent/status.rs::a_board_apply_converged_is_converged_with_no_changes`, `a_diverged_board_answers_no_without_an_error` |
| Derived object names its source | `intent/plan/objects.rs` + plan snapshots |
| Link connect shows class and source | `intent/plan/wiring.rs::a_fresh_link_is_one_disruptive_connect_from_the_link` |
| Converged port under default name | `intent/status.rs::a_converged_port_under_a_default_name_is_converged`; `intent/apply/converged.rs::a_kernel_name_that_differs_names_the_rename_command` |
| Dry-run classes + headline | `intent/plan/changes.rs::a_port_create_and_connect_carry_their_class_and_the_port` + `plan/mod.rs::the_headline_is_the_rows_on_every_board` |
| Converge refuses above allowed class | `intent/apply/refusals.rs::the_default_allowance_refuses_a_disruptive_plan` |
| dpmac full surface (28 counters) | `dpmac.rs::show_of_a_converged_kernel_port_reads_its_full_surface`, `counters_read_under_their_carried_names` + sitting |
| Shell holds no judgment | `dpmac.rs::a_shown_value_never_reaches_the_plan` |
| dpseci both transports | `dpseci.rs::show_reads_queues_priorities_options_with_a_raw_bit_and_the_api_version` + sitting |
| Refused read fails the command | `dpseci.rs::show_of_a_dpseci_whose_read_the_board_refuses_is_a_coded_refusal` |
| Escaped bit renders beside named options | the same dpseci test + `src/report/cell.rs::dpni_options_are_snake_case_words_then_raw_bits_in_hex` |
| Rebind refused without allowance | `intent/apply/refusals.rs::a_pending_rebind_is_refused_without_the_disruptive_allowance` |
| Consented rebind discharges | banked sitting V-ROLLBACK-1 rev 12 + engine tests from the earlier change; no new CLI test (acceptable carry-over, D15) |
| Link renders from dprc_get_connection | `dpni.rs::show_of_a_root_dpni_reads_its_peer_link_kernel_view_and_attributes` |
| Unreadable connection fails the show | `dpni.rs::show_of_a_dpni_whose_connection_read_fails_is_a_coded_failure` |
| Standing obligation shows as a row | `intent/status.rs::a_pending_rebind_is_a_row_that_leaves_the_answer` |
| Switch detail renders live switch | `dpsw.rs` (5 tests, including unknown-never-blank) + sitting V-DPSW-5 rev 8 steps 0–5 |
| Switched intent previews disruption | `intent/plan/wiring.rs::a_fresh_switched_domain_creates_its_switch` |
| Dry-run names draw against headroom | `intent/plan/budgets.rs` (11 tests); the table side of the census is CARRY-1 |
| Ensure refuses before dispatch | `intent/apply/refusals.rs::an_over_budget_intent_is_refused_before_any_command` |
| Abort policy / dry-run disposition | `intent/apply/failures.rs::an_abort_leaves_every_act_standing`; `intent/plan/invocation.rs::the_failure_policy_defaults_to_rollback` |
| Global + census rows side by side | `intent/plan/budgets.rs::an_exhausted_board_dpbp_pool_is_refused_on_the_summed_draw`, `a_demux_only_dpbp_draw_is_judged_on_the_board_row_alone` |
| Demux detail renders / plan agrees / mux-fed honest | `dpdmux.rs` (6 tests); `intent/plan/wiring.rs::a_due_demux_is_one_row_per_step`, `a_converged_demux_plans_nothing`; `dpmac.rs::show_of_a_demux_fed_port_names_the_demux_and_no_mac_relation` |
| Default rides the ledger / no transport in intent / forced run says so | `intent/plan/invocation.rs::without_a_backend_option_each_family_rides_the_ledger`, `an_intent_naming_a_transport_is_refused`, `a_forced_backend_is_named_and_every_family_rides_it` + `intent/apply/converged.rs::the_backend_line_names_a_forced_backend` |

### quality-floor
| Scenario | Check |
|---|---|
| Reference in a snapshot blocks the floor | floor `process-refs.sh snapshots` (enforcing) |
| Reference in an error string blocks | floor `process-refs.sh literals` (enforcing) |
| Report drifting from schema blocks | floor `cli-contract.sh` |
| Unvetted command is caught | `cli/contract.rs::every_command_has_a_json_snapshot` (+ self-test) |

## Docs verified
- **design.md Open Questions:** all four carry verified answers that agree with README line 62, the family table test, and tasks 5.2/5.8.
  - The WireRead probes: dpci, dpdcei, dpdmai and dprtc get show; dpaiop and dpdbg are list-only.
  - dpni statistics stay in dpaa2-hal, with the gap recorded on bead `dpaa2-controlplane-flx`.
  - The `--trace` file form.
  - The board serial terminal is `TERM=vt220`.
  - Task 6.2 is satisfied.
- **ADR-0029:** atemporal; no commit hashes; cites ADR numbers and bead `zkxr` only.
- **ADR-0018 amendment** (`docs/adr/0018-…md:128-139`): atemporal; cites ADR-0029 only. The hashes at :112 and :141 predate this change.
- **CONTEXT.md:** the operator-surface terms are present (Trace :34, Projection :116, the Plan avoid-list :149).
- **README:**
  - Its one console example is trycmd case `crates/dpaa2-cli/tests/intent/cases/check-readme-example.{toml,stdout}`.
  - The command table and the crate list are current.
- **CLAUDE.md:** the crate list is updated (:33-34).
- **packaging/README.md:** nested commands throughout. The unit, wait-ready and deadlines match the system-integration spec.

## Findings

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| PASS3-F1 (owns PASS1-F5) | `openspec/changes/nested-cli/specs/provisioning-cli/spec.md:135`, `:193` vs `openspec/specs/provisioning-cli/spec.md:164`, `:232` | doc-drift / constraint-hole | task 5.5.1 (bead zkxr.50) + f448aba/64a67fe turned honest-unknown into fail-on-refused-read; the replacement scenarios sit at delta :151 and :211 | carries-cost (archive under openspec ≥2.2.0 refuses the change) | amend the two MODIFIED blocks to name the retired scenarios ("Unprivileged status stays honest", "An unobservable link state stays honest") as superseded; do not copy them back. Alternative: the user pins the archive CLI at 1.5.0 | openspec 1.5.0 AND 2.2.0 `validate nested-cli --strict` both exit 0 |
| PASS3-F2 | `docs/ROADMAP.md:41` (row 20) | doc-drift | task 4.1 (the mc verb is `objects`, not `tree`) | misleads-a-reader | fix-in-change: one word, fixup into the 6.2 docs commit | row 20 names `mc (version, objects, capacity, backend, wait-ready)` |
| PASS3-F3 | `docs/ROADMAP.md:41` (row 20 status tail) | stale | 40474ea (task 5.10 sitting banked) | misleads-a-reader (low) | amend: "archive waits on the board sitting and the epic review" → the epic review alone; same fixup as F2 | row 20 names only the epic review as outstanding |
| PASS3-F4 | `openspec/changes/nested-cli/specs/cli-output-contract/spec.md:67-71` vs `crates/dpaa2-cli/src/report/mod.rs:388` (covers JSON ↔ label only) | constraint-hole | — | carries-cost (vacuous today: object verbs carry no attribute option in this change) | drop-to object-mutations tasks.md 1.1: name the option ↔ report-key walker where attribute options first appear | a test exists whose failure names an object-verb option without an equally named report key |
| PASS3-F5 | `openspec/changes/nested-cli/specs/cli-command-tree/spec.md:120-122` ("A command never waits on input") | constraint-hole (minor) | — | carries-cost | fix-in-change: one trycmd case run with stdin closed | `grep -rn 'stdin' crates/dpaa2-cli/src crates/dpaa2-tools/src` empty; the trycmd case passes |
| PASS3-F6 | `openspec/changes/nested-cli/specs/system-integration/spec.md:18-22` vs `packaging/systemd/dpaa2-provision.service:30,:33` | constraint-hole (minor) | — | carries-cost (the scenario is checked by inspection only; the unit matches today) | drop-to object-mutations tasks.md 4.1 (packaging sweep): a floor grep pinning the unit's ExecStart, or record it as accepted inspection | a check names `dpaa2ctl systemd service apply` as the unit's single ExecStart |
| PASS1-F2 (doc-side) | `crates/dpaa2-verify/src/main.rs:37` | doc-drift | 3a2b4ce + task 4.1 (`--southbound` → `--backend`) | misleads-a-reader | fix-in-change: text-only rustdoc amend, fixup into its commit | `grep -n 'dpaa2-tools 5.5 spelling\|--southbound' crates/dpaa2-verify/src/main.rs` empty of present-tense claims |
| PASS1-F3 (doc-side) | `crates/dpaa2-api/src/plan/connect.rs:532`; `crates/dpaa2-tools/src/engine.rs:744,:1118,:1170,:2776` | doc-drift | d1ad3a6 (the CONTEXT.md avoid-list) | carries-cost | split: amend the 5 span-touched rustdoc lines here (text-only); the ~27 older `dry-run` mentions drop-to object-mutations tasks.md 4.1 as a library vocabulary-sweep line | `grep -rn 'dry-run\|ensure' <the 5 files>` shows renamed wording on the touched lines |

## Carries

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| CARRY-6 | `openspec/changes/object-mutations/tasks.md` (24 lines; 3.5 = create/destroy only, 4.1 = docs + V-DPSW-5 rev 9 only; zero mentions of dpci, dpdcei, dpdmai) | constraint-hole | — | misleads-a-reader (the reads ship claimed but unproven on hardware) | drop-to object-mutations tasks.md: add a 4.x line "after create, run `object dpci\|dpdcei\|dpdmai show` on the board and bank the verdict in the scripted plumbing sitting 4.1 already files" | `grep -nE 'dpci\|dpdcei\|dpdmai' openspec/changes/object-mutations/tasks.md` finds the proof line |
| CARRY-7 (facts only; the user's close-out call) | `openspec/changes/nested-cli/tasks.md:23`; delta `openspec/changes/nested-cli/specs/provisioning-cli/spec.md:5-6` and `:16-20` | doc-drift (spec vs shipped) | — | surfaced, not judged | see the facts below | — |

**CARRY-7 facts:**
- The parked marker (3.1.1, bead `.45`, behind `t799.14`) lives only in tasks.md.
- The delta requirement and its scenario claim the unparked scope:
  - The requirement (`spec.md:5-6`): "check SHALL … report every refusal that needs no board".
  - The scenario (`spec.md:16-20`): "an invalid file reports each refusal with its code".
- Shipped `intent check` runs the loader only.
- If 3.1.1 leaves the change, the requirement sentence and the scenario must be cut back to the loader's refusals before archive.
- If it stays, the text is true for the end state.

## Footer
**Read in full:**
- The brief and the Pass 1 report.
- proposal.md, design.md and tasks.md.
- All eight delta spec files, and the main-spec provisioning-cli around :150-:246.
- ADR-0029 whole, and ADR-0018 :100-:159.
- README whole and packaging/README whole, plus the unit's ExecStart lines.
- ROADMAP rows 20-21 and object-mutations tasks.md whole.
- quality-floor.sh and cli-contract.sh.
- The trycmd case inventory and the readme-example case.
- The test-function inventory of crates/dpaa2-cli/tests.

**Deliberately not read:**
- Snapshot bodies.
- Board-suite script bodies.
- `src/` beyond report/mod.rs, color.rs and the test names in mapping.rs.
- Epic notes and bead texts.
- api/ CUE text.
- The VERDICTS content.

**Open questions:**
1. PASS3-F1: retire the scenarios in the delta, or pin the archive CLI at 1.5.0? The delta amendment is the durable fix.
2. PASS3-F5: does "A command never waits on input" deserve a check, or is it accepted as held by construction?
3. CARRY-7 is deliberately undecided.
