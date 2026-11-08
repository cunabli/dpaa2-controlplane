# Pass 1: residue, deferrals, and verify re-run (`interface-descriptor-ir`)

Every gate passed. HEAD is b560270, the same commit the review covers. The only untracked entries are the four the brief lists as out of scope. I found five things, none of which breaks a claim: two docs or names that mislead a reader, and three guard gaps that carry cost.

## Findings

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| PASS1-F1 | crates/dpaa2-verify/tests/ioctl_policy.rs:35, :39, :65-66 | stale | 0e7f336 (task 2.2: `parse_verbs` now reads `gen/dpaa2.json`); 94b930a (2.3: the md is a rendering) | misleads-a-reader | amend: rename the test `md_section2_keys_match_the_quint_verb_catalogue` → `ir_verb_keys_…`, the variable `md_keys` → `ir_keys`, and the assert text "md §2 verb keys … disagree" → "IR verb keys …". The comment on line 58 was already updated in the change; these names were missed. | `grep -nE 'md_\|md §2' crates/dpaa2-verify/tests/ioctl_policy.rs` returns nothing; `cargo test -p dpaa2-verify --test ioctl_policy` stays at 6 passed |
| PASS1-F2 | data/README.md:25-26, :17-18, :30-31 | doc-drift | 523accc (task 3.3 added `evidence.cue`, which `mc_census.py --evidence` generates; the README landed earlier, at 7e9ab57 in task 2.4) | misleads-a-reader | amend: (a) lines 25-26 say all fact files come from `mc-ioctl-policy.py --extract`, but evidence.cue:1 says `mc_census.py --evidence`; (b) the `lx2160a/*.cue` layout line does not list evidence; (c) "Changing a fact" step 1 has no re-harvest step for when a families/*.rs citation changes | `grep -n 'mc_census.py --evidence' data/README.md` finds a match |
| PASS1-F3 | scripts/checks/descriptor-ir.sh:50-55 | guard-drift | n/a | carries-cost | follow-up bead: the gate never re-runs the harvester (`grep mc_census scripts/` finds nothing). If someone edits a fixture citation comment in `crates/dpaa2-hal/src/families/*.rs` without re-running `--evidence`, evidence.cue goes stale and the floor stays green. The fix is to run `python3 -I models/helpers/mc_census.py --evidence` before the `git diff` step. It runs offline over the corpus and restool headers, and its output is byte-identical on rerun. This is the leftover ungated citation class the synthesis mandate asks about. | Change one `@L` citation in a families file in a scratch tree; `sh scripts/checks/descriptor-ir.sh` should FAIL with `stale: data/dpaa2/lx2160a/evidence.cue` |
| PASS1-F4 | scripts/checks/descriptor-ir.sh:65-80, against openspec/changes/interface-descriptor-ir/design.md:104-105 | simplify (a ceiling with no marker) | n/a | carries-cost | fold into F3. The gate's step 5 only checks that the file exists and has at least N lines. Design D6 promises that every citation is checked against the corpus. The stronger check (the cited line is a CMD/RSP frame that crosses a whitelist row) exists only in the harvester at models/helpers/mc_census.py:258-265, which runs only by hand. Running the harvester in the gate covers it; otherwise mark the ceiling with a `ponytail:` comment. A wrong path, the V-DPBP-2 class, does refuse today. | Covered by the F3 test, or `grep -n 'ponytail:' scripts/checks/descriptor-ir.sh` finds a match |
| PASS1-F5 | scripts/checks/descriptor-ir.sh:43-47 | guard-drift | n/a | carries-cost | follow-up bead (Pass 2 should judge it): the refuse sweep throws away stderr and accepts any failure, so a refuse fixture that breaks for an unrelated reason (a syntax or import error) still counts as refusing. Today each fixture does refuse on its intended constraint (shown below). The fix is to pin an expected error substring per fixture, e.g. an `// expect:` header that the gate greps for. | Add a stray token to one refuse fixture in a scratch tree; the gate should FAIL |

Each fixture refuses for the right reason. Output captured in the session scratchpad (fixtures.txt):
- **refuse_double_match:** `MaxItems(1)` on `resolution.candidates."dpsw.get_taildrop"`
- **refuse_zero_match:** `MinItems(1)` on `dpni.set_tx_confirmation_mode`
- **refuse_evidence:** `MinItems(1)` on `row.evidence`
- **refuse_fw:** conflict between 10.39.0 and 10.37.0
- **refuse_provenance:** required `row.provenance` is missing
- **refuse_word:** conflict between 5489 and 5490
- **accept:** vets clean

## Clean sweeps (no findings)

- **Document parsing:** the only `include_str!` targets in hal and verify are `data/dpaa2/lx2160a/gen/lx2160a.json` (whitelist_sweep.rs:27, ioctlpolicy.rs:27) and `data/dpaa2/gen/dpaa2.json` (ioctlpolicy.rs:30). No `docs/baseline` path is `include_str!`'d anywhere.
  - `POLICY_MD` is gone. `parse_verbs` still exists (ioctlpolicy.rs:152), but it now takes JSON (`serde_json::from_str`) and the old md parser has been removed.
  - The Python helpers read only the exported JSON, vendor sources, and the corpus. `--out docs/baseline/mc-ioctl-policy.md` (mc-ioctl-policy.py:675) is where the renderer writes, not something it reads.
  - Other `docs/baseline` mentions are allowed: ledger_lint.rs:44-66 (protected item 14); generate.rs:488 and ioctl_policy.rs:188 (operator pointer strings, item 9); restool.rs comments that predate the change.
  - Pre-existing md readers outside this change (ledger.rs, intent/lint.rs, dpaa2-config doc_examples.rs reading README/ADR-0013) are out of scope.
- **Scaffolding:** across the 68 change-touched files there is no `todo!`, `unimplemented!`, `dbg!`, `#[allow(dead_code)]`, TODO, FIXME, or new commented-out code. The `#[allow(clippy::too_many_lines)]` lines each carry a reason. The `eval` noqa in mc-ioctl-policy.py:427 predates the change (7f86980).
- **Module spelling:** `nxp/dpaa2` appears nowhere. The only `cunabli/dpaa2` hits are GitHub URLs for `cunabli/dpaa2-controlplane` (Cargo.toml, README, SECURITY, CONTRIBUTING, systemd unit), not the CUE module.
- **Mise pin:** no doc states a repo-tracked pin as fact. ADR-0026:62, proposal:32/:70, spec:71 and design:86/113/117 say only "pinned via mise", which matches the workspace config (`cue = "0.17.1"` at <workspace>/.config/mise/config.toml:8), and the repo has no mise.toml.
- **md as a code input:** proposal.md:8 and design.md:9-10 describe the state before the change, as Why/Context sections should. No doc claims the md is still read by code.
- **`ponytail:` markers:** the change added none, and the only unmarked simplification is the F4 ceiling.

## Gate re-run results

All captures are in the session scratchpad.

| command | result | headline |
|---|---|---|
| `sh scripts/checks/quality-floor.sh` (qf.txt) | exit 0, PASS | Ran in order: shell-sanity, shellcheck-suite, label-lookups, string-slots, gate-coverage, **descriptor-ir.sh** ("PASS: descriptor-ir"), cargo build, fmt --check, clippy, clippy --tests, doc |
| `cargo test -p dpaa2-hal -p dpaa2-verify` (test.txt) | exit 0 | 400 passed, 0 failed, 0 ignored across 29 suites. hal: unit 95, compile_fail 1. verify: unit 162, ioctl_policy 6, lastverbs_trace 1, ledger_lint 2, plus 22 other suites all ok; doctests 0. Every suite is green. |
| second `sh scripts/checks/descriptor-ir.sh` (dir2.txt) | exit 0, PASS | `git status --porcelain -- data/` shows 0 lines, so export is idempotent with zero diff |
| `pnpm openspec validate interface-descriptor-ir` (osv.txt) | exit 0 | "Change 'interface-descriptor-ir' is valid" |
| `python3 -I models/helpers/mc-ioctl-policy.py --extract` (extract.txt) | exit 0 | Rewrote the residents (whitelist, provenance, resolution and the rest); `git status -- data/` is clean afterwards, so 1.3 determinism holds byte for byte |
| `python3 -I models/helpers/mc_census.py --out-dir <scratchpad>/census` (census.txt) | exit 0 | Decoder self-check OK (0x8311/0x8051); **34 files / 99,114 commands attributed**; 0 unattributed in every corpus dir (46792 + 5 + 2536 + 47364 + 2417 = 99114); 0 parse problems |
| `models/board/` before vs after | identical | `git ls-files -s models/board` hash unchanged; `git diff --quiet -- models/board` passes |
| evidence row count (extra) | — | evidence.cue has 406 `@L` occurrences (203 definitions plus 203 armed references) and 0 `@F`, so all 203 rows are line-addressed |

## The five pre-logged carries

1. **cue pin deferral:** recorded on bead `dpaa2-controlplane-iiy.1.1`, comment of 2026-11-08 18:04: the pin lives in the workspace mise config "FOR NOW … A repo-tracked pin remains the banked preference and can land later". The bead's description and close reason still say "repo-tracked mise.toml" / "repo pin", but that is bead history and the 18:04 comment overrides it. The record **names no revisit trigger**, and data/README.md never says where cue comes from, so on a fresh clone the gate fails with "cue not available through mise" (descriptor-ir.sh:33).
   - Classification: worth fixing, cheaply. One line in data/README.md or ADR-0026 saying where the pin lives, plus a trigger such as the first CI runner or the first clone outside this workspace. Not a re-litigation of the call.
2. **The 7 fixtures** in `data/_fixtures/`, mapped to spec scenarios (`specs/interface-descriptor-ir/spec.md`):

   | fixture | spec scenario |
   |---|---|
   | refuse_word | :53, mis-derived word; also the :22 cross-source class |
   | refuse_fw | :39, off-reference firmware |
   | refuse_double_match | :59, ambiguous resolution |
   | refuse_zero_match | :59 (exactly-one) and the mc-backend spec.md:25 "verbs resolve inside the whitelist" |
   | refuse_provenance | :105, missing provenance |
   | refuse_evidence | :118, evidence arms portal rows |
   | accept | non-vacuity guard |

   The sweep at descriptor-ir.sh:40-47 globs all seven, and the accept fixture vets clean.
   - Classification: recorded-acceptable. It covers more than task 1.2's four classes (tasks.md:14-21). One caveat is F5.
3. **`data/dpaa2/invocations.cue`:** generated (its header at line 1 names `mc-ioctl-policy.py --extract`). It is checked against the schema (`#Invocation` at schema.cue:89; the verb-membership constraint at :102), exported (dpaa2.json:811 `"invocations"`), and covered by the README (README.md:15-16, "restool invocations"). The extractor rerun was byte-identical. It is missing from D1's tree sketch (design.md:40-52).
   - Classification: generated derived data with gate coverage. The sketch omission goes to Pass 4.
4. **`data/dpaa2/lx2160a/resolution.cue`:** generated (header at line 1). It holds one hidden field, `_resolution: dpaa2.#Resolution & {...}` (schema `#Resolution` at schema.cue:76). It is a check that only runs at vet: hidden, so it is not exported. This is the constraint refuse_double_match and refuse_zero_match exercise. It is also missing from D1's sketch (design.md:40-52).
   - Classification: a generated vet-time check, not authored data. The extractor reproduces it byte for byte. The sketch omission goes to Pass 4.
5. **Epic `iiy`:** OPEN. Its 5 children (iiy.1–.5) and their 12 grandchildren are all closed ("5/5 complete — eligible for close"). The only other bead linked to it is `lah.13`, which iiy blocks, so it is downstream rather than riding the epic.
   - Classification: recorded-acceptable; the main loop closes it at archive.

## Footer

- **What was read:**
  - brief.md in full
  - quality-floor.sh and descriptor-ir.sh in full
  - data/README.md in full
  - mc-ioctl-policy.py: `extract` and `main` (536-560, 670-690)
  - mc_census.py: the docstring, `main` head and `write_evidence` (1-30, 195-330)
  - ioctlpolicy.rs:145-160 and ioctl_policy.rs:30-50, plus that test's diff
  - design.md: D1 (38-62) and D6/Risks (99-130)
  - tasks.md 14-24, spec.md scenario headers, the fixture headers, and the heads of invocations/resolution/evidence.cue
  - beads `iiy` and `iiy.1.1`
- **Deliberately not read:**
  - schema.cue body and the 17 family packages (Pass 2)
  - gen/ JSON contents, whitelist_sweep.rs body, the render-mode code, the qnt, and the fixture-comment diffs in families/*.rs (Pass 3)
  - ADR-0026, the proposal and ROADMAP beyond the grep hits (Pass 4)
  - the models/board corpus content (out of scope)
- **Open questions:**
  - Does the `cue export ... --force` in the gate rewrite the gen/ JSON even when it is unchanged (affecting mtime only)? It is harmless, but worth noting for anyone who watches mtimes.
  - Should the gate also re-run `--extract`? That needs the local vendor trees at `.build/src/linux` and `src/restool`. Today only a manual rerun proves 1.3 determinism; I re-proved it here.

Token spend: about 52k, inside the 60k ceiling.
