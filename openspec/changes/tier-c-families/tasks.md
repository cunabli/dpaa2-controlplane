# Tasks

## 1. Foundations

- [x] 1.1 Amend ADR-0026 with the terminal `unreachable` backend value
      ("which transport carries it, or proof none can"), resident in
      the lx2160a silicon export only; verify the ADR states the
      residence rule and the structural-evidence requirement.
- [x] 1.2 Extend the ledger schema and its `cargo test` check: accept
      `unreachable` rows gated on structural-evidence ids, refuse the
      value in the platform-neutral catalogue; verify a fixture row
      without evidence ids fails the check and a catalogue row with
      the value fails it.
- [x] 1.3 Teach the vacuity lint the recorded per-family rulings
      (dpaiop tap-witnessed refusal; dprtc/dpdbg degenerate singleton
      read-back) and make a missing ruling refuse the sitting; verify
      with an offline lint test on a refusal-only suite shape and on a
      family with no ruling.
- [x] 1.4 Flip the `dpmng.get_version` ledger row to portal citing the
      banked startup firmware-assertion captures as gate evidence;
      verify the ledger check passes and no sitting row is created.

## 2. Tier-C wire vocabulary

- [x] 2.1 Add the six `dpaa2-hal` `families/` sum modules (dpaiop all
      8 verbs, dpci, dpdcei, dpdmai, dprtc, dpdbg) with catalogued
      pinned versions — including dpdmai.create v3 (0x90e3),
      dpdcei.get_attr v2 (0x42), dpdmai.get_attr v3 (0x43); verify
      unit tests cross-check every verb's command word and version
      against the catalogue.
- [x] 2.2 Grow the `dpaa2-trace` decode vocabulary with the new
      command words; verify the corpus decode test names every tier-C
      verb.

## 3. Typed shapes and routing

- [x] 3.1 Add the closed `CreateShape` variants — Dpci(Priorities)
      options-less, Dpdcei{engine, priority}, Dpdmai{priorities,
      num_queues} explicit, Dprtc and Dpdbg type-level singletons
      (dpdbg root-pinned, id 0 marshalled) — with the asymmetric dpci
      pair refused at the type; verify unit tests show the refusal and
      that no construction path reaches MC defaults.
- [x] 3.2 Add the tier-C Probe/WireRead variants (dpci
      link-state/peer-attr projecting restool's dpci info
      field-for-field, design D4 precedent) and the remaining family
      read faces; verify contract tests pass identically on both
      backends.
- [x] 3.3 Replace the `portal_backend.rs` tier-C → `None` routing arms
      with the carried arms and re-derive the flip preconditions;
      verify the precondition check compiles the empty-composite case
      (flip(Dprc)==[] precedent) and refuses a flip with an uncarried
      composite.

## 4. Offline differential gates

- [x] 4.1 Author the D15 byte-differentials for every tier-C verb with
      explicit operands on both backends; verify all rows replay
      byte-equal with no divergence exception.
- [x] 4.2 Author the refusal-differential verdict logic comparing at
      tap level with the inferred-status cross-check, plus the errno
      corpus rows for the expected refusals (0x8↔ENAVAIL precedented;
      0x6 mapping marked unwitnessed pending S2); verify the corpus
      replays green and the unwitnessed row is explicitly marked.

## 5. Rescan hal-write

- [x] 5.1 Add the `FslMcSysfs` bus-write rescan primitive to
      `dpaa2-hal`, route the production rescan through it, and delete
      the restool-routed fixed rescan path (ruling R-3.7-2, bead
      teb.14); verify the kernel-control tests cover the write and no
      production code path references restool for rescan.

## 6. Sitting S1 — lifecycle

- [x] 6.0 Extend the capture tap below the errno-flattening ioctl
      surface: emit the CMD/RSP pair from a kprobe/kretprobe on
      `mc_send_command` (fd stashed at the ioctl entry, the line
      grammar and the tapped-process predicate unchanged), so a
      refusal's RSP carries the firmware-written STATUS byte instead
      of the user-buffer echo; verify the parser replays the new
      program's output unchanged and an offline test shows a refused
      pair reaching a witnessed refusal verdict.
- [x] 6.1 Render the S1 suite: dpci pair create + root-ancestor
      connect + link/peer reads + destroy; dpdcei lifecycle with the
      V-DPDCEI-1 probes riding; dpdmai explicit-shape lifecycle; dpdbg
      create + second-create refusal (0x8 calibration) + destroy with
      the census-clean precondition; verify the vacuity lint passes
      and the preflight refuses on a stray dpdbg.
- [x] 6.2 Commit the pre-run record, run S1 on the board under the
      tap, and bank the captures with the verdicts citing raw
      evidence; verify the sitting closes census-clean and every
      banked verdict cites its frames.
- [x] 6.3 Re-prove the refusal-verdict logic offline against the
      banked 0x8 calibration capture, then flip the dpci, dpdcei,
      dpdmai, and dpdbg ledger rows; verify the ledger check and the
      live-differential pass on the banked evidence.

## 7. Sitting S2 — refusal and destructive

- [x] 7.1 Render the S2 suite behind its gate (refuses until S1
      evidence is banked and 6.3 is done): dpaiop refusal set (create
      0x6, open/destroy-of-nonexistent 0x8, token-0 get_api_version
      probe); dprtc reads + create-refusal + destroy scheduled as the
      final act with the closing reboot; verify the gate refuses when
      the S1 bank is absent and the schedule shows nothing after the
      dprtc destroy.
- [x] 7.2 Commit the pre-run record, run S2 under the tap (dprtc:
      sysfs unbind → portal destroy → read-back absent → closing
      reboot restores dprtc.0), and bank the captures including the
      0x6↔errno mapping as a finding; verify the reboot restored the
      DPL-born dprtc.0 and the finding cites its raw frames.
- [x] 7.3 Flip the dpaiop create/destroy/open/get_api_version and
      dprtc ledger rows on the banked refusal-differential evidence,
      and set the four dpaiop token-bearing reads `unreachable` citing
      DPAIOP-I1 plus the witnessed open-refusal; verify the ledger
      shows zero restool-default rows and the check passes.

## 8. Close-out

- [x] 8.1 Run the register sweep: dispose every tier-C baseline
      unknown as answered-by-sitting, moot-by-construction, or
      trigger-anchored by a stated condition (never a roadmap number);
      verify each baseline's register shows exactly one disposition
      per unknown.
- [ ] 8.2 Add the "Restool endgame" section to docs/ROADMAP.md
      (feature-complete = #13 → #14 dpl-generation → debug-facility
      thin row; quality debts listed non-gating with their bead
      homes) and sync the #13 row; verify docs build and the section
      matches the scoping record.
- [ ] 8.3 Script and run the restool-absent acceptance: a converge,
      observe, and teardown cycle on the board with restool absent
      from the filesystem, and the full-portal suite showing only the
      ruled not-carried classes; verify the scripted run's archived
      record shows no restool spawn.
- [ ] 8.4 Run `scripts/checks/quality-floor.sh` and sync the delta
      specs; verify all gates green and `openspec validate --strict`
      passes.

## Workflow follow-up

- Run /epic-review tier-c-families, then archive the change. The
  review brief includes: hunt claims backed only by source reading
  and verify each has a named witness (register row, sitting, or
  calibration re-proof).
