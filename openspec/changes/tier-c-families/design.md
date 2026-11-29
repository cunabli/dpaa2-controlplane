# Design

## Context

See proposal.md — Why. All decisions here were user-confirmed at the
2026-11-29 grilling; the full record is bead `dpaa2-controlplane-xf6b`
and this design does not reopen it. Position: #10 and #17 left the
complete portal machinery in place (dispatch by verb-owning family,
migration ledger with compiled-sum re-derivation, flip preconditions
re-derived from routing, D15 offline byte-differential, capture tap,
journal frames). Board-exercisability (rung 0) is already answered for
all six families by their banked baseline suites: dpaiop NOT
exercisable (V-DPAIOP-1, platform gate 0x6 on AIOP-less LX2160A), dpci
yes (V-DPCI-1/2), dpdcei create-face yes (V-LIFE-DPDCEI-1), dpdmai yes
sans consumer (ADR-0008), dprtc yes singleton kernel-owned
(V-DPRTC-1/2/3 including the verified destroy+reboot-restore), dpdbg
yes singleton (V-DPDBG-1/2). No tier-C family is intent-derived; the
consumed production surface today is the verify harness plus the dpdbg
create/destroy wire arms.

## Goals / Non-Goals

**Goals:**

- Every one of the 37 restool-backed ledger rows flips to portal with
  evidence or carries a ruled terminal disposition.
- The four-rung ladder reuses #17's precondition and routing machinery
  unchanged — all additive, no encapsulation rewrite.
- Acceptance: the production engine converges, observes, and tears
  down the board with restool absent from the filesystem.

**Non-Goals:**

- No tier-C intent constructs (no dpci pseudo-link, no dpdmai
  DMA-offload) — the ladder is control-surface parity only; constructs
  arrive with consumers.
- No dpdbg dump/set (catalogue = consumed surface; they join the
  future debug facility portal-native from day one).
- No VFIO consumer rig (all 36 verbs kernel-ioctl-allowlist ACCEPTED;
  the ADR-0004 §8 whitelist-parity fence holds).
- restool is not removed from the verify side — it stays the oracle
  forever.

## Decisions

### D1: Foundations task group first, then per-family groups

The ADR-0026 amendment (`unreachable`), the per-family vacuity
rulings, and the `dpmng.get_version` housekeeping flip land before any
family work. Rationale: every family group consumes the amended ledger
semantics and the rulings; the dpmng row is the only non-tier-C
restool row and flipping it first means nothing hides behind #13. One
change supersedes the roadmap row's per-family split, which predates
the machinery.

### D2: `unreachable` is a terminal ledger value in the silicon export

The backend field means "which transport carries it, or proof none
can". The disposition lives in the lx2160a export, never the
platform-neutral catalogue — on LS1088 the same rows would be
ordinary. Evidence is structural (DPAIOP-I1 + the witnessed
open-refusal), never fabricated captures. Alternative rejected:
leaving the rows restool-backed forever would make the end-state
sentence false; faking captures for an unmintable token is dishonest
evidence.

### D3: dpaiop splits at the honest-evidence boundary

create/destroy/open/get_api_version flip via a refusal-differential
sitting (dead-open precedent — a refusal is a real observable);
get_attr/get_sl_version/get_state/close take `unreachable` (their
token is unmintable: no AIOP silicon per DPAA2UM Table 2-1, MC ≥
10.18.0 refuses create in its own handler, witnessed 0x6 by
V-DPAIOP-1). All 8 verbs still encoded in the typed sums — the
undercounted-verbs gate demands it.

### D4: Typestate-correct, not bug-for-bug

Typed shapes exclude untestable/discarded knobs (see the mc-backend
delta). restool's client bugs (exit-code overwrites, assert(false),
non-zero-init cfg, lossy generate-dpl) die because the Rust replaces
the client. The D15 byte-differential stays valid: differentials pin
explicit operands on both backends, so no verb needs a
byte-divergence exception.

### D5: Two sittings split by class, not size

S1 lifecycle (no reboot, census-clean close), S2 refusal+destructive,
S2 gated on S1 captures banked and verdict logic re-proven offline.
Rationale: isolates the unwitnessed status-mapping class in one
sitting with its calibration (the dpdbg 0x8 second-create refusal)
already in hand — stop-after-same-class-kills applied in advance. A
kill in S1 never costs the destructive dprtc act. The dprtc destroy is
the final act of its sitting day (sysfs unbind → portal destroy →
read-back absent → closing reboot restores the DPL-born dprtc.0,
V-DPRTC-3's verified recovery direction); nothing is scheduled after
it.

### D6: The tap referees refusal differentials

The eBPF capture tap witnesses the raw frame pair with the TRUE MC
status below the errno-flattening ioctl surface (cunabli3 kernel
carries the stack). The engine's inferred status is checked against
the tap, never trusted. The 0x6↔errno mapping is unwitnessed and banks
as a finding; 0x8↔ENAVAIL is precedented by the dead-open probe.

### D7: The rescan hal-write rides this change

The `FslMcSysfs` bus write replaces the restool-routed fixed rescan
path (ruling R-3.7-2, bead teb.14). It is the last restool spawn on
the production path, so the acceptance sentence is only honest with it
in scope.

### D8: Mechanics are additive onto #17's seams

Six new `dpaa2-hal` `families/` sum modules beside the existing ten —
watch the catalogue's odd version nibbles: dpdmai.create v3 (0x90e3),
dpdcei.get_attr v2 (0x42), dpdmai.get_attr v3 (0x43). `CreateShape`
gains closed variants: Dpci(Priorities), Dpdcei{engine, priority},
Dpdmai{priorities, num_queues}, Dprtc, Dpdbg (root-pinned, id 0
marshalled). Probe/WireRead gain tier-C read variants (dpci
link-state/peer-attr projecting restool's dpci info field-for-field —
design D4 precedent from the campaign). `portal_backend.rs` tier-C →
`None` routing arms are replaced per flip; the flip-precondition
machinery already tolerates empty composite lists (flip(Dprc)==[]
precedent). Trace/tap decode vocabulary grows with the sums.

### D9: The register sweep and the endgame section close the ledger

Acceptance includes the sweep: every tier-C baseline unknown lands in
answered-by-sitting | moot-by-construction | trigger-anchored by
condition (never by roadmap number — #13 is the last numbered catcher;
conditions outlive numbers). ROADMAP.md gains the "Restool endgame"
section: feature-complete = #13 → #14 dpl-generation → debug-facility
thin row; quality debts listed non-gating with their existing bead
homes.

## Risks / Trade-offs

- [A sitting burns on the unwitnessed status-mapping class] → the
  class split quarantines it in S2, after the S1-banked 0x8
  calibration re-proves the verdict logic offline.
- [The dprtc destroy fails to restore] → the recovery direction is
  already board-verified (V-DPRTC-3); destroy is scheduled last so a
  failure costs nothing else; the closing reboot is the standing
  restore path.
- [The vacuity lint kills a correct refusal-only sitting
  (burned-rev class)] → per-family rulings land in the spec before any
  sitting; a missing ruling refuses the sitting instead.
- [An odd version nibble encodes wrong] → the D15 offline
  byte-differential gates every verb before any board contact.
- [A stray dpdbg.0 from the ls-debug era aliases the 0x8 refusal] →
  census-clean precondition on the S1 dpdbg face.

## Migration Plan

Per-family ledger flips ride the existing gate machinery (a flip
without evidence fails `cargo test`); the global force-restool lever
remains the incident rollback for every flipped row. `unreachable`
rows have no runtime path to roll back — they are dispositions, not
routes. The restool-absent acceptance run demonstrates the end state;
restool stays installed on the verify side.

## Open Questions

- The token-0 dpaiop `get_api_version` probe outcome is a
  module-linked unknown — observable either way in S2, and either
  answer banks without changing specs, approach, or tasks.
