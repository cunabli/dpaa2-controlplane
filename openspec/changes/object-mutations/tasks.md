## 1. Mutating dispatch

- [ ] 1.1 Add the nine mutating verb traits, the generic call-then-read-back dispatch with the three exit outcomes, the mutating columns of the family table and their table-against-library test; settle the design's open questions from the code and record the answers; a test fails when an attribute option of an object verb has no equally named report key (design D1, D2, D5)
- [ ] 1.1.1 A failure partway through a run names the act and the object it was acting on: the library carries the attempted act on its error or on the recording of the run, so the frontend can say which create, connect or config failed (a stated library exception to presentation only)
- [ ] 1.2 Add the `dprc` verbs: `create`, `destroy`, `assign`, `unassign`, `config` (label, locked), `bind --driver kernel|vfio`, `unbind`; the help sentence of `object` (design D3, D4)

## 2. Network interfaces

- [ ] 2.1 Add `object dpni create` and `destroy`, with one option per configuration attribute and library defaults only
- [ ] 2.2 Add `object dpni connect` and `disconnect`, with refusals mapped to their error codes (design D6)
- [ ] 2.3 Add `object dpni config` (label, mac) and `bind`, `unbind`

## 3. The other families

- [ ] 3.1 Add `create` and `destroy` for `dpbp`, `dpio`, `dpcon` and `dpmcp`
- [ ] 3.2 Add `create` and `destroy` for `dpseci`
- [ ] 3.3 Add `create`, `destroy`, `connect` and, where the library carries it, `disconnect` for `dpsw`, with `family.N.I` endpoints
- [ ] 3.4 Add `create`, `destroy`, `connect` and, where the library carries it, `disconnect` for `dpdmux`; the uplink pairing the firmware cannot undo is refused before any command
- [ ] 3.5 Add `create` and `destroy` for the remaining families the library carries from the CLI's seam; record each family it does not

## 4. Close-out

- [ ] 4.1 Bring the docs up to date: README plumbing examples as `trycmd` cases, the roadmap row status, the list of recorded gaps; file the scripted plumbing pass for the next board sitting as its own item; that sitting also re-sits V-DPSW-5 as rev 9 for the traffic and teardown checks (step 5b onward) the nested-cli sitting left unjudged when a kernel fault hung the board (docs/upstream/findings.md finding 52); the rev 9 capture filter takes `dpaa2ctl` as well as `restool`, because on the portal backend `dpaa2ctl` issues the MC command itself and a restool-only filter sees nothing of it; a floor check pins the provisioning unit to its one `dpaa2ctl systemd service apply` command; the library's doc comments say plan and apply where they still say dry-run and ensure; the restool runner words a failed exit in plain terms (exit code or signal), not as a Rust debug value, because `dpaa2ctl` prints that text in the backend-failure sentence; the sitting builds `dpaa2ctl` with the `board-witness` feature, and V-ROLLBACK-1's next revision refuses to start on a build without it, because the child-population hold its witness needs exists only in that build
- [ ] 4.1.1 The scripted plumbing pass creates a `dpci`, a `dpdcei` and a `dpdmai` and reads each back with `object <family> show` on the board, banking the verdict: those reads ship unproven on hardware because no such object exists at boot
- [ ] 4.2 Run the epic review for the change and resolve its findings as child tasks before archive; close the epic when the change is archived
