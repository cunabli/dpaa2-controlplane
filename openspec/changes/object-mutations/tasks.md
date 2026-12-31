## 1. Mutating dispatch

- [x] 1.1 Add the nine mutating verb traits, the generic call-then-read-back dispatch with the three exit outcomes, the mutating columns of the family table and their table-against-library test; the read before and after the call and their comparison; the wire-primitive port on the board seam and on the library's fake board; settle the design's open questions from the code and record the answers; a test fails when an attribute option of an object verb has no equally named report key (design D1, D2, D5)
- [x] 1.1.1 A failure partway through a run names the act and the object it was acting on: a failed verb's error carries the attempted act beside the unchanged cause, as a value of the library's contract, attached by one table of the mutating verbs wherever code sequences verbs over the backend ports, with the call sites and the run journal unchanged, so every caller, the frontend included, can say which create, connect or config failed (a stated library exception to presentation only)
- [x] 1.1.2 The intent run's coordinator moves from the frontend into the engine library as one command: it runs the passes in their order under the recording layer and the failure policy and answers with the run's outcome, the pass that stopped it, or the failed step with its act and disposition; the frontend only words the answer; no output changes
- [x] 1.1.3 An object verb is a library mutation: the library reads the object, issues the verb's acts in order, stops at the first failure without undoing, reads again and judges whether the board changed; one table states each family's verbs; the judgment has its Quint statement; the frontend maps the verdict to an exit code and renders (design D2, D5)
- [x] 1.1.4 An accepted act is checked against the board before the verb goes on: the model states issue-then-check and the act orders a verb must follow (the VFIO override before the bind, the plug before the connect), the library forces both by type, and every verb of `dprc` and `dpni` moves onto it; an act the board accepted and does not show fails with its own error code (design D2, D4, D5)
- [x] 1.2 Add the `dprc` verbs: `create`, `destroy`, `assign` (`--to`, `--plugged`, at least one, one library call), `unassign`, `config` (label, locked), `bind --driver kernel|vfio`, `unbind`; the help sentence of `object` (design D3, D4)

## 2. Network interfaces

- [x] 2.1 Add `object dpni create` and `destroy`, with one option per configuration attribute and library defaults only
- [x] 2.2 Add `object dpni connect` and `disconnect`, with refusals mapped to their error codes (design D6)
- [x] 2.3 Add `object dpni config` (label, mac) and `bind`, `unbind`

## 3. The other families

- [x] 3.1 Add `create`, `destroy` and `config` (label) for `dpbp`, `dpio`, `dpcon` and `dpmcp`
- [x] 3.1.1 Tidy what the first family tasks left: the helpers every family uses leave the `dprc` family file of the library, the one-object arguments type has one name and one body in the frontend, and the code only the pool families use leaves the frontend's generic verb file; no behaviour changes
- [x] 3.2 Add `create`, `destroy` and `config` (label) for `dpseci`
- [x] 3.2.1 Families of one shape share one form: the engine library writes create, destroy and label-only config from one row per family; the frontend has the matching form, one structure for a family's option words, and typed ranges for the crypto interface's queue count and priorities; the board-access test derives each command's operands from the command tree
- [x] 3.3 Add `create`, `destroy`, `connect`, `disconnect`, `config` (label) and `unbind` for `dpsw`, with `family.N.I` endpoints
- [x] 3.3.1 Families with interfaces share one form: the engine library writes connect, disconnect and unbind from one row per family, with one interface endpoint type typed by family; the frontend has the matching form; the switch is its first row; no behaviour changes
- [x] 3.4 Add `create`, `destroy`, `connect`, `disconnect`, `config` (label) and `unbind` for `dpdmux`; the pairing the firmware cannot undo is a usage error, and an interface the demux does not have and the disconnect of a network interface are refused before any command
- [x] 3.4.1 The shared forms take the pieces the remaining families need: the plug helper takes an object of any family, the unbind and the label-only config are written on their own in the engine library and the frontend, and the plug default of a connect is stated once in the library; no behaviour changes
- [ ] 3.5 Add `create`, `destroy` and `config` (label) for `dpci`, `dpaiop`, `dpdcei`, `dpdmai`, `dprtc` and `dpdbg`, and `config` (label) for `dpmac`; record each act the library carries and no verb exposes

## 4. Close-out

- [ ] 4.1 Bring the docs up to date: README plumbing examples as `trycmd` cases, the roadmap row status, the list of recorded gaps; file the scripted plumbing pass for the next board sitting as its own item; that sitting also re-sits V-DPSW-5 as rev 9 for the traffic and teardown checks (step 5b onward) the nested-cli sitting left unjudged when a kernel fault hung the board (docs/upstream/findings.md finding 52); the rev 9 capture filter takes `dpaa2ctl` as well as `restool`, because on the portal backend `dpaa2ctl` issues the MC command itself and a restool-only filter sees nothing of it; a floor check pins the provisioning unit to its one `dpaa2ctl systemd service apply` command; the library's doc comments say plan and apply where they still say dry-run and ensure; the restool runner words a failed exit in plain terms (exit code or signal), not as a Rust debug value, because `dpaa2ctl` prints that text in the backend-failure sentence; the sitting builds `dpaa2ctl` with the `board-witness` feature, and V-ROLLBACK-1's next revision refuses to start on a build without it, because the child-population hold its witness needs exists only in that build
- [ ] 4.1.1 The scripted plumbing pass creates a `dpci`, a `dpdcei` and a `dpdmai` and reads each back with `object <family> show` on the board, banking the verdict: those reads ship unproven on hardware because no such object exists at boot
- [ ] 4.2 Run the epic review for the change and resolve its findings as child tasks before archive; close the epic when the change is archived
