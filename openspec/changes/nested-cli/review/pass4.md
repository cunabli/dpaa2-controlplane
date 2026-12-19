# Pass 4 — Operator surface and board record (nested-cli at 40474ea)

All paths are relative to the repository root. This pass ran with Read/Grep/Glob only. Its two shell checks were run by the main loop; see "Main-loop resolution" at the end.

## Mandate verdicts

**(a) One voice: BROKEN at one seam, held everywhere else.**
- The seam is the `From<&Error>` catch-all at `crates/dpaa2-cli/src/error/report.rs:73`. Through it, 12 of the library's 17 `Error` variants print their library `Display` text as the human sentence.
- Everything routed through `Reason::of` (report.rs:100-108) speaks only catalogue text. `of` fills the catalogue detail, or falls back to the catalogue summary, and never uses the library's words.
- Help, usage and `--explain` text is plain-worded and covered by the scans.
- The full sibling list is under PASS4-F1.

**(b) Catalogue law (R20): HELD.**
- `api/error/published.txt` pins 86 `CODE name` lines.
- `crates/dpaa2-cli/tests/error/catalogue.rs` guards them:
  - `:48` fails on a removed, renamed or renumbered code.
  - `:57` fails on an unpublished code.
  - `:66` is the meta-test that proves the comparison bites.
  - `:84` and `:94` pin unique names and sorted, well-formed codes.
  - `:115` sweeps every entry's full text through the process-reference text scan.
- An unmapped library failure takes `UNCLASSIFIED` (E0001) via the macro catch-all at `mapping.rs:149`.
  - The coverage tests `every_error_variant_has_a_row` and `every_refusal_variant_has_a_row` (`mapping.rs:415`, `:424`, with a meta-test at `:433`) prove that arm is reachable only by a variant the library adds later.
- `--explain` covers every code by construction.
  - Its value parser is a lookup over the embedded catalogue (`cli.rs:129`).
  - An unknown code refuses in plain words.
  - `every_catalogue_code_is_given` (`mapping.rs:452`) closes the loop.

**(c) JSON contract (R7): HELD.**
- `scripts/checks/cli-contract.sh` runs in the floor (`quality-floor.sh:25`). It does four things:
  - It runs `cue vet -c ./...` over api/.
  - It vets every JSON insta snapshot against `#Document`. Zero snapshots counts as a FAIL.
  - It drift-gates `gen/error.json` against a fresh export.
  - It pins the fixture sweeps at 36 output and 6 error refusal fixtures.
- `kind`, `schema_version` and a raw `firmware_status` are asserted at report.rs:270-300 (`firmware_status: 4`).

**(d) Reference ban (R19): HELD.**
- Both scans enforce in the floor (`quality-floor.sh:27-28`), and the scan's self-test runs at `:29`.
- The help-tree walk test is at `crates/dpaa2-cli/tests/cli/help.rs:53`.
- `scripts/checks/process-refs.allow:4-6` has three allowlist rows, each reasoned and legitimate:
  - dpaa2-verify, which is not linked into dpaa2ctl.
  - derive.rs provenance (protected item 5).
  - restool.rs provenance (protected item 5).
- The scan detects stale rows: a row that exempts nothing fails.

**(e) Carry 1:** confirmed as a renderer gap. See CARRY-1.

**(f) Board record: HELD.**
- 11 suites plus `stage-admission.sh` speak the nested spellings. That matches the slot table's suite set.
- The sitting script `models/board/V-CLI-S1-1/V-CLI-S1-1.sh` is committed and slot-gated.
  - It records each act's exit code and PASS/FAIL counts to `record.txt`.
  - It ends slot 8 with `scripts/archive-board-evidence.sh nested-cli-s1 …`, so the scripted-operator rule holds.
  - Its slot table is pinned by `crates/dpaa2-verify/tests/sitting_slots.rs`.
- All 13 nested-cli entries in `models/board/VERDICTS.json` resolve to `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz`.
- The in-repo record is `models/board/evidence/nested-cli-s1-2026-12-19.record.txt`.

## Findings

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| PASS4-F1 | `crates/dpaa2-cli/src/error/report.rs:73` (catch-all); Display texts at `crates/dpaa2-api/src/core/error.rs:21,25,29,37,48,62,77,88,95,112,115,136` | voice | — | breaks-a-claim | fix-in-change (CLI and catalogue only; one parcel with CARRY-2) | unit test: `Reason::from(&e)` for each variant yields catalogue text; `grep -rn 'errno\|copied back\|backend failure\|PER_FDB\|DPSECI_MAX\|client-side' crates/dpaa2-cli/tests/snapshots crates/dpaa2-cli/tests/cli/cases` empty |
| PASS4-F2 | `crates/dpaa2-api/src/core/error.rs:96` (Io through the catch-all keeps "(os error N)") vs `crates/dpaa2-cli/src/error/refusal.rs:81-90` (the same E0002 via KernelBind strips it) | duplicate | — | misleads-a-reader | fix-in-change (fold into F1: route Io through the Detailed slot path; a one-arm change) | both E0002 renderings in a unit test show no `(os error` suffix |
| PASS4-F3 | `crates/dpaa2-cli/src/error/report.rs:274-276` (test pins "backend failure: …" and "status 0x04" wording) | guard-drift | — | carries-cost | fix-in-change (updates with F1; the test locks the jargon in today) | after F1, the test asserts the catalogue sentence |

**PASS4-F1 siblings.** Each `Error` variant that reaches the catch-all, with the text a human reads:

| Variant | Code(s) | Text a human reads | Problem |
|---|---|---|---|
| `Backend(String)` | E0003 | "backend failure: <raw tool stderr verbatim>" | raw stderr passed through |
| `Parse(String)` | E0004 | "failed to parse backend output: …" | seam vocabulary |
| `Config(String)` | E0100 | "invalid configuration: <library-composed reason>" | largest surface; mostly plain but unreviewed |
| `McStatus` | E0400 | "MC command refused with status 0x04" | raw status byte in the sentence; JSON already has `firmware_status` |
| `RestoolGuard` | E0401 | "restool client-side refusal: …" | names the shim process; a catalogue `{detail}` slot keeps the payload without the prefix |
| `PortalBusy` | E0402 | "MC portal busy after N attempts: open() failed : Invalid argument" | raw diagnostic |
| `PortalAmbiguous` | E0403, E0500 | "errno 119 / no status copied back" | CARRY-2 proper |
| `NotCarried` | E0005 | "the portal backend does not support `method_name` yet" | internal method identifier |
| `Io` | E0002 | keeps the errno suffix | see F2 |
| `DpswRefusal` | E0140, E0141 | "flooding and broadcast must be PER_FDB…" | kernel constant names, although the codes already ship plain catalogue summaries |
| `DpseciRefusal` | E0143–E0145 | "…(DPSECI_MAX_QUEUE_NUM)" | C macro name |
| `ContainerDenied` | E0404–E0409 | "backend failure: the child DPRC for `x` was denied: …" | needless prefix; the code and object are already attributed |

**Fix shape** (inside R27, no library change):
- Route every `From<&Error>` arm through `Reason::of`. Unit variants need nothing beyond the arm change.
- Variants whose payload matters get a catalogue `detail` with `{slot}`s and a `Detailed` row. The `enum Error` section of `details!` (refusal.rs:366-368) grows to hold them.
- CARRY-2's fix uses the same mechanism, so one parcel covers both.

## Carries

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| CARRY-1 | `crates/dpaa2-cli/src/intent/plan/mod.rs:63` (`census: JsonOnly<Vec<Census>>`); empty-cell renderer `crates/dpaa2-cli/src/report/mod.rs:179-193` | constraint-hole (renderer gap, CONFIRMED) | — | misleads-a-reader | fix-in-change: lift `census` out of `JsonOnly` and give it a table section in the plan renderer; the JSON document is unchanged | the insta snapshot of the `intent plan` table shows census rows; `cue vet -c` stays green |
| CARRY-2 | sentence source `crates/dpaa2-api/src/core/error.rs:77`; leak point `crates/dpaa2-cli/src/error/report.rs:73`; `api/error/run.cue:4-19` (E0500 has summary and explanation, no `detail`) | voice | — | breaks-a-claim | fix-in-change: add a `detail` to E0500 and E0403 in the CUE catalogue, re-export `gen/error.json`, add `Detailed` rows for `PortalAmbiguous` and `McStatus`; same parcel as PASS4-F1 | `grep -rn 'copied back\|errno' crates/dpaa2-cli/tests` hits no table/stderr text; cli-contract.sh drift gate green after the re-export |
| CARRY-5 | `models/board/V-DPSW-5/V-DPSW-5.sh:120` (`CAP_PROG` filter `comm == "restool"`); the stale assumption is written out at `:111-116` | constraint-hole (tap scope, CONFIRMED) | — | breaks-a-claim for rev 9 | drop-to object-mutations tasks.md 4.1: the rev 9 script's filter becomes `comm == "restool" \|\| comm == "dpaa2ctl"`; the rev 8 script stays as a record (protected 9) | `grep -n 'comm ==' <rev-9 script>` shows both comms; object-mutations tasks.md 4.1 names the widened filter |

Why CARRY-1 is a renderer gap: `JsonOnly` is `#[serde(transparent)]`, so the JSON shape is already right and only the table blanks the census.

Why CARRY-5 matters:
- On the portal backend, dpaa2ctl issues the same `SEND_MC_COMMAND` ioctl (0xc04052e0) itself, under comm `dpaa2ctl`.
- The tap therefore sees only restool read-backs.
- The suite pins no backend.

## Footer

**Read in full:**
- The brief and pass1.md.
- `crates/dpaa2-cli/src/error/{report,mapping,catalogue,refusal}.rs`.
- `crates/dpaa2-api/src/core/error.rs`.
- `crates/dpaa2-cli/tests/error/catalogue.rs` and `tests/cli/help.rs`.
- `api/error/entry.cue`, `run.cue` and `published.txt`.
- `scripts/checks/process-refs.sh`, `process-refs.allow` and `cli-contract.sh`.
- `models/board/V-CLI-S1-1/V-CLI-S1-1.sh`.
- `V-DPSW-5.sh:90-140`.
- Targeted reads of the plan renderer, `report/mod.rs`, `lib.rs`, `cli.rs` and `board.rs`. `board.rs` (E0416) strips the errno suffix and was judged clean.

**Deliberately not read:**
- The other `api/error/*.cue` class files. The pin, drift and fixture gates cover them.
- Suite bodies beyond V-DPSW-5 and the sitting driver.
- Help snapshots.
- object-mutations tasks.md.

**Open questions:**
1. Should `Config(String)` (E0100) keep its library-composed payload verbatim in a `{reason}` slot, or should each Config text be reviewed?
2. Should the E0500 `detail` stay slotless? Its own explanation says the firmware's status does not say which budget ran out.

## Main-loop resolution (added at save)
- **The archive exists:** `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz` is 96,216 bytes, dated 2026-12-19 19:59.
- **The suites keep their checks (R27 carry-over).** A raw count of `expect_*` and `PASS step` lines falls in five suites:

  | Suite | Old count | New count |
  |---|---|---|
  | V-MVP-1 | 42 | 28 |
  | V-POOL-6 | 29 | 17 |
  | V-DPMAC-3 | 20 | 18 |
  | V-DPSW-5 | 19 | 17 |
  | V-DPDMUX-4 | 22 | 21 |

  - Inspection shows the fall is a change of helper, not a loss. The rewritten revisions replace `expect_out` and `expect_line` with `grep … ; check N $?` lines carrying the same labels. V-POOL-6 lines 157–247 show every old check, re-expressed against the nested output: the census rows are read from a JSON extraction into `step-N-census.txt`.
  - The commits (adeb8c8, 461a266, 62528c4) state "each check kept with the command that now carries its fact".
  - 461a266 names its one deliberate drop: a dead V-DPSECI-3 test path whose operand asks for a dpseci the tool cannot create.
  - No assertion loss was found.
