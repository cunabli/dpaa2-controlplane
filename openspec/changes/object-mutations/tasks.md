## 1. Mutating dispatch

- [ ] 1.1 Add the nine mutating verb traits, the generic call-then-read-back dispatch with the three exit outcomes, the mutating columns of the family table and their table-against-library test; settle the design's open questions from the code and record the answers (design D1, D2, D5)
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

- [ ] 4.1 Bring the docs up to date: README plumbing examples as `trycmd` cases, the roadmap row status, the list of recorded gaps; file the scripted plumbing pass for the next board sitting as its own item; that sitting also re-sits V-DPSW-5 as rev 9 for the traffic and teardown checks (step 5b onward) the nested-cli sitting left unjudged when a kernel fault hung the board (docs/upstream/findings.md finding 52)
- [ ] 4.2 Run the epic review for the change and resolve its findings as child tasks before archive; close the epic when the change is archived
