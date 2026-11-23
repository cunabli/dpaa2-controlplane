# Tasks

## 1. Codec substrate and status mapping (D1, D2, D9)

- [x] 1.1 Generalize the frame type and header codec in `dpaa2-hal` from the
      dpseci read debut: pure `encode`/`decode` over the 64-byte MC v10
      frame, stack-only, cited to `mc_v10/` lines; verify with unit tests
      and const-asserted offsets passing `cargo test -p dpaa2-hal`.
- [x] 1.2 Type the three-way outcome split (response / firmware status /
      transport refusal) with the whitelist `-EACCES` named distinctly;
      verify with unit tests covering each arm.
- [x] 1.3 Land the enumerated MC status → typed refusal mapping as an
      exhaustive match, unknown statuses riding a typed raw escape; sync
      `docs/baseline/mc-status.md` rows; verify the sweep test walks every
      enumerated status and the baseline doc agrees.
- [x] 1.4 Add property-based encode/decode round-trips for the codec
      substrate (ADR-0004 §6's lean miri/fuzz replacement); verify the
      property suite runs in `cargo test -p dpaa2-hal`.

## 2. Typestate portal handles (D3)

- [x] 2.1 Implement `Handle<Family, Open>` open-witness handles: open by
      family marker, command-by-token at `&mut self`, `!Clone`, explicit
      consuming close returning the MC verdict; verify with unit tests
      against a mock frame carrier.
- [x] 2.2 Add compile-fail tests witnessing use-after-close, double-close,
      cross-family token use, handle clone, and concurrent issue; verify
      all compile-fail cases fail for the stated reason.
- [x] 2.3 Implement the Drop leak auditor (audit record, no implicit close
      ioctl); verify with a unit test asserting the audit record and the
      absence of a sent frame.
- [x] 2.4 Add the startup firmware-version assertion (read version, refuse
      mismatch with a typed error before any other command); verify with
      unit tests on matching and mismatching versions.

## 3. Per-family command vocabulary (D1)

- [x] 3.1 Define the sealed per-family command sum pattern and land the
      first family's full verb set (create/destroy/open/close/attributes/
      wiring as applicable), every encoder cited to `mc_v10/`; verify
      encode fixtures against the banked capture corpus for that family.
- [x] 3.2 Land the remaining families' command sums in corpus-coverage
      order, same citation and fixture discipline; verify each family's
      fixture tests green before starting the next.
- [x] 3.3 Add the whitelist sweep test: every constructible command
      variant resolves to an accepted `mc-ioctl-policy.md` row, plus a
      compile-fail witness that a non-whitelisted id has no constructor;
      verify both tests green.

## 4. Migration ledger (D5)

- [x] 4.1 Land the migration ledger as an IR resident (ADR-0026): schema
      and rows keyed `family.verb`, one row per catalogued adapter and
      harness verb — write and read/observation verbs both — with the
      pinned command version unified against the verb catalogue, the
      backend authored, and gate-evidence ids; vet fixtures refuse a
      portal row without evidence, an unknown verb, a version conflict,
      and a missing row; verify the descriptor-ir gate passes and a
      second export is no-diff.
- [x] 4.2 Add the `cargo test` ledger checks re-deriving rows from the
      compiled sums against the exported JSON: a portal row without gate
      evidence fails; a migrated family with an unencoded read verb is a
      red row that fails; the pinned version column agrees with encoded
      command ids; verify each check trips on a seeded violation and
      passes clean.

## 5. Portal backend and selection seam (D4, D6, D10)

- [x] 5.1p Prework (knowledge-first, grilling 2026-11-10): the shared
      contract suite green on restool alone, the response-surface census
      (`docs/findings/mc-response-surface.md`), and the corpus response
      harvest; decode-seam decisions banked as D9/D12/D13.
- [x] 5.1R1 Reshape pilot (D12): the `Verb` trait, typed `send`, and the
      family-vocabulary macro, with dpmac migrated end-to-end; verify
      encode fixtures byte-identical, witnesses re-blessed, sweep and
      ledger checks re-derived, `cargo test -p dpaa2-hal` green.
- [x] 5.1S1a Portal startup facts and the errno judgment (D9): the
      capability self-read beside the firmware witness, the static
      disambiguation judgment as a pure function over the errno and the
      IR row facts, and device-node/carrier plumbing — Handle-independent,
      runs beside R1; verify judgment unit tests cover every collision
      and the ambiguous residue.
- [x] 5.1R2 Migrate dprc (the S2 dependency) and the first leaf batch to
      type-level verbs; verify the same anchors per family.
- [x] 5.1S1b Session wiring on the typed send seam; dpmac observed
      end-to-end against carrier fakes; verify the observation decodes
      the harvested fixture bytes.
- [x] 5.1R3 Migrate the remaining families; the value-level sums retire;
      verify the sweep enumeration is total and the ledger checks pass
      unchanged.
- [x] 5.1S2 The dprc census-spine decode and the `observe()` engine
      (D13) with harvested-byte fixtures; verify a full census through
      the portal against the fake MC.
- [x] 5.1S3 The actuation engine and the family plugs the contract cases
      need; `mc_contract_suite!` instantiated for the portal backend
      over fakes; every uncarried method one typed not-carried refusal;
      verify the shared suite green on both backends with no per-backend
      forks (the 5.1 acceptance).
- [x] 5.2 Implement verb-owner dispatch driven by the compiled ledger
      default plus the single global force-restool lever; verify unit
      tests cover the cross-family wire case (dpni migrated, dprc not)
      and the lever overriding every family.
- [x] 5.3 Carry the bounded busy-portal retry and tolerance policy to the
      ioctl path; verify a fake `EBUSY` sequence is retried within bounds
      and exhaustion surfaces the restool-equivalent typed refusal.
- [x] 5.4 Extend the Recording journal entries with the actuation's
      whole-session ordered captures (family/verb named, seq-stamped) via
      the `dpaa2-trace` vocabulary (ADR-0027); verify a recorded fake run
      holds the captures beside observed values.
- [x] 5.5 Add the CLI `--southbound` selector (ledger default, force
      restool) with the lever named in run report and dry-run preview,
      and a parse refusal test for any transport key in topology intent;
      verify CLI integration tests cover all three.
- [x] 5.6 Author the error corpus as an IR resident (the errno table
      with kernel and restool provenance, plus per-family policy rows)
      and replay it through both backends' error mapping; verify each
      row's typed errors are equal or match its recorded divergence
      direction, and that a stale divergence record fails (the
      equivalent-error-surfaces gate, offline half).

## 6. Differential machinery (D7)

- [x] 6.1 Build the offline byte-differential: decode banked `.mc`
      captures, match per command by mnemonic+operands, diff portal-
      rendered frames, report family/verb/first-diverging-byte; verify it
      passes on a correct family and names the byte on a seeded encoder
      drift, with restool bracketing chatter causing no failure.
- [x] 6.2a Reshape the online harness actuation onto the wire-primitive
      port (D16): the primitive seam trait with backend-routed and
      fake-backed implementations (portal leg macro-skeleton over the
      hal verbs, restool leg in dpaa2-mc reusing the intent adapter's
      builders), the online argv drive path and its actuation-side
      parsers deleted while the batch-script generator keeps its scoped
      argv renderer, and the primitive-port gaps closed (dpdbg/dprtc and
      dpci/dpdmai/dpdcei create and destroy, root bus rescan,
      endpoint-pair connect with an interface-qualified endpoint
      newtype) restool-carried with the portal refusing typed, raw
      `create_args` passing through restool and refusing typed under a
      forced portal; verify the reshaped driver walks a frozen suite
      against the fake backend with verdicts on read-back alone, raw
      restool output in the transcript, and committed batch scripts
      regenerating byte-identically.
- [x] 6.2b Add the backend-forcing selector flag (whole run or one
      family, either backend) named in the transcript, suites naming only
      actions; verify the same frozen suite file, hash-pinned, runs under
      both forced backends against the fake MC with no suite edit and
      equal verdicts.
- [x] 6.3a Build the typed teardown choreography (D17): a pure planner
      deriving the generator trap's order from a run's record (created
      objects newest first, each one severed, unbound, unplugged, and
      destroyed; severed boot edges restored last) and a walker over the
      wire-primitive port and the sysfs seam that mints a destroy only
      from a confirmed unbound state, transcribing every step and naming
      every failure; verify offline against fakes that the order agrees
      with the generator trap, a failed unbind never reaches destroy
      while the other objects still tear down, and a severed boot edge
      is restored last.
- [x] 6.3b Build the live differential driver: sequential two-run
      (run/observe/teardown × 2) with the standing settle discipline
      before each observation, diffing censuses and refusal surfaces, a
      pre-settle delta recorded as a settle-window finding; verify
      offline against the fake MC with a seeded divergence and a seeded
      timing-only delta.
- [x] 6.4 Wire the capture-tap referee cross-check: during tapped runs the
      tap payload must equal the journal's sent frame per step; verify
      offline against recorded tap output, board confirmation rides the
      campaign sittings.

## 7. Migration campaign (D8)

- [x] 7.1 Gate dpio first — the instrument-calibration family: fully
      sayable at the wire (portal encoders landed, create/destroy
      captures banked, lifecycle trace on disk), so a first-sitting
      failure attributes to the gate machinery, not the family — through
      the five-signal template (offline byte-diff, decode fixtures,
      error rows where the family has them, batched board confirmation =
      wire differential + observe differential under the tap (D19),
      ledger flip with evidence); verify the ledger row flips green with
      all five linked.
- [x] 7.2 Gate dpmac second on the proven instrument: land its
      create/destroy encoders as their own round (the corpus holds no
      dpmac create — fixtures cite restool source and the sitting's
      restool leg is the first live witness), then run the
      destroy-recreate witness of a lifecycle-only dpmac plus the
      refusal probe on a non-DPC mac-id; verify its rows flip with
      evidence.
- [ ] 7.3 Gate the high-risk wiring families risk-descending — dpni,
      dpsw, dpdmux — then the remaining leaves dpseci/dpcon/dpmcp/dpbp,
      one family per step against an otherwise-restool baseline, board
      confirmations batched per sitting; verify each family's ledger row
      flips with evidence before the next starts.
- [ ] 7.4 Gate dprc last (create/destroy/assign/connect/label/observe —
      the verbs every family's wiring rides); verify the full-portal run
      of the frozen MVP suite matches the restool baseline settled state
      and the ledger shows no restool default remaining.

## 8. Carried board coverage and close-out

- [ ] 8.1 Author the sustained root-portal contention row as a named
      unknown with its trigger and sitting assumptions pinned offline;
      verify the catalog renders it unknown-with-trigger, not a pass.
- [ ] 8.2 Re-arm the ADR-0024 mid-run overcommit witness on the portal
      transport (the named trigger fires) and run it at the first suitable
      sitting after 7.4; verify the V-ROLLBACK witness verdict is recorded
      and the ADR-0024 deferral retired.
- [ ] 8.3 Update `docs/ROADMAP.md` row #10 and the COVERAGE rows this
      change settles; verify `scripts/checks/quality-floor.sh` passes
      workspace-wide.

## Workflow follow-up

- Propose `portal-trace-conformance` (the PObserve lift + its ADR) once
  the first family has migrated and the journal emits real frame traces.
- Board sittings for 7.x confirmations and 8.2 follow the board
  interaction protocol (ADR-0003): pre-run record commit after offline
  gates, sittings scheduled with the operator.
- Archive via /opsx:archive after review; restool demotion note lands in
  the roadmap row at archive.
