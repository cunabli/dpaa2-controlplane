# Review brief: interface-descriptor-ir epic

Slug: `interface-descriptor-ir` (epic bead `dpaa2-controlplane-iiy`,
ADR-0026 carrier; unblocks `dpaa2-controlplane-lah.13`, mc-portal-backend
4.1). Reviewed span: commits ce54d87..b560270 on main — ce54d87 (ADR-0026),
8886e48 (proposal), then 14 execution commits; the span is CONTIGUOUS, no
interleaved sibling-bead commits. The ADR and proposal commits were REBUILT
in place during the module-name supersession trail (bead iiy.1 comments);
hashes in session memories predating 2026-11-08 17:58 are stale — a finding
treating the rebuild as undocumented churn is a false positive. The whole
execution series was later REBASED once more by the user to absorb two
comment-only fixups (density-blocked, recorded --no-verify; both verified
absorbed into 5f17458/0e7f336's successors): dangling pre-rebase objects
(e5499a1, 93b2215, the 18ef06c-era series) are leftovers, not pending
work. Tasks 13/13
ticked. Beads iiy.1–iiy.5 and iiy.3.1–iiy.3.3 all CLOSED; epic `iiy` itself
is still OPEN (5/5 children complete, "eligible for close") — tasks.md says
the epic closes with the change, a main-loop close-out item, not a finding.
Net change size: data/ 34 files +7,770 (schema.cue 102 lines, 17 family
packages, lx2160a whitelist/provenance/evidence/resolution, gen/ JSON
1,928+4,545 lines, 7 vet fixtures under `_fixtures/`, README);
dpaa2-hal 14 files +248/−248; dpaa2-verify 4 files +142/−162; models 3
files +611/−50 (mc-ioctl-policy.py 687 lines two-mode, mc_census.py 442
promoted); scripts 2 files +87 (descriptor-ir.sh 86 lines, wired at
quality-floor.sh:24); docs 4 files +158/−4; openspec 6 files +491.
Offline-only change: NO board sittings; the census/evidence work runs over
the banked 34-file corpus which stays bit-identical (recorded: 34 files /
99,114 commands / 0 unattributed; 203 evidence rows arming 32 of the 46
whitelist rows via a hidden `_whitelist_raw` + derived join in
evidence.cue). Residents at the seal: 46 whitelist rows, 113 verbs, 59
invocations, all written by `mc-ioctl-policy.py --extract`
(invocations.cue and resolution.cue are extractor-generated — carries 3
and 4 verify rather than discover this). Mechanical lint findings are NOT the target.
Targets: the change's core promise (one authored carrier — CUE — whose
schema refuses cross-source disagreement at `cue vet`; one derived consumer
seam — checked-in exported JSON behind the export-diff gate; ZERO code
parsing documents afterward), cut-over equivalence (no consumer's verdicts
changed), evidence arming honesty (constraint live on real data, a stale
citation refuses), and doc/spec alignment including the ADR-0026 amendment
trail.

## Grounding facts (verified 2026-11-08, re-verify only if main moved)

- Commit order (task-ordered): ce54d87 (ADR-0026), 8886e48 (proposal),
  5dafedd (1.1 cue pin + module root; cue 0.17.1 refused `nxp/dpaa2` —
  "missing dot in first path element" — so the module is
  `cunabli.dev/dpaa2`; design-D1 risk fired and was settled), 1c65675
  (1.2 schema + refusal fixtures; fixtures need `vet -c` — plain vet
  reports missing-field classes only as "incomplete"; a positive fixture
  proves non-vacuity), 71b004c (1.3 --extract mode authors residents from
  vendor trees), ad2193a (1.4 descriptor-ir.sh gate: concrete-mode vet,
  refusal-fixture sweep, per-package export, `git diff --exit-code`
  over data/, plus an embedded md-vs-JSON row comparator that RETIRES at
  IR-2), 5f17458 (2.1 whitelist_sweep flips md→JSON; row order proven
  identical pre-flip — the sweep is first-match sensitive; serde_json
  dev-dependency only), 0e7f336 (2.2 ioctlpolicy flips md→JSON; verdicts
  RECOMPUTED from the whitelist, never read from a document column —
  process rule 6; md §2 verdict text matched the recomputation on all 59
  rows before the parser retired; enrichment: generate-dpl's 42 command
  ids, which the md abbreviated, are now re-checked), 94b930a (2.3 md +
  ioctl_policy.qnt become renderings, byte-identical modulo the
  source-naming header; the gate's md comparator retired with the md
  parsers), 66d79a4 + 7e9ab57 (2.4 annotation passes hal/verify; data/
  README lands), e017cdf (3.1 census extractor promoted to
  models/helpers/mc_census.py, decode logic byte-identical to the scratch
  original, reproduces the banked record; task 3.2 rides along — the
  evidence-id scheme is banked on bead iiy.3, no 3.2 bead exists by
  design), a51fe63 (dpbp citation fix, see protected item 7), 523accc
  (3.3 evidence.cue: census --evidence mode mints 203 rows arming 32
  whitelist rows through a derived join; authored arming unifies onto
  untouched generated raw rows; gate grows the stale-citation step),
  ba5fc99 (3.4 fixture comments cite evidence ids; harvester reproduces
  evidence.cue byte-for-byte from the rewritten sources; old file:line
  spelling dropped so a tree cannot carry two citation dialects),
  b560270 (4.1 ROADMAP row 16 → implemented; the no-toolchain scenario
  executed outright — full consumer test set passes with no cue binary
  resolvable).
- Group→bead map: group 1 = iiy.1, group 2 = iiy.2, group 3 = iiy.3
  (children iiy.3.1 = task 3.1, iiy.3.2 = task 3.3, iiy.3.3 = task 3.4;
  task 3.2 is comment-banked, no bead), group 4 = iiy.5, filing = iiy.4.
- **Deliberate decisions findings must not "fix"** (each recorded on a
  bead comment, in the design, ADR-0026, or a sealed commit body):
  1. CUE module path `cunabli.dev/dpaa2` is FINAL after two recorded
     supersessions (`cunabli/dpaa2` → `nxp/dpaa2` → refused by the
     pinned cue → `cunabli.dev/dpaa2`, iiy.1 comments 17:31/17:44/17:58).
     ADR-0026, design D1/Risks, proposal, both specs, and task 1.1 were
     amended in place. A finding proposing `nxp/dpaa2` contradicts the
     settled call; a LEFTOVER `nxp/dpaa2` spelling anywhere is a real
     doc-drift finding.
  2. CUE all-in from the start — authoring + constraints are CUE; the
     exported JSON is the consumer seam; no runtime CUE dependency, no
     JSON-first staging (iiy.1 comment 17:14).
  3. Parameter layouts stay OUT of the IR: encoders + capture fixtures
     carry them; revisit trigger in ADR-0026 (a second data consumer,
     likely the #10 byte-differ field masks). Full codegen likewise
     declined with reasons (embassy-mapping comment, iiy.1 17:18).
  4. Firmware version is a schema-pinned FIELD (ADR-0004 §4 reference
     value), never a path level; kernel HEAD + fsl-mc-uapi.c blob +
     restool tag pin once per silicon namespace in provenance.cue;
     second silicon = new namespace populated by the same extractors,
     second firmware release = overlay packages (iiy.1 17:31/17:44).
  5. Export = one JSON per CUE package in a `gen/` sibling per
     namespace; consumers `include_str!` exactly the file they need.
  6. Script homes: NO consolidation — models/helpers/ stays the
     generator home (mc-ioctl-policy.py both modes + mc_census.py);
     scripts/checks/ gains only the thin vet+export+diff gate; a
     data/-adjacent tool home is revisited only at the
     multi-release-overlay trigger (user call, iiy.1 17:49).
  7. The dpbp fixture citations named V-DPBP-2, a suite that never
     existed; the capture lives under V-DPSW-2 and the decoded bytes
     match every fixture — ONLY the path was wrong. Fixed in-change
     (a51fe63) because the evidence harvest refused the unresolvable
     citation; the D6 stale-citation check now gates the class
     permanently. This is the fix-and-amend idiom working, not churn,
     and not a corpus re-attribution.
  8. The cue pin lives in the WORKSPACE mise config
     (`<workspace>/.config/mise/config.toml`), not a
     repo-tracked file, by recorded user call in the 5dafedd commit body
     ("a repo-tracked pin can follow later"). This SUPERSEDES the earlier
     iiy.1 comment (17:58) that anticipated a repo-tracked mise.toml.
     A finding demanding the repo-tracked pin now re-litigates a user
     call; carry 1 below judges only whether the deferral needs a
     recorded trigger.
  9. docs/baseline/mc-ioctl-policy.md KEEPS its human-readable tables as
     a rendering with zero code consumers; comments that send a human
     reader to the md stay (66d79a4). The gate's md-vs-JSON comparator
     retired at IR-2 deliberately: rendering and export share one
     carrier, the comparison proved nothing (94b930a).
  10. Evidence-id scheme `<suite>/<capture-stem>@L<line>` (`@F<index>`
      for frame-addressed rows); the corpus/ segment and .mc suffix drop
      out of the id; the #Evidence row carries the full path + line as
      data (user call banked iiy.3 18:39). Task 3.2's acceptance is that
      comment — no bead, no code.
  11. generate-dpl's 42 command ids re-checked at 2.2 is a deliberate
      enrichment (the md abbreviated them; the IR carries them), not
      scope creep.
  12. The scratch census outputs stay in tmp/ as the user's record
      (they predate a same-day attribution fix; e017cdf body). tmp/ is
      untracked; not residue.
  13. The verdict column of the rendered md keeps deriving from the
      python script's own matcher, preserving the python/CUE/Rust
      three-way check (94b930a).
  14. `crates/dpaa2-verify/tests/ledger_lint.rs` READS docs/baseline
      prose — sanctioned: it lints documents as documents and takes no
      interface facts from them (ruling banked on bead iiy.2.3's
      acceptance record). The no-document-parsing mandate bans taking
      INTERFACE FACTS from a document, not linting one. Likewise ~38
      source files mention `docs/baseline/` in comments as pointers for
      human readers — allowed per item 9.
  15. The exported JSON carries NO verdict column (iiy.2.3 comment,
      binding): Rust recomputes verdicts from the whitelist; the
      renderer computes the md §2 verdict column with its OWN matcher
      over the JSON, never copying Rust's output; the regenerated md's
      generate-dpl row keeps its abbreviated form (the
      byte-identical-modulo-header acceptance pins this).
  16. All protected decisions of prior epic reviews (matcher-unification
      and earlier) bind this review exactly as before.
- **Pre-logged carries** — the passes CONFIRM, locate precisely
  (file:line), and disposition rather than re-discover:
  (1) The workspace-vs-repo cue-pin deferral (protected item 8): the
  deferral is recorded on bead iiy.1.1 — confirm that record names a
  revisit trigger; if it does, disposition recorded-acceptable; if not,
  judge whether one line (bead note or ADR-0026 revisit trigger) is
  worth a follow-up. Don't re-litigate the call itself.
  (2) `data/_fixtures/` holds 7 fixtures (accept, refuse_double_match,
  refuse_zero_match, refuse_word, refuse_fw, refuse_provenance,
  refuse_evidence) vs task 1.2's four named classes: map each fixture to
  its spec scenario, confirm the sweep in descriptor-ir.sh exercises all
  of them and the accept fixture proves the refusals non-vacuous.
  (3) `data/dpaa2/invocations.cue` is not in design D1's tree sketch:
  classify it (authored vs generated, schema'd, README-covered, exported).
  (4) `data/dpaa2/lx2160a/resolution.cue` likewise absent from D1's
  sketch: classify (it likely carries the verb→whitelist-row resolution;
  judge whether it is derived data the gate regenerates or authored).
  (5) Epic bead `iiy` still OPEN: confirm nothing else rides it, so the
  main loop can close it at archive.
- Gates recorded green at each seal (commit bodies): quality-floor.sh
  end-to-end (including descriptor-ir.sh from ad2193a onward), the
  consumer test suites with verdicts unchanged across the flips, the
  no-cue-binary run at 4.1. Pass 1 re-runs the offline set and records
  headline counts.
- The 12 spec scenarios (interface-descriptor-ir capability: cross-source
  disagreement refuses, off-reference firmware refuses, mis-derived word
  refuses, ambiguous resolution refuses, export idempotent, build needs
  no CUE toolchain, stale export fails, missing provenance refuses,
  evidence arms portal rows, rendering follows the IR; mc-backend delta:
  create renders compiled block exactly, verbs resolve inside the
  whitelist) each claim an executing check — Pass 4 names it per
  scenario.
- Out of scope: the banked capture corpus content (models/board/ — judged
  at its own sittings); mc-portal-backend content before ce54d87 (its own
  review); the md tables' prose quality; `.beads.gate.lock`,
  `.claude/agents/`, `tmp/` untracked entries (session tooling / user
  record); re-running board suites (offline-only change); the lah.13
  migration-ledger resident (future change); everything prior epic
  reviews already judged that this change did not touch.

## Passes

### Pass 1 — Residue, deferrals, and verify re-run
Agent: Explore (medium). Budget ~40k. Runs first; feeds the other three.
Re-run every task-level verify obligation checkable offline:
`scripts/checks/quality-floor.sh` end to end (names descriptor-ir.sh),
`cargo test -p dpaa2-hal -p dpaa2-verify` headline counts (name any suite
not green), a second `sh scripts/checks/descriptor-ir.sh` run proving
export idempotence (zero diff), `pnpm openspec validate
interface-descriptor-ir`, and the 1.3 determinism property: re-run the
extractor against the unchanged vendor trees and confirm byte-identity
(`git status` clean over data/). Confirm by grep that NO code parses
interface facts out of documents: no `include_str!` of any
`docs/baseline/` path and no md-table parsing anywhere under crates/ or
models/ outside the renderer's output writing; confirm POLICY_MD and
parse_verbs md-parsing are gone. Exceptions that are NOT findings:
ledger_lint.rs lints baseline prose (protected item 14), and comments
pointing human readers at the md stay (protected item 9). Sweep the
change-touched files for scaffolding: `todo!`, `unimplemented!`, `dbg!`,
`#[allow(dead_code)]`, commented-out code, and stale wording predating
the late decisions — any `nxp/dpaa2` or `cunabli/dpaa2` module spelling
outside recorded history (bead comments and this brief are history; code,
docs, specs, and ADR are not), any claim the md is still a code input,
any "repo-tracked mise pin" claim stated as fact. Verify the census
reproduction: `mc_census.py` over the corpus reproduces 34 files /
99,114 commands / 0 unattributed with `models/board/` bit-identical.
Locate the five pre-logged carries (grounding) precisely (file:line) and
classify each. Confirm the epic added no unmarked `ponytail:`-class
simplification.

### Pass 2 — Schema soundness and data integrity
Agent: software-architect. Budget ~70k. After Pass 1; parallel with 3, 4.
Scope: `data/` entire (schema.cue, the 17 family packages,
invocations.cue, lx2160a/{whitelist,provenance,evidence,resolution}.cue,
both gen/ JSON files, `_fixtures/`, README.md),
`scripts/checks/descriptor-ir.sh`, `models/helpers/mc_census.py`,
`models/helpers/mc-ioctl-policy.py` --extract mode. Four mandates:
(a) **Constraints as unification**: each ADR-0026 invariant (u16 ids,
`word = (base << 4) | version` as a derived field, exactly-one whitelist
resolution under the kernel match rule — `cmdid & mask == value`,
first-entry-wins plus CHECK_MODULE_ID — matching ioctlpolicy.rs's
encoding, `mc_fw_version` pinned to the reference value, provenance
required, portal-backed rows require non-empty evidence) actually holds
as CUE unification, refusing at vet — not merely asserted in a test; can
a fact sneak in that satisfies vet but violates an invariant (unification
holes: defaults, disjunctions, open structs, a missing `-c` on any vet
call in the gate).
(b) **Fixture coverage** (carry 2): map the 7 fixtures to the refusal
scenarios; confirm descriptor-ir.sh sweeps all refusal fixtures and
fails the floor if a constraint stops refusing; the accept fixture
unifies fully concrete.
(c) **Authored vs generated honesty**: README says schema.cue is the
only authored file and fact packages come from --extract — verify that
boundary against reality (evidence arming is described as authored
unification onto generated raw rows: find where each lives; classify
invocations.cue and resolution.cue — carries 3 and 4); the extractor
writes deterministically; the gate regenerates and diffs everything
generated; nothing generated is hand-edited.
(d) **Evidence integrity**: the 203 evidence rows resolve against real
corpus files/lines (the D6 stale-citation step), ids follow the banked
scheme (protected item 10), the 32 armed whitelist rows carry evidence
and the portal-rows-require-evidence constraint is live on real data
(remove-one-row thought experiment: what refuses, where); the corpus is
untouched; the harvester round-trip (ba5fc99: families/*.rs citations →
evidence.cue byte-identical) holds.

### Pass 3 — Consumer cut-over equivalence and architecture
Agent: software-architect. Budget ~70k. After Pass 1; parallel with 2, 4.
Scope: `crates/dpaa2-hal/src/families/` (whitelist_sweep.rs + the 12
fixture-comment files), `crates/dpaa2-hal/Cargo.toml`,
`crates/dpaa2-verify/src/board/ioctlpolicy.rs`,
`crates/dpaa2-verify/tests/ioctl_policy.rs`,
`models/helpers/mc-ioctl-policy.py` render mode,
`models/core/ioctl_policy.qnt` (generated), the annotation diffs of
66d79a4/7e9ab57. Four mandates:
(a) **Equivalence of the flips**: the sweep consumes the exported
whitelist JSON with row order and first-match semantics preserved and
every assertion untouched; ioctlpolicy re-derives each row's verdict
from the whitelist (rule 6 — never trusts a verdict column or a JSON
field that merely RECORDS a verdict; name the code path that recomputes);
the generate-dpl 42-id enrichment is re-checked, not just carried.
(b) **Dependency and seam discipline**: serde_json stays dev-dependency
only in dpaa2-hal (`#[cfg(test)]` module; the policy-free core keeps
libc alone); dpaa2-verify's JSON path uses in-tree serde; no crate
invokes cue at build or test time (the no-toolchain scenario's
substance); `include_str!` targets are exactly the per-package gen/
files (protected item 5).
(c) **Render-mode honesty**: the renderer reads ONLY the exported JSON
(no vendor-tree reads, no md reads), reproduces md and qnt
byte-identically modulo the source-naming header, and the python
matcher's verdict column derivation (protected item 13) still
constitutes an independent third derivation rather than echoing the
JSON.
(d) **Annotation quality**: the hal/verify annotation passes left no
comment presenting the md as a code input; ADR anchors on changed code
follow the anchored-refs convention; fixture comments cite evidence ids
in the banked scheme and no file:line citation dialect survives in
families/*.rs.

### Pass 4 — Spec/docs alignment
Agent: spec-align. Budget ~60k. After Pass 1; parallel with 2, 3.
Scope: `openspec/changes/interface-descriptor-ir/{proposal,design,tasks}.md`,
both spec deltas (`specs/interface-descriptor-ir/spec.md`,
`specs/mc-backend/spec.md`) vs shipped code; `docs/adr/0026-*.md` (and
ADR-0021/ADR-0004 tie-in claims), `docs/ROADMAP.md` row 16,
`data/README.md`, `docs/baseline/mc-ioctl-policy.md` header/provenance
block. Verify every spec scenario of the change names its executing
check and that check exists and runs (the 12 scenarios enumerated in
grounding — name the fixture, gate step, test, or executed run that
witnesses each; the no-toolchain scenario's witness is the recorded 4.1
run, judge whether anything re-executes it or it is a one-time proof).
Verify design.md is a coherent end-state after the amendment trail: D1's
tree sketch vs the shipped tree (invocations.cue and resolution.cue —
disposition Pass 2's classification as doc-drift or acceptable
elision), the module-name trail fully converged on `cunabli.dev/dpaa2`
(no `nxp/dpaa2` or `cunabli/dpaa2` outside history), the Open Question
(evidence-id scheme) CLOSED by the banked call and the design updated or
acceptably pointing at the bead. Verify ADR-0026 is atemporal (no
travel narrative outside Status), cites only stable IDs (no commit
hashes), and its fences match what shipped (hand-written Rust stays
canon, twin-side re-derivation, layouts out with the refined revisit
trigger, portability consequences). Verify tasks.md ticks tell one
story (task 3.2's no-bead banking, task 1.4's retiring comparator noted
as retired). Verify ROADMAP row 16 and the mc-backend delta's authority
move (ADR-0021 authority, carrier moves from md to IR). Disposition
Pass 1's doc-side hits.

## Ordering

1 → {2, 3, 4 concurrent} → synthesis. Pass 1's classification feeds all
three: Pass 2/3 judge code/data hits, Pass 4 dispositions doc hits.

## Report schema (every pass; include verbatim in each pass prompt)

One finding per row, no essays:
**ID** (PASSn-Fm) · **file:line** (absolute) · **category** (stale / dead /
duplicate / constraint-hole / equivalence-break / guard-drift / leak —
logic on the wrong side of the sans-io or authored/generated seam /
doc-drift / simplify) · **superseded-by** (task number, bead comment, or
commit that made it stale — MANDATORY for stale claims; a staleness claim
without a superseding event is dropped) · **severity** (breaks-a-claim /
misleads-a-reader / carries-cost) · **disposition** (delete / amend /
fold / new ADR note / follow-up bead) · **verification** (exact
grep/command/test confirming the fix).
Duplication findings cite BOTH sites (file:line pairs) and state the fold
mechanism plus readability cost in one line — remembering the protected
deliberate shapes (the md tables as a kept rendering, the three-way
verdict derivation, the evidence rows carrying full paths their ids
abbreviate).
Fixed footer: what was read, what was deliberately not read, open
questions.

## Synthesis mandate (change-judge, ~50k)

Deduplicate and rank findings across passes (Passes 1 and 4 will both
find doc-side hits; 2 and 3 share the gen/ JSON seam); drop unanchored
staleness claims and any finding that "fixes" a protected decision (the
fourteen grounding items and everything prior reviews protected);
deliver:
1. The merged findings ledger, most severe first, with dispositions —
   the five pre-logged carries MUST each appear with a final disposition
   (confirmed-fix-worthy → bead shape, or recorded-acceptable → where
   recorded).
2. A verdict on the change's core promise: is the IR the one authored
   carrier (schema constraints refuse each invariant class at vet,
   proven non-vacuously by fixtures), is the exported JSON the only
   consumer seam (zero code parses documents; the gate makes drift a
   hard failure), and did the cut-over change no consumer's observable
   behavior — yes or no, evidence rows.
3. A verdict on evidence arming: do the harvested rows genuinely
   address the banked corpus (stale citations refuse; the V-DPBP-2
   class is mechanically unrepresentable now), and is
   portal-rows-require-evidence live on real data — yes or no, evidence
   rows.
4. Proposed follow-up work as bead-shaped items (title + why +
   acceptance) for a just-in-time openspec change — the review itself
   changes nothing. Candidates to judge, not rubber-stamp: a recorded
   trigger for the repo-tracked cue pin (carry 1); any constraint hole
   Pass 2 finds; whether the no-toolchain scenario deserves a repeatable
   check instead of a one-time recorded run; the lah.13 migration-ledger
   resident's schema readiness (design says the schema must not preclude
   it — judge whether anything shipped does).
No guidelines deliverable. At most nominate a rule amendment if a
finding shows an existing rule failed to prevent a defect (candidate:
the dpbp V-DPBP-2 citations sat wrong in sealed commits across multiple
epics until this change's harvest refused them — judge whether the
stale-citation class is now fully mechanized by the D6 gate step or a
residual class of unresolvable citations remains ungated, e.g. citations
outside families/*.rs).

## Budgets

P1 40k · P2 70k · P3 70k · P4 60k · synthesis 50k ≈ 290k total across
4 pass agents + judge. A pass exceeding ~1.5x its budget stops and
reports partial.
