## 1. Skeleton

- [x] 1.1 Seal the records drafted at proposal: ADR-0029 (the operator surface is a public contract), the ADR-0018 amendment (frontend crate apart from the engine library), the two roadmap rows, and the `CONTEXT.md` operator-surface terms
- [x] 1.2 Land the two process-reference scans (committed CLI snapshots; non-test string literals in every crate) as `scripts/checks/` lanes wired into the quality floor in report-only mode, with an allowlist file whose rows carry reasons (design D12)
- [x] 1.2.1 Cut the `dpaa2-tools` library loose from its `render` module, so the frontend move is a rename: the two gates return a typed `Gate`, no library source other than `render.rs` calls it (the binary's `main.rs` still does and moves with it), every test and snapshot is kept, and the board-suite preflights that do not call `render` move to `dpaa2-verify` (rulings on bead `dpaa2-controlplane-zkxr.41`)
- [x] 1.3 Move the frontend verbatim into a new `crates/dpaa2-cli` (`main.rs`, `render.rs`, the render tests and their snapshots); `dpaa2-tools` becomes a library without `clap`; the snapshot diff is empty (design D1)
- [x] 1.4 Introduce the run function and the board provider; add the four parents beside the flat commands, and the global options table with the context built from it (an option enters the table with its behavior, so later tasks add theirs); add the command-tree tests (`clap` self-check, a help snapshot per command, the help reference walk) and the first `trycmd` cases for help, version and usage errors; lay the module tree out by outcome with the commands table macro, and add the two layout tests (module at the command path; no command module imports another) (design D2, D16, D17)

## 2. Output foundation

- [x] 2.1 Add the typed report with its table and JSON renderers (`list`, `show` and tree shapes), `--format`, and the stream discipline: report on stdout, diagnostics on stderr under `-v`/`-q`; a report's fields are declared once through the report table macro that yields the type, its JSON keys and its table labels (design D3, D5, D9, D17)
- [x] 2.1.1 Move the integration tests of `dpaa2-cli` into folders that mirror the source tree, one test program per parent or shared module (`tests/cli/`, `tests/mc/`, and `tests/flat/` for what came with the old frontend, which goes at the cutover); pure moves, snapshots renamed and not re-recorded, every path citing a moved file fixed, and a check that `tests/` holds no loose file (bead `dpaa2-controlplane-zkxr.43`)
- [x] 2.2 Add the color policy as a pure function with its truth-table test, `--color`, the palette, and the ASCII-only guarantee (design D10)
- [x] 2.3 Add the CUE result schema package under `api/` with accept and refusal fixtures, the floor lane that vets every committed JSON snapshot, and the test that fails on a command without a JSON snapshot (design D6)
- [x] 2.3.1 Let every library refusal reach the frontend as its type: the general error type publishes its variant list the way the intent refusal type does, and the refusals that are turned into text inside a general error (switch, crypto, interface option, seat ceiling, pool shrink, port overflow, container denial) are carried as typed variants with unchanged messages; additions only, no decision changed (bead `dpaa2-controlplane-zkxr.44`)
- [x] 2.4 Add the error catalogue under `api/` with its exported, drift-checked JSON; the exhaustive mapping from library errors and refusals to codes, generated from one error-code table macro; the error report in both forms; the five exit codes; `--explain`; the committed code list and its removal test (design D7, D8)
- [x] 2.5 Add `--trace <FILE>`: a JSON exporter in `dpaa2-trace` behind a cargo feature, attached to the backend's capture log when the board is seated, written to the file on success and on failure (design D11)

## 3. The intent parent

- [x] 3.1 Add `intent check`: load and validate the intent file through the config loader with no board, its refusal as a coded report
- [x] 3.1.2 Give every intent refusal its sentence in the error catalogue under `api/error/`, as a `detail` with named slots the frontend fills from the typed refusal; one conversion turns a refusal set into an error report with one coded entry per refusal; the sentences are approved before code uses them (bead `dpaa2-controlplane-zkxr.46`)
- [ ] 3.1.1 Let `intent check` report the compile refusals that need no board: one public function in `dpaa2-api` runs the rule groups that read only the intent, a test holds it to `compile`, and `check` reports each refusal with its code (bead `dpaa2-controlplane-zkxr.45`) [Parked: a board-free check needs the reserved kernel tenant inserted without the board's CPU count, which is a change to the intent model and its Quint twin (bead `dpaa2-controlplane-t799.14`); it runs after that and after 3.1.2, and before the epic review. If the close-out is reached first, the user decides whether it leaves this change.]
- [x] 3.2 Add `intent plan` over the existing dry-run path as a typed report: transitions with classes and headline, admission rows, switch and shared-uplink previews, the failure policy, derivations in plain words with no rule identifier or evidence anchor (design D12)
- [x] 3.3 Add `intent apply` over the existing ensure path with `--allow`, `--on-failure`, `--deadline` and `--prune` in one shared option struct; no link files; the report shows each port's kernel interface name (design D13)
- [x] 3.4 Add `intent status`: board against intent only, obligation rows, the kernel interface name as an observation, exit 0 or 1

## 4. The mc and systemd parents

- [x] 4.1 Add `mc version`, `mc objects`, `mc capacity`, `mc backend` and `mc wait-ready`; rename the options to `--backend auto|restool` and `--root` (design D14)
- [x] 4.1.1 Add one library read that lists every object of a container, so `mc objects` and `mc capacity` read the root's listing once instead of once per family; an addition only, the per-family read keeps its meaning and the snapshots do not change (bead `dpaa2-controlplane-zkxr.47`)
- [x] 4.1.2 Name the intent file by the one global `--config` on every command: the intent commands read it, their own `--intent` goes, and the spec text that kept the file option off the global set is amended in place (bead `dpaa2-controlplane-zkxr.48`)
- [x] 4.2 Add `systemd service plan` and `systemd service apply`: the shared convergence, then the existing link step; the exit code covers both halves (design D13)

## 5. Object read verbs and the cutover

- [x] 5.1 Add the `List` and `Show` verb traits, the generic dispatch, the family table macro and the table-against-library test; land `dprc` as the first family, and `list` for all sixteen families, one module per family under `object/families/` (design D4, D17)
- [x] 5.2 Add `object dpni show`: attributes, the link with its peer and connection state, the kernel binding; counters only if the library exposes the read
- [x] 5.3 Add `object dpmac show`: the port-detail view moved from status, with every counter under its board name
- [x] 5.3.1 Keep the rows of a counter-row mismatch: the library carries each row read with its board name, its value and whether the expected list holds it, and the expected rows that did not come, model first; `object dpmac show` lists them with an EXPECTED column instead of reading `unknown` (bead `dpaa2-controlplane-zkxr.49`)
- [x] 5.4 Add `show` for `dpbp`, `dpio`, `dpcon` and `dpmcp`
- [x] 5.5 Add `object dpseci show`: the crypto surface moved from status
- [x] 5.5.1 State and hold the rule that a command which cannot reach or read the board fails: every command that needs the board exits 3 before any act when the device cannot be opened, under the `board-not-accessible` code for both backends, and no command turns a failed read into `unknown` or a warning (bead `dpaa2-controlplane-zkxr.50`)
- [x] 5.6 Add `object dpsw show`: attributes and the per-interface sub-table moved from status
- [x] 5.7 Add `object dpdmux show`: attributes and the per-interface block moved from status
- [x] 5.8 Add `show` for `dpci`, `dpaiop`, `dpdcei`, `dpdmai` and `dprtc` over the wire-read seam; a read the backend cannot carry leaves that family without `show` and records the gap
- [x] 5.9 Cut over: delete the flat commands and the old renderers; switch the provisioning unit, the packaging notes, the install script and the harness script generator to the new commands; turn the README examples into `trycmd` cases; dissolve what remains of the moved `main.rs` and `render.rs` so no module renders or dispatches more than one command (design D17)
- [x] 5.10 Run one board sitting for everything this change built, before the archive: rewrite the committed suites that call the removed commands (V-HAL-1, V-ROLLBACK-1, V-ADMIT-1, V-DPDMUX-4, V-DPMAC-3, V-DPSECI-3) as new revisions, put V-HAL-1 and V-ROLLBACK-1 back in the vacuity reach, relabel the regenerated V-FIT-1, add `object <family> show` probes for the wire-read families; fix and review what it finds inside this change

## 6. Close-out

- [x] 6.1 Reword every operator-visible string the literal scan reports, across all crates, text only; update the assertions that match them in the same commit; flip both scans to enforcing
- [x] 6.2 Bring the docs up to date: README usage, the crate list in `CLAUDE.md` and README, the roadmap row status, the packaging README; record the verified answers to the design's open questions
- [ ] 6.3 Run the epic review for the change and resolve its findings as child tasks before archive
  - [ ] 6.3.1 Every sentence a human reads, help included, comes from the error and help catalogue under `api/` in one professional style: library error text no longer reaches the human sentence, help moves out of the Rust attributes, `-h` is one short line and `--help` adds the detail, a test holds the size and no-markup rule, and a board-free command runs with stdin closed (bead `dpaa2-controlplane-zkxr.52`)
  - [ ] 6.3.2 The child-population test hold builds only under a non-default feature for board sittings, reads its setting where the binary reads its environment, writes through the injected stderr; a floor step refuses environment reads outside that place; the layout test sees grouped imports (bead `dpaa2-controlplane-zkxr.53`)
  - [ ] 6.3.3 `intent plan` shows the pool census in its table as it does in JSON (bead `dpaa2-controlplane-zkxr.54`)
  - [ ] 6.3.4 A failure partway through `intent apply` names the step that failed (bead `dpaa2-controlplane-zkxr.55`, after 6.3.1)
