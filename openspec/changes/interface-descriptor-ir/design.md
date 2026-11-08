# Design

## Context

See `proposal.md` — Why, and ADR-0026 for the decision record. Current
state: `models/helpers/mc-ioctl-policy.py` reads the pinned kernel and
restool trees and writes both `docs/baseline/mc-ioctl-policy.md` and
`models/core/ioctl_policy.qnt`; `dpaa2-hal`'s `whitelist_sweep`
(`#[cfg(test)]`) `include_str!`s and parses the md §1 table;
`dpaa2-verify`'s `ioctlpolicy` module parses the md §2 tables; fixture
evidence rides `file:line` comments in `families/*.rs`. The IR-1 surface
grilling verdicts are banked on bead `dpaa2-controlplane-iiy.1`
(2026-11-08) and bind this design.

## Goals / Non-Goals

**Goals:**

- One authored carrier (CUE) whose schema refuses cross-source
  disagreement at `cue vet`, and one derived consumer seam (checked-in
  JSON) behind a CI export-diff gate.
- The namespace/portability layout the grilling pinned, so a second
  silicon or firmware release is a population event, not a redesign.
- Consumer cut-over that leaves zero code parsing documents, without
  changing any consumer's observable behavior.

**Non-Goals:**

- Parameter layouts as data (ADR-0026 revisit trigger: a second data
  consumer, likely the #10 byte-differ field masks).
- Codegen of Rust from the IR; runtime CUE; runtime version negotiation.
- Relinking or re-attributing the 34-file banked capture corpus.
- The #10 migration-ledger resident itself (lands with `lah.13` after
  this change delivers; the schema here must merely not preclude it).

## Decisions

### D1. Tree layout (grilling verdicts, iiy.1 2026-11-08)

```
data/
  cue.mod/module.cue          # module: "cunabli.dev/dpaa2"
  dpaa2/                      # platform scope — facts true for the MC
    schema.cue                #   #Verb, #WhitelistRow, #Evidence, #Provenance
    invocations.cue           #   restool invocation walks (extractor-generated)
    dprc.cue, dpni.cue, …     #   per-family verb catalogue, flat files;
                              #   mc_fw_version a schema-pinned field, no path level
    gen/                      #   cue export output, one JSON per package
    lx2160a/                  # silicon scope — facts validated on this board
      provenance.cue          #   kernel HEAD + fsl-mc-uapi.c blob + restool tag, once
      whitelist.cue           #   fsl_mc_accepted_cmds[] rows
      evidence.cue            #   capture-evidence rows (IR-3)
      resolution.cue          #   verb→row resolution check (extractor-generated)
      gen/                    #   exported JSON for the silicon packages
```

Firmware version and kernel pin are data, not path levels; a second
release/silicon mints a sibling namespace populated bit-identically.

### D2. Schema carries the invariants as unification, not tests

`#WhitelistRow` declares `word: (base << 4) | version` as a derived
field (authoring both makes a conflict an evaluation error), ids
constrained to u16, the kernel match rule (`cmdid & mask == value`,
first-entry-wins plus `CHECK_MODULE_ID`) expressed so each driven verb
unifies with exactly one row, and `portal_backed: true` requiring a
non-empty evidence list. Alternative — leaving these in
`ioctl_policy.rs` tests — is the status quo the ADR rejects: the
constraint must hold before any consumer runs.

### D3. The helper splits into extractor and renderer (stm32-data shape)

`mc-ioctl-policy.py` splits: **extract** reads the pinned vendor trees
and (re)writes the whitelist/verb CUE packages deterministically — the
hand-reviewed verb→flib trace stays the authored constant it is today,
moving into CUE as authored data with ids resolved from the trees;
**render** reads the exported JSON and writes the md tables and
`ioctl_policy.qnt`. Re-running against unchanged trees is a no-op
(byte-identical, the helper's existing property). Patch overlays for
vendor errors (svdtools shape) wait for the multi-release trigger.

### D4. Export and gate mechanics

`cue export` per package into the namespace's `gen/` sibling (JSON,
stable field order from the pinned cue version). A repo script (joining
`scripts/checks/`) runs vet + export + `git diff --exit-code` over
`data/`; `quality-floor.sh` calls it, which is the CI gate. The `cue`
binary joins the mise tool list; nothing in `cargo build`/`test` invokes
it — crates `include_str!` the checked-in JSON.

### D5. Consumer cut-over is seam-local

`whitelist_sweep` swaps `POLICY_MD` for the whitelist JSON and drops its
md parser (`serde_json` as a dev-dependency only — the module is
`#[cfg(test)]`, the policy-free low-dep core is untouched).
`dpaa2-verify`'s `ioctlpolicy` replaces `parse_verbs` md parsing with
the verbs/whitelist JSON (serde already in-tree). Assertions and
behavior stay identical; only the input carrier changes, which the
unchanged test verdicts prove.

### D6. Evidence ids address the corpus; the harvest is mechanical (IR-3)

The census extractor (`tmp/mc-portal-census/mc_census.py`, R3 escape
rule per bead `fbb`) is promoted to `models/helpers/`. Evidence rows
come from the ~150 existing `file:line` fixture citations plus per-verb
census counts; a vet-time (or test-time) check resolves every evidence
ref against the corpus files so a stale citation refuses. Corpus files
stay bit-identical.

## Risks / Trade-offs

- [The pinned cue requires a domain-qualified module path (a dotted
  first element, satisfied by `cunabli.dev/dpaa2`), and a cue upgrade
  may tighten the module-path rules again] → the toolchain task
  verifies `vet`/`export` under the mise-pinned version before any
  resident lands; ADR-0026 already names the fallback (schema-checked
  JSON) if the toolchain misbehaves.
- [Export determinism across cue versions] → the version is pinned via
  mise and the export-diff gate turns any drift into a hard failure at
  the upgrade commit, never silently.
- [The md and the IR could drift apart during the window where both
  exist] → ordering: residents land (IR-1) before any consumer or the
  renderer flips (IR-2); until the renderer flips, the helper still
  writes the md from the same trees, and the IR-1 export acceptance
  diffs the exported JSON rows directly against the committed md's
  §1–§2 rows (the md parsers still exist then), so the residents are
  proven equivalent before any consumer flips.
- [Evidence citations harvested from comments may be stale] → the
  resolve-against-corpus check in D6 refuses a citation that no longer
  addresses a real file/line.

## Migration Plan

Bead order IR-1 → IR-2 → IR-3 (epic `iiy` dependency edges). IR-1 lands
toolchain + schema + residents + gate with all existing consumers
untouched and green. IR-2 flips the consumers and the renderer in one
task; the md keeps its tables with zero code consumers. IR-3 arms
provenance/evidence and promotes the census extractor. Rollback at any
point is dropping `data/` and the seam-local consumer diffs; the md
path still exists until IR-2 seals.

## Open Questions

- Evidence-id naming scheme (e.g. `<suite>/<capture-file>@<line|frame>`)
  — an IR-3 surface convention; surfaced for a user call at IR-3 pickup
  before the parcel pins it. It changes no requirement or task boundary.
  [CLOSED: `<suite>/<capture-stem>@L<line>` (`@F<index>` for frame-addressed rows) — banked on bead dpaa2-controlplane-iiy.3.]
