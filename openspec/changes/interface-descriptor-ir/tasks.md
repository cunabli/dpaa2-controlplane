# Tasks

Task groups map one-to-one onto the epic's beads: group 1 =
`dpaa2-controlplane-iiy.1`, group 2 = `iiy.2`, group 3 = `iiy.3`,
group 4 = `iiy.5`; the change filing rode `iiy.4` (dependency edges already
recorded on the beads). One task at a time,
through its acceptance check, per the repo rules.

## 1. IR-1: Toolchain, schema, first residents (bead iiy.1)

- [x] 1.1 Pin `cue` via mise and init the `cunabli.dev/dpaa2` module under
      `data/`; verify `cue version` resolves through mise and `cue vet`
      accepts the empty module under the pinned version (this is the
      module-name risk check from design D1/Risks).
- [x] 1.2 Write the schema package (`data/dpaa2/schema.cue`): `#Verb`,
      `#WhitelistRow`, `#Provenance`, the evidence hook, and the
      constraints (u16 ids, derived `word = (base << 4) | version`,
      unique whitelist resolution under the kernel match rule,
      `mc_fw_version` pinned to the reference value,
      portal-rows-require-evidence); verify with negative fixtures that
      `cue vet` refuses each constraint class — one fixture per spec
      scenario (mis-derived word, off-reference firmware, ambiguous
      resolution, missing provenance).
- [x] 1.3 Split `models/helpers/mc-ioctl-policy.py`: an extract mode
      reads the pinned kernel/restool trees and writes
      `data/dpaa2/lx2160a/{whitelist,provenance}.cue` and the per-family
      verb packages under `data/dpaa2/` (the hand-reviewed verb→flib
      trace carried over as authored data); verify a re-run against
      unchanged trees is byte-identical and `cue vet` is green over the
      full residents.
- [x] 1.4 Add the export script to `scripts/checks/` (vet + per-package
      `cue export` into each namespace's `gen/` + `git diff
      --exit-code data/`) and wire it into `quality-floor.sh`; verify a
      second export produces zero diff, the gate fails on a deliberately
      staled JSON (restored afterward), and the exported whitelist/verb
      JSON rows diff clean against the committed md §1–§2 rows (the md
      parsers still exist at IR-1; this cross-carrier check retires with
      them at IR-2) — the residents are proven equivalent before any
      consumer flips.

## 2. IR-2: Consumers cut over — code stops parsing documents (bead iiy.2)

- [x] 2.1 Flip `dpaa2-hal`'s `whitelist_sweep` from `POLICY_MD` md
      parsing to the exported whitelist JSON (`serde_json` as a
      dev-dependency only — the module is `#[cfg(test)]`); verify the
      sweep tests pass with verdicts identical to before the flip.
- [x] 2.2 Flip `dpaa2-verify`'s `ioctlpolicy` module from md §2 parsing
      to the exported verbs/whitelist JSON; verify
      `tests/ioctl_policy.rs` passes with the same resolved rows and
      verdicts as before the flip.
- [x] 2.3 Flip the helper's render mode: `mc-ioctl-policy.md` tables and
      `models/core/ioctl_policy.qnt` generate from the exported JSON;
      verify the regenerated md and qnt are byte-identical to the
      pre-cutover output modulo the generated-header line, and `grep`
      finds no code parsing `docs/baseline/` (documents have zero code
      consumers).
- [x] 2.4 Update the ADR-anchored annotations and `data/` README notes
      the cut-over calls for; verify `scripts/checks/quality-floor.sh`
      is green end to end.

## 3. IR-3: Provenance and capture evidence armed (bead iiy.3)

- [x] 3.1 Promote the census extractor
      (`tmp/mc-portal-census/mc_census.py`, R3 escape rule per bead
      `fbb`) into `models/helpers/`; verify it reproduces the banked
      per-verb census counts over the corpus with `models/board/`
      bit-identical (clean `git status`).
- [x] 3.2 Surface the evidence-id naming scheme (design Open Question)
      for a user call before any evidence row is authored; verify the
      chosen scheme is banked on bead `iiy.3`.
- [x] 3.3 Harvest the existing `file:line` fixture citations in
      `crates/dpaa2-hal/src/families/*.rs` and the per-verb census
      counts into `data/dpaa2/lx2160a/evidence.cue`, arming the
      portal-rows-require-evidence constraint for the migrated families;
      verify `cue vet` is green, every evidence ref resolves against a
      real corpus file/line (the stale-citation check from design D6),
      and the corpus is untouched.
- [x] 3.4 Swap the fixture comments in `families/*.rs` to cite evidence
      ids instead of raw `file:line`; verify the anchored-refs lint and
      the full quality floor stay green.

## 4. Integration

- [x] 4.1 Verify every spec scenario of this change has its executing
      check (negative vet fixtures, export idempotence, gate failure on
      stale JSON, consumer verdict equivalence, evidence arming) and
      update `docs/ROADMAP.md` row #16 state; verify
      `scripts/checks/quality-floor.sh` green on the final tree.

## 5. Review hardening (epic-review synthesis L1–L3; beads iiy.7–iiy.9)

- [x] 5.1 The gate re-runs the deterministic generators and diffs their
      outputs (bead iiy.7): descriptor-ir.sh runs `mc_census.py
      --evidence` and the renderer before its diff step, extends the
      drift diff to evidence.cue/md/qnt, hard-requires the restool tree
      with a clear message, refuses (never skips) an `@F` citation, and
      greps crates/ for cue invocations; verify the three scratch-tree
      staleness tests flip from pass to FAIL.
- [x] 5.2 Refusal fixtures pin their expected error (bead iiy.8):
      `// expect:` headers grepped against vet stderr plus a fixture
      inventory count; verify a corrupted fixture and a deleted fixture
      set each FAIL the gate.
- [x] 5.3 The three small schema holes close (bead iiy.9): evidence-id
      regex (+ accept.cue id on-scheme), the `_probe_candidates`
      MaxItems(0) mirror, a verb-membership refuse fixture; verify each
      refuses at `cue vet -c` and `--extract` stays byte-identical.

## Workflow follow-up

- Close beads `iiy.1`–`iiy.3` and `iiy.5` as their groups seal; group 5
  (iiy.7–iiy.9) carries the review synthesis dispositions; epic `iiy`
  closes with the change.
- Run the epic review (`/epic-review interface-descriptor-ir`) before
  `/opsx:archive`, per project practice.
- Unblocking: `dpaa2-controlplane-lah.13` (mc-portal-backend 4.1) picks
  up as an IR resident once this change archives.
