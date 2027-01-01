# models/board — the board program's scenario modules and suites

Phase-5 artifacts of `verify-foundation` (design D7): each board suite
is generated from a **scenario module** here — a Quint module wrapping
the core machine's actions with picks restricted to the scenario and
guards that leave exactly one action enabled per state, so `quint run
--mbt` freezes the same trace under any seed. Raw `main.qnt` simulation
is not usable suite input: unconstrained picks reach total-deny objects
and restool-unreachable containers, and the generator refuses such
traces (correctly). Each suite owns a directory here (`models/board/<ID>/`)
holding its scenario module, frozen trace and generated
`.sh`/`.plan.json`, committed together with this ledger; result files
stay under `results/` (gitignored — operator material).

Online-driver suites (verify-foundation task 5.4 onward) come in a second shape: a
hand-authored **probe plan** (`probes.json`) beside — or instead of — a
driven trace, for the steps a trace cannot express (refusals are
disabled actions, write-only state has no expected observation). Probe
plans run under `dpaa2-verify drive --probes` with mandatory per-step
confirmation and the same safety envelope; their expectations are
human-written oracles, so the standing `board_artifacts` test only
guarantees they parse and clear the envelope, and the verdicts below
carry the judgment.

`RECOVERY-VERIFIED` is the recovery-guarantee marker (ADR-0003 §7):
committed when suite V-RECOVERY-1 passed, its presence is what lets the
generator emit mutating suites. `baselines/` holds the read-only board
snapshot script (`snapshot.sh`) and the committed clean-boot reference
(`reference.json`) a sitting's residue is diffed against.
`VERDICTS.json` is the machine-readable side of the suite ledger below:
one entry per run (suite → run label → pass/fail, steps judged, hook
lines, date, revision, plan hash, archive), written by `dpaa2-verify
diff` and read by the ledger lint, so a status cell here or a "verified
(V-…)" cell in `models/COVERAGE.md` has to match a recorded verdict.

## Suite ledger

| Suite | Module | Status |
|---|---|---|
| V-RECOVERY-1 | `recovery.qnt` | **passed** 2026-08-23 — recovery diff clean, all steps conform |
| V-DPRC-1 | `vdprc1.qnt` | **diverged twice**, model amended each time (ADR-0007). Rev 1 2026-08-23: sibling move refused → single-hop law. Rev 2 2026-08-23: anchored the two-hop route and the `dprc unassign` rendering, but standalone destroy of the moved dpni hit MC "No privilege" (restool exited 0 — read-back caught it) and the container destroy *evicted* its foreign resident instead of cascading → creator-bound destroy authority + release/evict by ownership; rev 2 left an ownerless dpni in dprc.1 that only a reboot clears. Rev 3 (repatriation route) **passed** 2026-08-23, 13/13: both unassign/assign directions exercised twice, repatriation restored destroy authority (ADR-0007 §2's positive anchor), and owned-resident release re-anchored with a dpbp |
| V-DPNI-1 | `vdpni1.qnt` | **passed** 2026-08-23 — destroy-while-plugged of a child-container dpni succeeded, confirming the in_use-blindness law. The suite probes only `dprc show`, so the bare create's defaults were never read back and DPNI-I7 stays open (ledger pass, verify-foundation task 5.6) |
| V-LIFE-DPNI-1 | `vlife_dpni1.qnt` | **passed** 2026-08-23 — kernel bound the dpni through the §5 canonical order; census draw satisfied (positive face of DPBP-I4) |
| V-LIFE-DPNI-1-journal | `V-LIFE-DPNI-1-journal.sh` (hand-authored) + `verdicts/` | **passed** 2026-11-30 (rev 1), 9/9 judged of 10 steps (trace-consolidation task 5.2, bead dpaa2-controlplane-4dy6.16) — the first journal-witness sitting: the suite's frozen trace driven online through `drive --journal` on the ledger default, the run's four wire actuations (dpmcp/dpbp/dpcon creates and the dpni create, three portal frames each) frozen as an observed-live witness, and the offline conformance triage ADMITTED the lifted journal through both machines — promoted as `data/dpaa2/lx2160a/conformance/vlifeDpni1-journal-rev1.json`, the gating replay corpus's first live entry (ADR-0025 §4). The witness lawfully carries no plug/rescan/bind rows: plugs and rescans journal nothing by the mapping law, and the walk's kernel binds ride `BoardIo::sysfs_write` below the recording seam (flx ledger) — the board still performed and passed them (steps 6–9). Teardown by the script's transcript-recovered trap, board clean |
| V-LIFE-DPIO-1 | `vlife_dpio1.qnt` | **passed** 2026-08-23 (rev 2), 6/6 under ADR-0008 — the kernel binds one dpio per CPU and the boot layout fills every seat, so a dpio created at runtime never binds; the probe fails inside the kernel and leaves nothing drawn. Rev 1 diverged only in the harness: the model expected a bind, and the teardown leaked the plugged dpmcp companion because restool refuses to unplug a driver-bound object and the refusal went to /dev/null. Both fixed; rev 2 left no residue and the companion was reclaimed cleanly |
| V-LIFE-DPSECI-1 | `vlife_dpseci1.qnt` | **passed** 2026-08-23 (rev 2), 6/6 under ADR-0008 — the crypto-API algorithm names are one global namespace and the boot-time dpseci claims them, so every later dpseci is refused its registrations and stays unbound for the rest of that boot. Rev 1 never got that far: `dpseci create` mandates `--num-queues` and `--priorities` together, so the bare create was refused. Regenerated with restool's own example pair, 2 queues at priorities 2,4. Teardown residue fixed with V-LIFE-DPIO-1's; rev 2 clean |
| V-LIFE-DPDMAI-1 | `vlife_dpdmai1.qnt` | **passed** 2026-08-23 (rev 2), 6/6 under ADR-0008 — the reference kernel registers no qdma driver at all, so nothing ever claims a dpdmai; the unbound read-back is the conforming answer, not a gap in how the kernel handles MC defaults. It settles nothing about the defaults themselves: the suite probes only `dprc show`, so DPDMAI-I5's MC-chosen queue count is unread, and DPDMAI-I3's consumer-shape coupling is unfalsifiable with no consumer (ledger pass, task 5.6). Rev 1 diverged only on the model's bind expectation and leaked its dpmcp companion through the same teardown hole; both fixed, rev 2 clean |
| V-LIFE-DPDCEI-1 | `vlife_dpdcei1.qnt` | **passed** 2026-08-23 (rev 2), 5/5 — create, plug and destroy of a dpdcei in a scratch container, no driver to await. Rev 1 failed at the restool layer, not the MC: there is no bare `dpdcei create`, since restool mandates `--engine` and `--priority`. Regenerated with an explicit DPDCEI_ENGINE_DECOMPRESSION at priority 1 |
| V-DPCI-1 | `vdpci1.qnt` | **passed** 2026-08-23 (rev 2), 7/7 — answers dpci.md unknown #2: the MC destroys a connected dpci without demanding a disconnect first, the edge dying with the object as the model assumed, and the connect itself is legal while both endpoints are unplugged. Rev 1 diverged twice over: the connect was issued on the scratch container the pair lives in and the MC refused it with No privilege, which anchored the topology-changes option-bit finding (connects now render against the root ancestor); and the conforming rev-2 connect was then scored wrong by a read-back parser that knew only one family's wording for the peer line |
| V-DPSW-1 | `vdpsw1.qnt` | **passed** 2026-08-23 (batch 3), 9/9 — the switch driver does take a dpsw created at runtime, but only one built in the shape it accepts: control interface on, flooding and broadcast both scoped per FDB. Those are not restool's silent defaults — the driver code refuses the default shape at probe — so the create carries them explicitly; the refusal itself was never issued on the board and stays a code-derived prediction (ledger pass, verify-foundation task 5.6). The census drew the created dpmcp and dpbp companions rather than any boot resident, and the connect read back through the per-interface dialect |
| V-DPDMUX-1 | `vdpdmux1.qnt` | **passed** 2026-08-23 (rev 2, batch 3), 7/7 — the evb driver takes a runtime dpdmux and gates only on the object's API version, so no create-time configuration is at stake; the uplink-to-dpmac connect was clean. Rev 1's own face passed too, but its unspaced teardown reproducibly tripped the ADR-0008 rescan race: three boot residents silently unbound in one scan window — the boot dpni among them, which took the management interface down — plus a boot dpmcp fully removed and re-added. A settle after each destroy removed every marker and every casualty in rev 2 |
| V-LINK-1 | `vlink1.qnt` | **passed** 2026-08-23 (batch 4), 4/4 — answers dpci.md unknown #1 and settles DPCI-I5: a restool-created dpci pair reads `link status: 0 - down` right after the connect, with the peer named and the peer's priorities visible. The edge is up and the link is not; the connect carries no link state and restool, which has no enable verb for this family, can never raise it — link-up is the consumer's to grant |
| V-LINK-2 | `vlink2.qnt` | **passed** 2026-08-24 (rev 3, batch 4), 16/16 — the first suite to flap a wired dpmac. With a real cable pull, `dpni info`'s `link status:` tracked PHY reality down and back up, and since every kernel link push carries `state_valid=0`, that answers dpmac.md unknown #2 on the kernel path: the `up` bit does take effect, with propagation lag. Revs 1 and 2 both read a stale `up` at the flap-down step, for two causes the bench work separated: an admin-down of the peer's interface never drops the light it transmits, so only pulling the cable is a link-down stimulus on this wiring; and the MC-visible link state lags the local carrier flag, so a probe fired the moment the operator acknowledges reads the old answer. Rev 3's acknowledgments require the carrier flag and the restool read-back to agree before continuing; the post-sitting census was clean at the 97-object baseline, so the teardown reclaimed the full scratch set. Evidence probes also caught both endpoint lines' `, link is up/down` text co-varying with the flap while the connection edge itself persisted — DPMAC-I5's law stands, its assumed independence from link state does not |
| V-DPDBG-1 | `vdpdbg1.qnt` + `probes.json` | **passed** 2026-08-24 (rev 2, batch 5): trace 4/4, probes 10/10 — the online driver's first outing and the first probe plan. The lifecycle face conforms once the verbs are rendered bare: restool's `dpdbg create`/`destroy` take no arguments (root container hardcoded, id pinned to 0), which also makes the non-root half of DPDBG-I1 restool-unreachable — recorded, not dropped. The singleton refusal is MC No resources (0x8). `set` takes exactly one module option per invocation (rev 1 tripped on the combined form) and `--level=99` is refused by firmware with Configuration error (0x6), not clamped. Both dumps exit 0 with the artifact only in the MC log — DPDBG-I3's law held on the board |
| V-DPDBG-2 | `V-DPDBG-2.sh` (hand-authored) | **passed** 2026-09-14 (rev 1), 8/8 (dprc-encapsulation task 6.1, bead dpaa2-controlplane-cd3.14) — DPDBG-I4's sysfs face, the register's last #4-owned pointer. The created singleton's bus node was present right after create with no sync or rescan issued (root-container autorescan, the V-DPRC-4/V-DPRC-5 route), held no driver link either unplugged or plugged (modalias `fsl-mc:v00001957ddpdbg`; no driver exists for the type), and was gone in the post-destroy read-back — teardown judged on read-back because `restool dpdbg destroy` prints success unconditionally. Residents pre/post PASS, dmesg quiet, `mcp` flat 203 → 203: a root object-family create/destroy cycle moves no portal (V-POOL-4 corroborated), and with no container created this boot the ADR-0011 one-portal shape had no trigger — consistent with its first-cycle candidate reading |
| V-DPRTC-1 | `probes.json` | **passed** 2026-08-24 (batch 5), 4/4 — the dprtc singleton refuses a second create with the same No resources (0x8) as dpdbg's, hinting at a shared firmware path, and `dprc show` is byte-identical before and after: the 10.37 blast-radius fix observed |
| V-DPRTC-2 | `probes.json` | **passed** 2026-08-24 (batch 5), 3/3 — API version 2.3 (the flib's, not restool's 2.0 header), a verbose surface with no time or frequency anywhere (DPRTC-I3 anchored), kernel ownership confirmed through the registered driver name `fsl_dpaa2_ptp` and its PTP chardev, and the DT ptp-timer window recorded for unknown 5's observable half. Unknown 6 was left open there and answered by **rev 2** (2026-08-29, 5/5): `ethtool -T` on the kernel dpni lists `onestep-sync` among the hardware transmit timestamp modes and the DPAA2 PTP clock advertises 2 alarms, 2 external timestamps, 3 periodic outputs and PPS — one-step 1588 is claimable on this kernel/firmware; the manual's "two-step only" row is stale |
| V-DPRTC-3 | `probes.json` + `postboot.probes.json` | **passed** 2026-08-24 (rev 2, batch 5), 8/8 + postboot 3/3 — answers dprtc.md unknown 3: the DPL-born dprtc.0 *can* be destroyed by GPP software, but only unbound; while the driver holds it, restool's own client guard refuses before the MC is asked. The sysfs unbind takes kernel PTP down with it (chardev gone with the driver link), the destroy reads back absent at a 96-object census, and the closing reboot restores object, driver and chardev at the 97 baseline — the recovery guarantee's restore direction verified for the first time on a deleted DPL-born resident. Rev 1 failed only in the harness: the unbind named the hyphenated module spelling where sysfs carries the registered underscore name |
| V-TRAF-0 | `vtraf0.qnt` + `traffic.sh` (suite hook) | **passed** 2026-08-24 (rev 3, batch 6), 14/14 and both legs: the peer's 16-frame broadcast burst counted 16 on the dpni (`ingress_all_frames` 0 → 16) and 16 on the kernel netdev; 8 pings unicast to the peer port's MAC counted 8 out (`egress_all_frames` +8) and 8 in on the peer, as `ip4` and `drops` — that port's `rx packets` line never ticks, which read as "no rx" in rev 1 until the other two counters were read. The dpni's own statistics pages are an exact frame oracle, so reachability needs no capture on either side. Revs 1 and 2 ran under the online driver and settled the same numbers, but the shape was wrong: a probe plan cannot name what the trace created, so its by-hand teardown left the companions behind twice (six residue objects, removed by hand), and its per-step prose was unreadable at the prompt — hence the suite hook, and the closing `No privilege` in teardown.log is the vacuous boot-edge restore on a bare boot, as in V-LINK-2 |
| V-READBACK-1 | `vreadback1.qnt` + `readback.sh` (suite hook) | **passed** 2026-08-29 (rev 2), steps 6/6 + hook 10/10 — the corrected hook oracle confirms the rev-1 read-back. Five bare creates in one scratch container (dpni, dpdmai, a dpio on DPIO_NO_CHANNEL, dpbp, dpdcei), each read back with `info` from the hook while the set stood. The hook's read-back corrected the prediction rather than the board: a bare dpni carries 16 MAC entries and 0 QoS entries, not the 80/64 the baseline table had taken from restool's maxima (DPNI-I7 settled; the hook now asserts the observed defaults). Recorded: a bare dpdmai is 1 queue × 2 priorities (DPDMAI-I5), a NO_CHANNEL dpio keeps its requested 8 priorities (DPIO-I3's reported half), a runtime dpbp's bpid equals its object id (DPBP-I5 stays unfalsified), dpdcei reports API 2.3 (its version half). Rev 1 (2026-08-25) had the hook oracle wrong on two rows (8/10) and was regenerated; both sittings were judged clean by the structured snapshot, zero deltas against the clean-boot reference. The dpio is the first suite to render a family with `--create-args` |
| V-LINK-5 | `vlink5.qnt` | **ran once** 2026-08-23 (batch 4) and **retired with its answer** — answers dprc.md unknown #9: `dprc assign --plugged=0` on a kernel-bound, link-up, netdev-backed dpni exited 240 (8-bit −EBUSY) with the object still plugged and the driver still bound. A refusal, not a race and not a silent drop, and the second anchor after V-LIFE-DPIO-1 rev 1's teardown refusal on a driver-bound dpmcp. Every other step passed. The model's `unplugAt` now requires an unbound object, which makes the probing step untraceable — the retirement is the finding, and the module header carries the do-not-regenerate note. The committed trace is re-frozen from the amended model, which no longer reaches the unplug step (15 states); the verdict was obtained on the earlier, equivalent 16-step trace, and the suite can simply be rerun |
| V-DPSW-4 | `vdpsw4.qnt` + `refusal.sh` (suite hook) | **passed** 2026-08-29 (rev 1), 7/7 + hook 2/2 — V-DPSW-1's refusal face (DPSW-I1's refusal face, DPSW-I2): the same create+connect trace, but the switch is built the way restool's silent defaults build it (flooding PER_VLAN, broadcast PER_OBJECT, via `--create-args dpsw=--num-ifs=2`, which drops the PER_FDB flags the positive suite carried). The MC created and connected that switch without complaint — `restool dpsw info` reads flooding `DPSW_FLOODING_PER_VLAN`, broadcast `DPSW_BROADCAST_PER_OBJECT` — and the kernel `fsl_dpaa2_switch` driver refused it at probe: dmesg `Flooding domain is not per FDB, cannot probe`, error −95 (EOPNOTSUPP), driver link empty. So the refusal is the kernel's, not the MC's. The trace has no kernelBind step; the hook read the negative outcome. A code-derived prediction in V-DPSW-1, now issued on the board |
| V-DPDMUX-2 | `vdpdmux2.qnt` + `uplink.sh` (suite hook) | **diverged, final** (rev 1–5, 2026-08-29), model guard kept (ADR-0009). DPDMUX-I8's refusal face: the demux uplink (interface 0) may only face a dpmac, model-forbidden in `connect.legalPorts`, so the illegal pairing lives in the hook. MC 10.39 *accepts* `dprc connect` of a dpni onto the uplink and then refuses the disconnect from either end, Configuration error (rev 2) — a pairing it cannot undo. Rev 5, from a fresh boot, settled the downlink cleanly: the connect was accepted with the state agreeing (`dpdmux info` interface 1 = the dpni, `dpni info` endpoint = `dpdmux.N.1`), and no end could disconnect it — dpni end 0x6, demux downlink end 0x6, demux uplink (bare name) 0x8 — so a dpni is un-disconnectable on any interface. No pairing survived a reboot (all interfaces read none before any connect) or a destroy-and-recreate (rev 5), refuting rev 4's ghost hypothesis. Rev 3's refused-connect-that-still-connects and rev 4's ghost stand as observed on their boots; rev 3's shape did not reproduce on rev 5's fresh boot. The model keeps its `legalPorts` guard ahead of the firmware (ADR-0009). **Management-link risk**: the teardown destroys a connected pair — run it last in a sitting, expect a rebind or reboot (ADR-0008 §7). Rev 5's hook additionally ran an in-run phase-4 destroy that tripped the rescan race and took the management interface down; that phase is removed from the committed hook |
| V-DPRC-6 | `vdprc6.qnt` + `moves.sh` (suite hook) | **passed** 2026-08-29 (rev 1), 4/4 + hook 3/3 — V-DPRC-1's plugged-move face (DPRC-I3, a plugged object cannot be moved) plus the sibling-move status the MC status register listed as unknown. The trace stands two scratch containers and a dpbp plugged in the first; nothing is bus-visible (DPRC-I6), so the refusals are the MC's own gate, not a driver's. (a) Pulling the *plugged* dpbp one hop up to the root is refused by restool's own client guard (`cannot be moved because it is currently in plugged state` / `unplug it first`) before any MC command, and the dpbp stays in dprc.2. (b) After unplugging, the single-command sibling move (`dprc assign --child`, siblings) with the exact rendering V-DPRC-1 rev 1 used (which exited 255) is refused by the MC with No privilege (0x4), which fills the register's unknown sibling-move text |
| V-DPAIOP-1 | `probes.json` | **passed** 2026-08-29 (rev 1), 6/6 — DPAIOP-I1/I2 refusal probes: `dpaiop create --aiop-container-id=dprc.1` on this AIOP-less silicon is refused Configuration error (0x6, exit 250), nothing created; issued against the root container, which itself permits object creation, so the refusal confirms container create-permission does not imply create-permission — the platform gate lives in the MC's dpaiop create handler, not the DPRC options. `dprc create --options=DPRC_CFG_OPT_AIOP` was accepted the same sitting (the AIOP-flagged container created, unplugged, destroyed cleanly), so only `dpaiop create` is gated |
| V-DPSECI-1 | `probes.json` | **passed** 2026-08-29 (rev 1), 8/8 — DPSECI-I2 create-validation: `--num-queues=1 --priorities=0`, `--priorities=9`, and `--num-queues=2 --priorities=1` are each refused by restool's own parser (exit 234, `Invalid priority value.` / `Please set 2 priorities`) before any MC command is built, so the MC-layer validation is unreachable through restool — that unreachability is the finding, not an MC refusal. The positive lifecycle face is V-LIFE-DPSECI-1 |
| V-DPNI-2 | `probes.json` | **passed** 2026-08-29 (rev 1), 12/12 — the DPNI-I6 inversion and the num_queues ceiling: `dpni create --max-senders=8` (a dead v9-era option) creates the dpni and prints its id, *then* exits 234, so exit status is no side-effect oracle and convergence rests on read-back (the object stands, reads back present, and is destroyed by the next step); then a bracketing walk of num_queues 32, 24, 28, 20 — all accepted at create. restool caps the option at 32, so the MC ceiling (if any) lies at or above restool's reach (the true WRIOP-3.0.0 ceiling is dpni.md unknown 2); the walk found no refusal, and the closing census read dpni.1 absent |
| V-DPRC-5 | `vdprc5.qnt` + `visibility.sh` (suite hook) | **passed** 2026-08-29 (rev 1), 3/3 + hook 4/4 — DPRC-I6 and DPCI-I3's rescan face. A dpci created in a scratch child never appears under `/sys/bus/fsl-mc/devices`, before or after `dprc sync`, while `dprc show` lists it in the child all along: bus visibility reaches root residents only (DPRC-I6 held). The root-created dpci was on the bus *before* the hook's explicit rescan — `/sys/bus/fsl-mc/autorescan` reads 1 on this BSP, so the dprc driver rescans on the MC's object-added interrupt and a root create becomes bus-visible without the mutator asking. The MC-side law (a create command triggers no rescan, `createTriggersRescan=false`) stands; the sysfs lag DPCI-I3 describes is closed by a kernel setting here, so it is a BSP property to read, never a law to assume |
| V-DPRC-3 | `vdprc3.qnt` + `lock.sh` (suite hook) | **passed** 2026-08-29 (rev 2), steps 2/2 + hook 6/6 — DPRC-I11, dprc.md unknown 4. Rev 1 (2026-08-29, 2/2, hook 6/7) **failed on one prediction; the board did not diverge**: `set-locked --locked=1` from the root is accepted; under the lock a `dprc assign --plugged=1` on the child's dpbp is refused No privilege (0x4) and reads back unplugged; `dprc show` and `dpbp info` keep working; `--locked=0` from the root lifts it and the plug then succeeds. The one FAIL was the register's guess: `dprc set-label` on the locked child's dpbp is *accepted* and the label reads back — the lock strips assign, not labels. The corrected hook (rev 2 asserts the label lands) passes 6/6. restool's `set-locked` always opens the target's parent portal, so a child-portal unlock stays unreachable through restool; the rev 1 verdict stands as recorded |
| V-DPCI-2 | `vdpci2.qnt` + `pair.sh` (suite hook) | **passed** 2026-08-29 (rev 1), 20/20 + hook 1/1 — dpci.md unknowns 3, 4, 5. Sixteen 2-priority dpcis in one scratch child plus two in the root were all created: the bounded ceiling walk found no ceiling (19 dpcis stood at once with the hook's fixture; no pool in the `--resources` walk names dpci). The two root dpcis connect to each other inside the root (unknown 3: same-container connect is legal there). The hook's 1-priority fixture connected to a 2-priority dpci without refusal (unknown 5: accepted, not rejected), but each end's `dpci info` reports **its own** count as `peer's num_of_priorities` — the peer attribute mirrors the local value, so which count the link carries is unobservable from the control plane; recorded as ambivalent (a traffic probe settles it, restool cannot). The teardown of 19 objects including the connected root pair was clean: spaced destroys, no bus incident, zero snapshot deltas |
| V-GENDPL-1 | `vgendpl1.qnt` + `dpl.sh` (suite hook) | **passed** 2026-08-29 (rev 1), 4/4 + hook 1/1 — DPDCEI-I2 and DPDMAI-I4 (DPAIOP-I3 is re-anchored: no dpaiop can exist on this silicon, V-DPAIOP-1). `generate-dpl` of a scratch child holding a dpdcei (`--engine=DPDCEI_ENGINE_DECOMPRESSION --priority=2`), a dpdmai (`--priorities=2,4`) and a dpci (`--num-priorities=2`) is not a round-trip: the dpdcei node carries `engine` only — the priority is write-only, absent from `dpdcei info` as well; the dpdmai node emits `priorities = <0x2>`, the *count* `dpdmai info` reports, where the DPL grammar expects the list `<2 4>`, so a re-applied DPL builds a different object; the dpci round-trips (`num_of_priorities = <0x2>`); and the child container is emitted with `parent = "none"` and the default option string, i.e. as a root. The emitted `.dts` is kept beside the results; the by-eye diff is folded into dpdcei.md/dpdmai.md's owners via COVERAGE |
| V-DPRC-2-NOCREATE-1 | `vdprc2nocreate.qnt` | **passed** 2026-08-29 (rev 2), 2/2 — rev 1 (2026-08-29, 1/2) failed on the predicted refusal: a dpbp create into a child made *without* `DPRC_CFG_OPT_OBJ_CREATE_ALLOWED` succeeds and reads back in the child, because restool issues every create through the root's portal with the child's open token and the bit gates only creates from the child's *own* portal — one restool never opens. Rev 2 carries the observed expectation (no refusal) and passes: OBJ_CREATE_ALLOWED does not constrain a parent creating on the child's behalf, and its refusal face is unreachable through restool. The rev 1 verdict stands as recorded |
| V-DPRC-2-NOSPAWN-1 | `vdprc2nospawn.qnt` | **passed** 2026-08-29 (rev 2), 2/2 — rev 1 (2026-08-29, 1/2) refused as predicted but with the wrong status: a `dprc create` under a child made without `SPAWN_ALLOWED` is refused Configuration error (0x6), not the predicted No privilege, and the child stays empty. Rev 2 carries `--expect-refusal 1="Configuration error"` and passes |
| V-DPRC-2-NOALLOC-1 | `vdprc2noalloc.qnt` | **passed** 2026-08-29 (rev 2), 2/2 — rev 1 (2026-08-29, 1/2) refused as predicted but with the wrong status: a dpbp create into a child made without `ALLOC_ALLOWED` is refused No resources (0x8) — the child cannot draw the buffer-pool id from its parent's pool, so the create fails as a resource shortage, not a privilege check. Rev 2 carries `--expect-refusal 1="No resources"` and passes |
| V-DPRC-2-TOPO-1 | `vdprc2topo.qnt` + `topo.sh` (suite hook) | **passed** 2026-08-29 (rev 1), 4/4 + hook 1/1 — with `TOPOLOGY_CHANGES_ALLOWED` added, a disconnect and a connect issued *on the child* (`dprc disconnect`/`connect dprc.2 …`) both succeed. The control for V-DPCI-1 rev 1: that No privilege was the missing topology bit, and connects rendered against the root ancestor never needed it |
| V-DPRC-2-PL-1 | `vdprc2pl.qnt` + `pl.sh` (suite hook) | **passed** 2026-08-29 (rev 1), 2/2 + hook 2/2 — `PL_ALLOWED` is accepted at create and reads back in `dprc info --verbose` (options 0xc7: SPAWN, ALLOC, OBJ_CREATE, IRQ_CFG, PL); nothing else in the surface changes and a dpbp create in that child behaves as in a default one. What the bit enables is not observable through restool |
| V-DPMAC-1 | `probes.json` | **passed** 2026-08-29 (rev 1), 5/5 — DPMAC-I7 / dpmac.md unknown 7. `dpmac info --verbose` on the five unwired ports prints exactly 28 counter rows each, out of the 62 restool 2.4 asks for: the 34 counters MC 10.39.0 does not know are refused and skipped silently (`dpmac_commands.c` swallows the error), identical across the 25G (CAUI) and 10G (XFI) ports, so the vocabulary is firmware-wide, not per port, and the row count is the only observable of a refusal. Surface: endpoint state −1 / no object, link type PHY, max rate per interface type |
| V-DPRC-4 | `probes.json` | **passed** 2026-08-29 (rev 1), 9/9 — dprc.md unknowns 5, 7, 10, 11, 12. `dprc show mc.global` lists dprc.1 alone; `dprc info mc.global` and `dump-mem mc.global` are refused by restool itself (`dprc.0 does not exist` / `Invalid MC object name`, exit 234) before any MC command — the alias exists for `show` only; `dprc show mc.global --resources` is accepted and lists the MC-level pools (bp 63, mcp 203, swp 49, fq 1981, cg 253, qd 253, …). `dump-mem dprc.1 --partition_id=MEM_PART_PEB` prints one page holding one free block (offset 0x80000, 1.5 MiB). dpmcp.14 reads back plugged in dprc.1 — a consumed companion, not an id hole (the 5.5 premise corrected). `/dev/dprc.1` is 0600 root:root and the only udev rule naming dprc tags dprc.1 to start the provisioning unit with no mode change, so the portal needs root. `/sys/bus/fsl-mc/autorescan` reads 1 |
| V-POOL-1 | `vpool1.qnt` + `pool1.sh` (suite hook) | rev 2 2026-08-29, steps 16/17 + hook 2/2 (residents; the faces recorded) — **the plug is refused before the firmware is asked**: `restool dprc assign --plugged=1` on a dprc exits with "Cannot change plugged state of dprc", a rule restool applies itself (dprc_commands.c) and one dprc.md had recorded from the tool's help; the design overlooked it. The child stayed unplugged, the bus match refuses unplugged objects and exempts only the root dprc, so faces (c)–(e) were skipped again. Through restool a runtime-created child container is never kernel-driven; a kernel-driven child exists only when the DPL defines it at boot. Whether the firmware would accept the plug from a raw command is the one route left (`mc-portal-backend`, #10). The suite retires at rev 2 with the frozen trace as the evidence. Rev 1 (2026-08-29) **passed**, 16/16 + hook 8/8 — DPBP-I2's child half held (every plugged resident is MC-listed in the scratch child yet absent from the bus), but the hand-bind the notes planned wrote to a device that does not exist: a restool-created child container is *unplugged*, so it has no bus node and nothing to bind. Faces (c)-(e) were skipped as designed and DPBP-I4/DPRC-I8 keep their online-driver anchor. The cut runs deeper than the skipped faces — 5.10's DPRC-I6 evidence was gathered on an unplugged child too — so whether a *plugged* child is kernel-driven (its own bus, pools, residents probed) is the question the corrected rev 2 answers, with the plug added as a trace step |
| V-POOL-2 | `vpool2.qnt` + `pool2.sh` (suite hook) | rev 2 2026-08-29, steps 16/17 + hook 3/3 — the same refused plug as V-POOL-1's; the one judged line held again (the dpbp stayed plugged and MC-listed through the cycle). DPBP-I3/DPCON-I5's free-path cycle stays unobservable here and DPMCP-I3 keeps its `pool-objects` anchor; the suite retires at rev 2. Rev 1 (2026-08-29) **passed**, 16/16 + hook 2/2 — the same scratch child as V-POOL-1, unplugged and unbindable, so the dpni unbind/rebind cycle DPBP-I3/DPCON-I5 need never ran; the only judged line held (the dpbp stayed plugged and MC-listed through the hook). DPBP-I3 and DPCON-I5 stay open — the free path is Linux-side and not restool-observable — and DPMCP-I3 re-anchors to `pool-objects` (#6). Rev 2 plugs the child as a trace step, as V-POOL-1's |
| V-POOL-3 | `vpool3.qnt` + `pool3.sh` (suite hook) | **passed** 2026-08-29 (rev 2), 1/1 + hook 4/4 — the corrected count: one opener held the portal, 119 were refused `EINVAL` (K=120), and the pool answered after the release. Rev 1 (2026-08-29, 1/1 + hook 2/2) found the law — DPMCP-I2 falsified as stated: the second opener of `/dev/dprc.1` fails `open()` with `EINVAL` while the first is held, not `ENXIO` at exhaustion, with over a hundred portals still free. The uapi allocates the extra portal on the root container's behalf and records the root as the consumer of its own child dpmcp — a device-link cycle the kernel refuses (ADR-0006 amendment). The two PASS lines are the pool recovery and the residents rule; the hook counted the refused openers as zero because a failed `exec` ends the subshell before the counter, so the RECORD lines carry the real count — corrected for a rev 2 |
| V-CONC-1 | `vconc1.qnt` + `conc.sh` (suite hook) | rev 1 2026-08-29, steps 1/1, hook 1/4 — **the firmware-concurrency question could not be reached; not a divergence.** `/dev/dprc.1` admits one opener at a time on this kernel (V-POOL-3's `EINVAL`): the second writer of every concurrent face failed `open()` before a command reached the MC — half of a two-writer create race, so 64 objects never listed. ADR-0006's single-writer stance is now enforced by the kernel rather than asked of operators, and whether the firmware serializes two portals stays open (it needs a second portal the uapi does not grant). The one reading that survived: 26 of 32 destroyed ids were minted again, lowest-free (ADR-0010). Not an invariant row — it amends ADR-0006 |
| V-CEIL-1 | `vceil1.qnt` + `ceil.sh` (suite hook) | rev 2 2026-08-29, steps 1/1, hook 8/9 — the same numbers to the object (dpbp 63, five families at the cap of 64, the dpni refused at the 18th, MC portals 200 → 138 → 138) and the answer rev 1 lacked: the checkpoint snapshot taken *after the scratch child was destroyed* still reads 138 portals, and only the reboot restores 203. A destroyed dpmcp's portal is gone for the rest of the boot — a firmware leak, not a container quota (ADR-0011 §3 settled; DPMCP-I6). The FAIL line is that leak, as in rev 1. Rev 1 2026-08-29, steps 1/1, hook 7/8 — **the one FAIL is a finding the hook could not expect, not a leak.** A dpbp is refused exactly at the buffer pool's free count (63, `No resources`) and every unit comes back on destroy — the census predicts the refusal to the object. dpcon, dpmcp, dpci, dpdmai and dpdcei all reach the cap of 64 in a scratch child with their pools restored after the destroys (dpci's ceiling, "above 19" at 5.10, is now "above 64"). A dpni is refused at the 18th with every listed pool showing room — an unlisted resource. And a destroyed dpmcp does not return its portal to the parent's listing (64 created, 62 drawn, none back after 64 clean destroys) — the FAIL line. Both ambivalent findings are ADR-0011; the snapshot now captures the pools so the next diff can settle them |
| V-POOL-4 | `vpool4.qnt` + `pool4.sh` (suite hook) | **passed** 2026-08-30 (rev 2), 1/1 + hook 8/8 — a dpio create draws one `swp` and one `swpch.8wq`; a dpni create draws 4 fq, 2 cg, 2 qd, 4 kp.wr0.ctlui, 3 plcye.wr0.ctlui, 3 qpr, 1 ifp.wr0, 1 prp.wr0.ctlue, 1 prp.wr0.ctlui and 1 plcy.wr0.ctlui; the draw is linear to the unit, `mcp` never moves, every unit returns on destroy, and both snapshots read 0 deltas. ADR-0012 open question 1 settled; DPMCP-I7. Rev 1 (2026-08-30, 1/1 + hook 6/8) read the identical twelve RECORD lines; its two FAIL lines were the hook's own linearity check comparing the `old->new` strings, whose absolute readings differ at every step by construction — corrected to compare signed differences for rev 2 |
| V-DPNI-3 | `vdpni3.qnt` + `dpni3.sh` (suite hook) | rev 1 2026-08-29, steps 9/9, hook 2/4 — **failed on two predictions; the board did not diverge.** The primary MAC survives both an unbind and a rebind: a MAC set from the netdev reached the firmware and the remove-path reset did not clear it (DPNI-I8's predicted clear did not happen), and a second MAC set through restool while unbound was carried by both the firmware and the new netdev after the rebind (DPNI-I2's predicted reset did not happen). Both laws are falsified for the primary MAC — the driver keeps a non-zero firmware MAC and randomizes only a zero one (DPNI-I3). Max frame length read 1536 while unbound. The hook oracle is inverted for a rev 2; the rev 1 verdict stands as recorded |
| V-LINK-4 | `vlink4.qnt` + `link.sh` (suite hook) | **passed** 2026-08-29 (rev 2), 12/12 + hook 3/3, checkpoint snapshot clean — the inverted write separated nothing, and the kernel says why: dpmac.7 is a PHY-typed port, and on those the ethernet driver routes both `ethtool -A` and `ethtool -a` to phylink — the read returns phylink's own configuration (autoneg on, manual rx/tx bits) and the write updates that configuration and the PHY's advertisement; `dpni_set_link_cfg` and `dpni_get_link_state` are never touched. (a) read off/off — phylink's default, not a negotiated reality; (b) wrote on/on and read it straight back; (c) the bounce left it at on/on; (d) restored off/off. Rev 1's reading — the PHY's reality overwriting a probe-time request — was wrong. DPMAC-I4 has no kernel-side observable on this port and stays with `dpmac-typestate` (#7) for the raw `dpni_get_link_state`/`dpmac_get_link_cfg` reads. The regenerated sever-before-unbind teardown handed dpmac.7's driver back: zero deltas at the checkpoint (ADR-0008 §8 holds on the board). Rev 1 (2026-08-29) **passed**, 12/12 + hook 2/2 — DPMAC-I4's two channels could not be separated as designed and the suite still passed (no FAIL line): the netdev came up with pause off on both sides — the PHY negotiated "flow control off" and that reality overwrote the driver's probe-time request — so writing "off" onto "off" observed nothing, and only the restoring write showed the mechanism. `ethtool -a` reports the last request immediately after a write and the firmware's reality after a link event, because the driver caches the request until the next link interrupt. The channels are separable — the rev 2 face inverts the write against the current reading and reads after a bounce. DPMAC-I4 stays open with that sharper reason; the raw `dpmac_get_link_cfg` read stays with `dpmac-typestate` (#7); re-anchored to #10 by dpmac-typestate 1.3 |
| V-DPDMAI-2 | `vdpdmai2.qnt` (reboot-persistence pair) | **passed** 2026-08-29 (rev 1), 1/1 — dpdmai.md unknown 4's persistence half: a bare unplugged dpdmai created in the root is absent after the reboot, the closing recovery diff clean at the 97-object reference. The shutdown-path half stays unanswerable on this BSP — no qdma driver binds a dpdmai (ADR-0008), so `dpaa2_qdma_shutdown`'s wrong-token destroy never runs |
| V-FIT-1 | `probes.json` (fit-check emitter) | **passed** 2026-09-04 (rev 2), 10/10 — the intent layer's read-only fit check (design D12): the shipped `dpaa2ctl dry-run` compiled the reference intent against the live census with zero refusals, and `status` read 6 pending, 0 drift, 0 assert-mismatch — the only divergence is the two intent ports (dpmac.7/9) Absent at the board's DPL-only boot state, pending as create/connect/bind and never drift; 25 plan-only objects reported by family, not error; the three `UnknownCeiling` warnings name exactly the families `mc.global --resources` does not list. The census corroborates ADR-0010 §4 from the MC's own account: all 97 objects unlabelled and every one present in the `generate-dpl` read-back — the whole board is DPL-born. Rev 1 (2026-09-04, FAIL 9/10) was evidentiary, not divergence: a stale pre-intent-schema `dpaa2ctl` on PATH refused the config — the sitting now resolves this checkout's own build and records its hash in the evidence (task 4.1a) Nested-CLI sitting (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51; archive `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz`): **passed** 2026-12-19 (rev 3, regenerated on `intent plan`/`intent status`), 11/11; every step exited 0, judged from the step exit files. |
| V-DPRC-7 | `vdprc7.qnt` (rev 2; rev 1 also had `refusals.sh`) | rev 1 **FAIL, evidentiary** 2026-09-13 (dprc-encapsulation task 5.1, bead dpaa2-controlplane-cd3.10): all 8 trace steps PASS and the hook's lock accepts PASS, but the hook's destroy-with-plugged-resident prediction was inverted by the board — `dprc destroy` of the scratch child holding a plugged owned dpbp exited 0 and cascade-destroyed the container and its resident, with no MC or restool refusal. The verdict stands as recorded; the refusal prediction was wrong, not the board, so the model's conservative destroy fence is extended (an owned resident may be plugged), not contradicted. Also observed: `mcp` 203 → 201 across the sitting with zero dpmcp created or destroyed — a datum for ADR-0011's "listing lags or uncounted reserve" question. **passed** 2026-09-13 (rev 2), 9/9, pre-vs-post census zero deltas (objects and pools): a 9-step trace (no hook) — create dprc.2/dprc.3, a dpbp in each, plug both, unplug dprc.2's, destroy dprc.2 holding its unplugged owned dpbp, then destroy dprc.3 holding its **still-plugged** owned dpbp.1 (the widened owned-plugged evict-on-destroy face, the rev-1 anchor; ADR-0007 §3). Regenerated with `--pool-record`, so it is ADR-0011's per-step pool instrument (`pool-baseline.txt` + `step-<N>-pool.txt`). The instrument answered: `mcp` flat at 201 through every step — the 203 → 201 stands as boot state from the rev-1 window, and the candidates left are the lock accepts, the refused commands, or ADR-0011's reserve/lag reading — while `bp` moved symmetrically to the object, drawn at each dpbp create and returned by both destroys, the cascade destroy of the still-plugged dpbp included. No hook: the lock/unlock accept faces are double-anchored (V-DPRC-3 rev 2, 2/2 + hook 6/6, and this suite's rev-1 hook 3/3). Refusal-shape coverage for this suite's permission matrix is already board-settled and is NOT re-probed here: 0x6 Configuration error (SPAWN absent) — V-DPRC-2-NOSPAWN-1 rev2 (2/2); 0x8 No resources (ALLOC absent) — V-DPRC-2-NOALLOC-1 rev2 (2/2); 0x4 No privilege under lock — V-DPRC-3 rev2 (2/2 + hook 6/6); plugged-move `Error::RestoolGuard` client-guard pre-check and sibling-move 0x4 No privilege — V-DPRC-6 rev1 (4/4 + hook 3/3) |
| V-DPRC-8 | `vdprc8.qnt` + `vfio.sh` (suite hook) | rev 1 **FAIL, evidentiary** 2026-09-13 (dprc-encapsulation task 5.2, bead dpaa2-controlplane-cd3.11): trace 2/2, hook 4 PASS / 1 FAIL — every acceptance face held. Override + bind of the unplugged scratch child accepted (driver symlink to vfio-fsl-mc, iommu group 18), DPRC-I7 censuses unmoved across bind and unbind, unbind restored eligibility (re-bind clean), pre-vs-post snapshots zero deltas. The FAIL is the propagation oracle judged one face early: a dpbp created while the container is bound is accepted by the MC but gets no bus device until the next bind-time container scan — the face-(j) re-bind surfaced it with the override propagated and in the container's iommu group (the sitting's dmesg carries both lines for dpbp.2). The design open question is answered: override propagation to a subsequently-added resident is real and deferred-to-scan; no restool verb triggers that scan while the container stays bound. Baseline amendment carried to task 6.1. Also observed, recorded not judged: the fresh child's bus node was already present at hook time (so neither `dprc sync` nor the bus rescan was discriminated as the surfacing route), and `mcp` stayed flat at 201 through every step (a datum for ADR-0011's open 203->201 question) |
| V-DPRC-9 | `intent-a.toml` + `intent-b.toml` (hand-authored `dpaa2ctl` suite) | **passed** 2026-09-14 (rev 1), 9/9 (dprc-encapsulation task 5.3, bead dpaa2-controlplane-cd3.12): the end-to-end product path on hardware — dry-run headlined the single `[disruptive]` CreateContainer with per-object provenance; the first ensure created dprc.2 labelled `vdprc9`; read-back matched derivation exactly (options 0x47 decoding to the DPRC-I4 default, label, root placement, zero residents); the second ensure and `status` both reported converged with zero actions (level-triggered idempotence through the shipped binary, hash in the evidence). The declared-empty prune leg classified dprc.2 `PruneCandidateFull` with matched `[Label, OptionsMask, Placement]` — the fingerprint judged on the real mask read-back, not an assumed default — and destroyed it through the reconciler's own plan (DPRC-I9 exercised under plans, not hand verbs), the predicted post-state "Destroyed, parent gains 0 residents" borne out; pre-vs-post census identical (`dprc list` and the 97-object root show), dmesg quiet. Scope note: this boot had no pre-existing child container, so the report-only fence (unlabelled DPL-born container untouched) had no live operand — 0 report-only observed; that face stays pinned by the offline bucket tests. Also observed, recorded not judged: `mcp` 203 → 202 across the sitting (the create drew a portal the immediate post-destroy pool read did not show returned) — a datum for ADR-0011's open portal-count question, carried to task 6.1 Nested-CLI sitting (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51; archive `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz`): **passed** 2026-12-19 (rev 2, the nested commands), 9/9; every step exited 0, judged from the step exit files. |
| V-DPRC-10 | `probes.json` (online driver, `drive --probes`) | **passed** 2026-09-14 (rev 2), 17/17 (dprc-encapsulation task 5.4, bead dpaa2-controlplane-cd3.13) — DPRC-I1 pool boundary, the online-MBT discovery debut (dprc-encapsulation design D7). Root's dpcon and dpbp pools are both locally dry at the reference boot (16 dpcons and dpbp.0 all plugged/held; both move contingencies no-ops) while the scratch sibling held two free dpcons and two free dpbps; the scratch root dpni's dpaa2-eth probe was refused by dprc.1's own allocator (`No more resources of type dpcon left`, the -ENXIO shape) and all four sibling objects read back resident and unplugged — the draw refused locally with genuine surplus one hop away, so the boundary is witnessed, not vacuous. Censuses identical, `bp` flat 63; `mcp` 203 → 202 across the sitting from a fresh boot — the second corroboration of the one-portal-per-container-cycle shape (V-DPRC-9 rev 1 saw the same; ADR-0011 datum, task 6.1 with dprc-encapsulation). Rev 1 (15/15 mechanical, same refusal line) was evidentiary only: its surplus was staged dpbp-only while the probe ran dry at dpcon — a plan staging error (triage: implementation, model and board both behaved), corrected at rev 2 with both-family surplus and per-family count/move contingencies |
| V-DPRC-11 | `probes.json` + `intent-a.toml`/`intent-b.toml` (online driver + `dpaa2ctl`) | **passed** 2026-09-14 (rev 1), 12/12 (dprc-encapsulation task 5.4, bead dpaa2-controlplane-cd3.13) — DPRC-I9 teardown liveness under reconciler-generated plans on a POPULATED remainder (V-DPRC-9 pruned an empty container). A foreign restool dpbp landed in the reconciler's own labelled container; the prune dry-run still classified it `PruneCandidateFull` matched `[Label, OptionsMask, Placement]` with predicted post-state "Destroyed, parent gains 0 residents" — correct under the release law: a CreatedIn resident is released with the container, not evicted (ADR-0007 §3). The prune ensure destroyed it in one cascade (`destroyed undeclared child dprc container id=dprc.2`), no explicit empty leg — consistent with V-DPRC-7 rev 1's cascade-destroy finding; child absent in read-back, censuses identical, `bp` flat 63, `mcp` flat 202 |
| V-DPRC-12 | `probes.json` + `intent.toml` (online driver, `drive --probes`) | **passed** 2026-09-14 (rev 1), 17/17 (dprc-encapsulation task 5.4, bead dpaa2-controlplane-cd3.13) — DPRC-I11 restool-reachable lock remainder beyond V-DPRC-3 rev 2. Under `set-locked 1` from the root portal: a dpbp create into the locked child is refused **No privilege (0x4)** — the status the register had no create-under-lock row for, now on record (baseline row carried to task 6.1 with dprc-encapsulation) — and `assign --plugged=1` on the pre-lock dpbp is refused No privilege (0x4) as predicted (`dprc.qnt` `lockStripsCreateTest`/`lockRefusesPlugTest`). The locked fingerprint read back through the shipped `dpaa2ctl dry-run --prune` (`PruneCandidateFull` matched `[Label, OptionsMask, Placement]`, commit 0b07112's real mask read-back) — reads survive the lock, and noteworthy: lock state is no part of the prune fingerprint, so a locked candidate still plans its destroy. `set-locked 0` restored both classes (create and plug succeeded, `unlockRestoresTest`); censuses clean; `mcp` 203 → 202 across this sitting's create/destroy cycle (the known one-portal ADR-0011 datum, recorded not judged; it then stayed flat at 202 through V-DPRC-11 and V-DPRC-10). The child-portal unlock face stayed #10-deferred, never probed (session-log grep clean) |
| V-DPRC-13 | `V-DPRC-13.sh` (hand-authored) | **passed** 2026-09-15 (rev 1) (dprc-hardening task 2.1, bead dpaa2-controlplane-am0.2) — OI-3 / PASS3-F13-OQ, the prune-scan dpmcp-budget question. All five `mcp` censuses read **203**: baseline, after each of the three trivial read-only `restool dprc show` spawns, and post-settle — flat everywhere, including across the census spawns themselves (the stronger no-leak reading), dmesg quiet (start marker only). Verdict: **no per-boot budget draw** — a serial restool spawn returns its portal, so the observation seam's 1+2N spawns per `ensure` (review synthesis M12/OI-3) are latency, not resource exhaustion; the tile-#5 seam bead's leak contingency did not fire. Consistent with the recorded knowledge: `docs/baseline/dprc.md`'s opener-draw fact is scoped to *concurrent* openers, and V-DPDBG-2 already saw `mcp` flat 203 → 203 on a boot with no container cycle. The sitting created and destroyed nothing (no scratch child, no lock), so the ADR-0011 one-portal-per-container-cycle confound (mcp 203 → 202) had no trigger. Evidence in the operator archive (results dir `V-DPRC-13-rev1`, gitignored; board git-rev 959c634, MC 10.39.0, kernel 6.6.52). OI-1 (the duplicate-id-under-lock ordering, PASS2-F5) rode this task but was adjudicated **off-board**: a duplicate id is not constructible through restool — no create verb pins an object id and ids mint lowest-free in one global namespace per family (ADR-0010), so the MC's duplicate check is never reached — resolved by quint directed evidence plus a note on ADR-0002 (2026-09-15) rather than a sitting |
| V-DPNI-5 | `vdpni5.qnt` + `readback.sh` (suite hook) | **passed** 2026-09-19 (rev 1), 2/2 + hook 7 PASS / 3 RECORD (dpni-typestate task 5.2, bead dpaa2-controlplane-guu.8) — the PMD option profile at full granularity: the requested mask read back **bit-exact at 0x800003d0**, the undefined raw 0x80000000 bit included — an undefined bit *persists*, and restool's `dpni info` prints "Unrecognized options found..." for it, a label for the unnameable bit, not an error. `num_cgs=24` honored under CUSTOM_CG, 16 queues / 16 tx TCs, vlan/qos/fs entries as requested. RECORDed: `num_rx_tcs` reads **8** against 16 requested TCs — the never-settable asymmetry board-witnessed (dpni.md #12, DPL route #14); `num_opr` defaults to 8 under HAS_OPR with no request; `mac_entries` 16, corroborating V-READBACK-1's bare-dpni finding |
| V-DPNI-6 | `vdpni6.qnt` + `readback.sh` (suite hook) | **passed** 2026-09-19 (rev 1), 2/2 + hook (dpni-typestate task 5.2, bead dpaa2-controlplane-guu.8) — the kernel option profile: mask 0x10 (HAS_KEY_MASKING only), 1 queue / 1 tx TC / 1 rx TC as requested, `num_cgs` 1 bare. The second of the two production profiles round-trips exactly (dpni-typestate design D3) |
| V-DPNI-7 | `vdpni7.qnt` + `readback.sh` (suite hook) | rev 1 (online `drive --trace`) **vacuous for the probe** 2026-09-19: both trace steps passed, but suite hooks are batch-only — the driver never ran `readback.sh`, so unknown #6's observation half went unasked, and `drive --trace` has no teardown phase, leaving the scratch standing (bead dpaa2-controlplane-4nx; operator cascade-destroy reclaimed it, V-DPRC-7's cascade shape re-confirmed in passing). **passed** 2026-09-19 (rev 2, batch), 2/2 + hook — dpni.md unknown #6 answered: requested 0xd (TX_FRM_RELEASE, HAS_POLICING, SHARED_CONGESTION) reads back **0x5** — the MC silently **clears SHARED_CONGESTION (0x8)** on a bare create; restool passed the named flag (dpni_commands.c option map, exit 0, stderr empty), so the clearing is the MC's. TX_FRM_RELEASE and HAS_POLICING persist. Model amended: cleared-flags observation law (dpni-typestate task 5.2) |
| V-DPNI-8 | `vdpni8.qnt` + `sizing.sh` (suite hook) | rev 1 (online) **vacuous** as V-DPNI-7's. **passed** 2026-09-19 (rev 2, batch), 1/1 + hook walks — dpni.md unknown #3's semantics: without CUSTOM_CG, `num_cgs` is **silently forced to 1** at every requested value 1/8/24/64/128 — no refusal anywhere, even at restool's ceiling — while V-DPNI-5 shows 24 honored under CUSTOM_CG: the flag gates the field. `num_opr` reads 0/label-absent without HAS_OPR at 1/16/128 — HAS_OPR gates it (V-DPNI-5: default 8 under the flag). `dist_key_size` absent from `dpni info` at 1/24/56 — DPNI-I12's write-only law board-confirmed. Model amended: sizing-coupling observation law |
| V-DPNI-9 | `vdpni9.qnt` + `replication.sh` (suite hook) | rev 1 (online) **vacuous** as V-DPNI-7's. **passed** 2026-09-19 (rev 2, batch), 1/1 + hook — dpni.md unknown #8 answered: raw 0x4000 (the manual's HAS_REPLICATION) is **accepted and cleared** — create rc 0, object present, mask reads back **0** — not refused. Contrast V-DPNI-5's persisting 0x80000000: the MC clears per-bit, not by any raw-bits rule; 0x4000 joins SHARED_CONGESTION in the cleared set (model's cleared-flags law). Sitting-wide: `mcp` 203 → 200 across the sitting, three online-session container cycles standing until reboot — the third corroboration of ADR-0011's one-portal-per-container-cycle shape; the closing snapshot's only delta against the opener (board otherwise clean) |
| V-DPNI-10 | `vdpni10.qnt` + `mac.sh` (suite hook) | **passed** 2026-09-19 (rev 1), 2/2 + hook (dpni-typestate task 5.2, bead dpaa2-controlplane-guu.8) — the primary-MAC mutation, the one runtime setter restool drives (design D1): the bare create's primary MAC reads all-zeros; the update to the suite's locally-administered test address reads back exact. MAC-only drift is board-mutable in place, corroborating the reconciler's mutate-vs-recreate split (task 2.2) |
| V-POOL-5 | `vpool5.qnt` + `ceiling.sh` (suite hook) | **passed** 2026-09-22 (rev 1), trace 1/1 (VERDICTS.json) — DPBP-I7 at ROOT scope held exactly: the census predicted refusal after 62 root dpbp creates, the refusal landed at 62 with No resources, and every unit returned (`bp` free 62→62 after the spaced destroys). Two records ride the pass. (1) DPBP-I5 is void this run: a `field` helper arity bug (leading `dpbp` arg opened as a file — fixed in this change) parsed empty ids, so the logged `bpid-equals-id=yes` is empty-vs-empty, spurious; the raw `ceiling-dpbp-info.txt` capture survives for offline judgment, rev 2 re-reads it. (2) The ADR-0008 §4 destroy-rescan race fired mid-sweep despite the §6 1s spacing: dmesg carries the §7 signature (`dpni.0 eth0: Link is Down` at 1317.3s, boot dpcon.0 re-added to its iommu group 0.6s later) and the management interface dropped (operator observed the outage), yet `residents post` PASSed — the remove/re-add arm healed the driver links before the hook read them, so the arrival-time residents guard missed a transient casualty and dmesg is the only evidence. ~62 spaced root destroys is an order of magnitude past the five-destroy re-sitting that validated §6's spacing, and the hook-side root destroys conflict with §7's placement rule — carried as a 4.2 finding. **passed** 2026-09-22 (rev 2): record (1) settled — the fixed `field` helper read the ids for real and DPBP-I5 held (dpbp id=1 equals buffer pool id 1); DPBP-I7 re-held at 62; and the §4 race of record (2) fired AGAIN under the same §6 spacing and SELF-HEALED (dmesg: `dpni.0` link Down at 4376.5s, boot dpcon.0 re-added +0.6s, link back Up +37s) — a twice-observed transient, the arrival-time residents guard passing both times |
| V-POOL-7 | `vpool7.qnt` + `drain.sh` (suite hook) | **passed** 2026-09-22 (rev 1), 9/9 trace + hook clean (VERDICTS.json) — the full draw→return→redraw cycle at ROOT scope (DPBP-I2/I3's board face): dpni.1 kernel-bound (eth1, `fsl_dpaa2_eth`) with companions dpmcp.53/dpbp.1/dpcon.16 drawn by `fsl_mc_allocator`; the sysfs unbind released them (netdev gone); the re-bind re-drew the freed companions (eth1 back). Observing, not driving (pool-objects design D3) |
| V-DPIO-1 | `vdpio1.qnt` + `seats.sh` (suite hook) | **passed** 2026-09-22 (rev 1), 1/1 trace + hook (VERDICTS.json), residents pre/post PASS — the dpio seat/priority surface (DPIO-I3) at ROOT scope: boot dpio.0/dpio.15 read DPIO_LOCAL_CHANNEL with 0x8 priorities, and the scratch runtime dpio.16 reads DPIO_NO_CHANNEL with 8 priorities mode-independently (the V-READBACK-1 settled half). DPIO-I3's kernel half is formally recorded UNREACHABLE at root — the runtime dpio holds no `fsl_mc_dpio` seat (boot seats full, ADR-0008), so the DPL-child escape (bead dpaa2-controlplane-960.13) is the named route for the 4.4 gate, deliberately not taken here (the loud-not-silent rule) |
| V-POOL-6 | `intent-a.toml` + `intent-b.toml` (hand-authored `dpaa2ctl` suite) | **FAILED, harness-side; the model did not diverge** 2026-09-22 (rev 1 + rev 2) — both runs exit-for-exit identical across a reboot (deterministic). Every ensure leg (steps 3/5/8) refused: `Dpmcp requirement 19 is below the drawn count 52` — the root holds ~52 plugged DPL-born dpmcp (boot pool + kernel companions) and the Rust census (`census_of`) folded all plugged rows into the guard's drawn count, while the model's `drawnManaged` counts managed only. The refusal preempted the grow, so the foreign dpbp (dpbp.1) was never pruned (step 9's FAIL is downstream). The bead's open census-netting judgment is answered: the sizing census must net DPL-born out. (CORRECTED 2026-09-24: the prune path did NOT discriminate — both rev 1 and rev 3 step-7 captures read `prune (0 candidate(s))` with the out-of-band dpbp standing; an empty-label create judges DPL-born in the membership judge and escapes prune, one of the two disagreeing label judges pool-objects design D10 reconciles.) Rust-twin fix in the paired change; model and frozen traces unchanged. Steps 0/1/2/7 passed (the dry-runs headline the root pool convergence block; the hitless ensure refuses the Disruptive grow as designed). Rev 3 (fixed census binary, 2026-09-22) **half-advanced**: the dpmcp netting refusal is gone (the DPL-born census netting held on board), step 3 then died on the shim's `disconnect --endpoint1=` flag (the baseline speaks `--endpoint=`; fixed with bead 960.18, commit f06fbb3), and steps 5/8 refused `requirement 19 below drawn 20` — the port chain's own companion dpmcp.72 (label `kern0`) counted into the pool census, the double-feed that decided single provider (pool-objects design D9, beads dpaa2-controlplane-960.17–.20); **rev 4 pending on the single-provider + custody-law binary** (pool-objects tasks 3.9–3.14: the 2026-09-24 audit found the shrink and prune legs as written assert laws the shipped census cannot execute — plugged counts as drawn, so the intent-a→b shrink would refuse, and the empty-label foreign escapes prune; the suite walk is revised at task 3.14). **Rev 7 (2026-09-27, ADR-0020 single-provider binary) PASS end-to-end**: hitless refusal, grow exact, idempotent re-runs; labelled stray dpbp pruned while the bare empty-label foreign survives (one-label law); the intent-a→b narrow renders the three per-family `reboot-required:`/`residue:` lines with destroy=0 and managed counts intact (ADR-0020 decisions 1–2); the trap teardown prunes the kernel dpni (disconnect→unbind→destroy) and reports trio+dpio residue at required 0. dmesg: one benign `dpmac.4` attach line, no Oops. Nested-CLI sitting (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51; archive `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz`): **passed** 2026-12-19 (rev 8, the nested commands, after `stage-admission.sh`), 23/23. |
| V-MVP-1 | `intent.toml` + `intent-highwater.toml` (hand-authored `dpaa2ctl` suite, runs LAST, reboot after) | **PASS 2026-09-27 (rev 5)** — the roadmap #6 MVP witnessed end to end on the ADR-0020 binary: one intent converges both regimes (kernel dpni.1 carrier=1/link=1 at 0 s, 10G on dpmac.7; child dprc.2 vfio-fsl-mc bound, 12/6/2/1 population), idempotence (dry-run plans zero, second ensure converged), labelled-stray prune + bare-foreign exemption (one-label law), the highwater grow→narrow leg renders the dpcon 34>32 reboot-required residue with destroy=0 (ADR-0020), and the empty-intent teardown removes dpni.1+dprc.2, keeps dpni.0/dpmac.17 plugged, and reports trio+dpio residue at required 0. Prior revs: 1 (2026-09-25) fatal on the un-pinned kernel-block projection (churn, kernel Oops+UAF; D12 loop-breaker + ADR-0008 §9); 2 refused cleanly naming the MC default-fill fields; 3 first converge of both regimes (two suite-side step-4 bugs); 4 (2026-09-26) first complete run, zero kernel events, three findings → beads 960.31–.34. Rev 5 kernel note: finding 49 fired ONCE at the single ordered teardown (no churn) — phylink_resolve → dpaa2_mac_link_up → mc_send_command Oops, kworker died, board serving; recorded in docs/upstream/phylink-dpni-churn-crash.md; power-cycle applied. Rev 6 (2026-11-28) burned pre-dispatch: the first run since admission landed, on an unstaged board — the dry-run refused dpbp (draw 2 over headroom 1) and dpcon (draw 32 over headroom 16), every ensure leg exited refused in cascade, nothing converged, and the trap left the MC-global pools equal to the baseline (board clean); it bought the suite its rev-7 precondition gate (step 1 skips with exit 2 on any refused budget). **passed** 2026-11-28 (rev 7), 41/41 + precondition gate clear (VERDICTS.json; mc-portal-backend task 8.2/7.4 acceptance head, bead dpaa2-controlplane-lah.28/lah.30) — the first run of the suite on the FULL-PORTAL engine, every MC verb riding the ioctl portal: same end-to-end shape as rev 5 (both regimes converged — kernel dpni.1/eth0 on dpmac.7 carrier=1/link=1 at 0 s, child dprc.2 vfio-fsl-mc bound at 12/6/2/1; idempotence 0-planned; labelled-stray prune with the stray id tracked dynamically (dpbp.6) beside the bare survivor dpbp.7 and the staged bare spares; highwater dpcon 34>32 reboot-required render with destroy=0 and the typed residue at ensure; teardown removes dpni.1+dprc.2 and reports the 18 dpmcp / 2 dpbp / 34 dpcon + 16 dpio seat residue at required 0). Admission (landed after rev 5) required pre-staged headroom: the archived stage-admission leg (`results/stage-admission-vmvp1-rev7`) created bare root spares dpbp 1->2 and dpcon 16->32, prune-exempt under the one-label law. dmesg carried only the known mild finding-34 signature — one lone phy_power_on-before-phy_init notice at the converge bind and the attach pair at ordered teardown (phy_power_on-before-phy_init + dpmac.7 attach error), no Oops, no kworker death; finding 49 did not fire. Offline replay note: the step-9 dpbp.0 RECORD and the step-10 child-gone grep match space-delimited ids against tab-delimited `dprc show` rows, so the former reads "not seen" and the latter cannot fail; a tab-tolerant re-derivation confirms dpbp.0 present and dprc.2/dpni.1 absent after teardown. Nested-CLI sitting (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51; archive `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz`): **passed** 2026-12-19 (rev 8, the nested commands, after `stage-admission.sh`), 41/41. |
| V-DPMAC-3 | `intent-a.toml` (hand-authored `dpaa2ctl` suite, runs LAST, reboot after) | **passed** 2026-10-02 (rev 1), 8/8 (authored dpmac-typestate task 5.1, bead dpaa2-controlplane-0xu.10; sat task 5.3, bead dpaa2-controlplane-0xu.12) — Suite A, the e2e port-surface typestate path (dpmac-typestate design D7): one `dpaa2ctl ensure` converges the kernel regime on the wired 10G dpmac.7 (KernelOwned) and a cross-container VFIO child on the unwired 25G dpmac.5 (RemoteOwned) in one pass. Read-only hooks between converge and teardown witness arbitration (DPMAC-I6) via `status --detail`, MAC immutability + the inheritance positive face (DPMAC-I2 / DPNI-I3: the dpni primary MAC equals the dpmac burned-in MAC after bind), attribute constancy across the cycle (DPMAC-I3 observe-only face), the 28-row counter read (DPMAC-I7, the row count the only observable of the silent refusal), and the carrier (dpmac-typestate design D6 sysfs route, restool dpni link line as oracle); a CONFIG_FSL_DPAA2_MAC_NETDEVS pre-flight degrades the carrier route loudly, never fatally. Teardown runs the typed sever-then-unbind path (ADR-0008 §8): disconnect while bound, then unbind, then destroy — dpmac.7 reads back standalone-bound with no driverless interval (the spec scenario "Suite A witnesses the typed teardown"). The RemoteOwned leg reads the dpmac.5 arrangement across the container boundary as RECORDED findings, not PASS/FAIL (dpmac-typestate task 4.1: RemoteOwned is not derivable from root-scoped observation; carrier expected NoObservable, arbitration as observed). Hooks observe, they never gate convergence (the engine proof is `crates/dpaa2-cli/tests/flat/port_detail.rs`). Banked verdicts V-LINK-2, V-LINK-4 and V-DPMAC-1 are cited, never re-run. Operand derivation pinned offline by `crates/dpaa2-verify/tests/vdpmac3_intents.rs`. dpmac.7 is a flagged production-peer port (ADR-0003 §4) and V-MVP-1 rev 5 finding-49 (one phylink link-up Oops at ordered teardown) is a known hazard — the sitting carries its power-cycle contingency; run LAST and REBOOT after, dpio seats are grow-only (ADR-0003 §7). Rev 1 run facts: one ensure converged both regimes hitless (kernel dpni.1/eth0 on dpmac.7, carrier=1/link=1 at 0 s; child dprc.2 at 12/6/2/1), every hook conformed — arbitration KernelOwned, MAC Inherited and equal on both sides, attribute diff empty across the cycle, 28 counter rows on both reads, netdev pre-flight found eth0; the RemoteOwned leg recorded dpmac.5 standalone-bound across the boundary; the typed sever-then-unbind teardown left dpmac.7 standalone-bound and the ADR-0020 grow-only residue loudly declared (18 dpmcp / 2 dpbp / 32 dpcon + 16 dpio seats, reboot-required; the mcp/swpch pool-counter deltas are its ADR-0011/ADR-0020 shadow), and the closing reboot restored the DPL baseline (operator-verified standalone bind, clean dmesg). Kernel events in the teardown window: the finding-34/49 attach-error signature fired once (phy_power_on-before-phy_init + dpmac.7 attach error), then 0.7 s later a NEW milder signature — WARNING at kernel/time/timer.c:1738 in __run_timers (LIST_POISON2 timer reached the expiry path, idle CPU softirq), no Oops, no taint trace, no kworker death, board kept serving — recorded as finding 52 and as the second signature in docs/upstream/phylink-dpni-churn-crash.md Nested-CLI sitting (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51; archive `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz`): rev 2 (the nested commands) FAILED 2026-12-19, 8/17: the step-2 apply was refused at admission with E0200 (dpbp 1 free vs 2 drawn, dpcon 16 free vs 32 drawn) because the board was not staged. **passed** 2026-12-19 (rev 3, rev 2's script after `stage-admission.sh`), 18/18. Kill-class tags: rev 2 staging. |
| V-DPMAC-2 | `probes.json` (online driver, `drive --probes`) | **passed** 2026-10-02 (rev 1), 8/8 (authored dpmac-typestate task 5.2, bead dpaa2-controlplane-0xu.11; sat task 5.3, bead dpaa2-controlplane-0xu.12) — Suite B, the phantom create (dpmac-typestate design D7): `dpmac create --mac-id=11` with no DPC `mac@11` port entry, answering baseline unknown #1 (dpmac.md unknown 1: does MC reject a create for a mac-id the DPC never declared?). mac-id 11 sits in the gap above this board's contiguous DPC-declared block mac@3..mac@10 plus mac@17 (reference-environment.md DPC/DPL snapshot; ADR-0003 §4 matrix) — a DPC-absent id, not an out-of-silicon one. Scratch-child containment is the point: the phantom is created in a labelled scratch child under dprc.1 (the V-DPRC-10/12 create+label idiom), so DPRC-I6 keeps it off the fsl-mc bus, no kernel driver probes it, and the standalone dpmac driver's NULL-deref hazard (dpmac.md silent-failure notes) is structurally unreachable. BOTH outcomes are findings — REFUSAL settles baseline unknown #1 as DPC-gated (capture the MC status verbatim); ACCEPTANCE yields the portless phantom's attribute read-back (DPMAC-I3 surface, discovery not PASS/FAIL), then an in-child destroy. The 28-row counter vocabulary is banked by V-DPMAC-1 (DPMAC-I7), cited and never re-run — the read-back is `info`, not a counter study. The suite is self-cleaning: its own teardown destroys the scratch child and the closing root census reads zero deltas. The ROOT-CONTAINER FACE (would the kernel bind a phantom created in dprc.1?) is RECORDED DELIBERATELY UNTAKEN, loud not silent (carried in the closing-census expect text): a root-container dpmac is bus-visible and would let the standalone driver's NULL-deref hazard fire, so it is out of this change's envelope; no step creates the phantom in dprc.1. Class lifecycle, touches no wired port, never asserts link-up; runs LATE in the sitting with its own census. Rev 1 answer: the phantom create was REFUSED — `Invalid state (status 0xc)`, captured verbatim — settling baseline unknown #1 as DPC-gated (the MC rejects a dpmac create for a mac-id the DPC never declared); the contingency read-back/destroy legs skipped as designed, the scratch child tore down, the closing root census read zero deltas, and the root face stays recorded untaken |
| V-DPSECI-3 | `intent-a.toml` (hand-authored `dpaa2ctl` suite, runs LAST, reboot after) | **passed** 2026-10-03 (rev 2), 8/8 (authored dpseci-typestate task 5.1, bead dpaa2-controlplane-lbk.9; sat dpseci-typestate task 5.2, bead dpaa2-controlplane-lbk.10) — Suite A, the e2e crypto-surface path (dpseci-typestate design D6): one `dpaa2ctl ensure` over a scratch `userspace-poll` tenant's single `[[crypto]]` block (flows 2, a portless crypto-only tenant, ADR-0015 decision 4) converges a child DPRC holding one dpseci, VFIO-bound (RemoteOwned). Read-only hooks between converge and teardown witness V-DPSECI-2 rev 1, the dual-transport read-back of the scratch dpseci: restool `dpseci info` shows queues = flows (2) and all-2 priorities (the restool transport), AND the raw GET_ATTR face via `dpaa2ctl status --detail` shows the options mask carries HAS_CG plus the GET_API_VERSION column — the observable restool discards at print (DPSECI-I3; dpseci-typestate design D5). An Unobservable portal on an unprivileged path is a RECORDED shape, never drift (dpseci-typestate design D5/D9). The VFIO RemoteOwned leg reads the scratch dpseci across the container boundary as RECORDED findings, not PASS/FAIL (the V-DPMAC-3 precedent): off the root fsl-mc bus (DPRC-I6), VFIO-side, so staying unbound on the kernel side is the EXPECTED shape because the boot dpseci owns the crypto algorithm namespace (V-LIFE-DPSECI-1 rev 2). Read-only boot-object hooks ride the same script, each RECORDED, never gating (the engine proof is `crates/dpaa2-cli/tests/flat/dpseci_detail.rs`): GET_API_VERSION on a dpseci (docs/baseline/dpseci.md unknown #2, expected 5.4), GET_ATTR on the boot/kernel dpseci (unknown #3: does it carry HAS_CG), and the boot dpseci driver-link read (sysfs). SAFETY (ADR-0003 §4; dpseci-typestate design D6): every mutation is scoped to the scratch tenant, the production VPP child container is NEVER touched, and the boot/kernel dpseci is READ, NEVER unbound — an unbind would risk kernel crypto. Teardown runs the typed reverse path (ADR-0008): an empty intent derives zero, `ensure --prune` destroys the scratch dpseci and prunes its child DPRC (the dpseci-typestate design D9 signature-multiset census delta), closing clean — the e2e verdict V-DPSECI-3 rev 1. Banked verdicts V-LIFE-DPSECI-1 rev 2 and V-DPSECI-1 rev 1 are cited, never re-run. Operand derivation pinned offline by `crates/dpaa2-verify/tests/vdpseci3_intents.rs`. Runs LAST and REBOOT after — dpio seats are grow-only (ADR-0003 §7). Rev 1 (2026-10-03, binary at 63b5f2d) ran clean end-to-end — one ensure converged dprc.2 (label scratch) holding exactly dpseci.1 + dpbp.1/.2 + dpmcp.54 + dpio.16/.17, all scratch-labeled and VFIO-bound (iommu group 18); restool read the scratch dpseci back at queues=2, priorities=2,2; idempotence held (0 planned transitions, the second ensure a no-op); the typed teardown destroyed dprc.2 and the closing census read dprc.1 alone, dmesg only VFIO binds — but the scratch dpseci's portal face typed no-observable (`open /dev/dprc.2 ENOENT`): the shim had routed the GET_ATTR over the VFIO child's own container node, which a VFIO-bound child never exposes, while restool read the same object via the root portal the same sitting. Triaged implementation-first and fixed at 1ba7038 (the observe read rides the shim's root node, dpseci-typestate bead lbk.14). Rev 2 (2026-10-03, binary at 1ba7038) is the full PASS, 8/8: the scratch dpseci's portal face now reads through the root portal as `options=[HasCg] version=5.4` — V-DPSECI-2 rev 1 witnessed (dual transport: restool queues/priorities + portal options/version), V-DPSECI-3 rev 2 the e2e verdict; everything else identical to rev 1 (fresh-boot baseline dprc.1, same population, idempotent, census clean, dmesg quiet). Boot-object hooks banked both revs consistent: boot dpseci = dpseci.0 under driver dpaa2_caam, GET_API_VERSION = 5.4 (docs/baseline/dpseci.md unknown #2 confirmed), GET_ATTR on the boot dpseci options=[] (unknown #3 answered: the kernel dpseci does NOT carry HAS_CG), dpseci.0 reads 16/16 queues all-1 priorities (baseline amendments are dpseci-typestate task 6.1, not this sitting); the scratch dpseci staying kernel-unbound is the V-LIFE-DPSECI-1 rev 2 expected shape, cited not re-run. Non-gating UnknownCeiling {Dprc, Dpio, Dpseci} warnings on the ensure legs and the grow-only dpio seat residue (16 observed, 0 required, reboot-required per run-LAST discipline) recorded, never gating **Cannot run under the nested commands** (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51): its operand's dpseci create is refused by the tool before any verb, E0139 construct-not-buildable, because dpseci provisioning is not built yet. The suite stays a record of the revisions above and is not in the nested-CLI sitting; the boot dpseci's read moves to V-SHOW-1 |
| V-TRAF-1 | `vtraf1.qnt` (faces 1–6) + `vtraf1.hook.sh` (witness + smoke + refusal hook) | rev 1 **FAIL, evidentiary** 2026-10-05 (cross-dprc-links task 7.2, bead dpaa2-controlplane-kux.26), 32/34 — the 24 restool-surface steps of faces 1–3/5/6 all conform (connect/disconnect laws, destroy-mirror, banked V-DPCI-1 child-connect refusal replayed No privilege 0x4 on cue). The two FAILs are face 4's KernelBind of dpni_400 (driver_bound false twice): kernel auto-probe of bus-visible dpnis is a resource consumer the model does not represent — face 2's plugged dpni_200 stole the 1/1/1 census via the deferred-probe queue ("No more resources of type dpcon left" x7). Frame witness vacuous (no netdevs, all counters 0->0). Refusal probes inconclusive — fixtures unasserted, MC id recycling invalidated the double-connect (dpni.9 reused). Sitting residue: suite objects fully reclaimed, but a teardown-era rescan/destroy race evicted standing dpni.0 from the bus (dprc_get_obj -119, 1/111 not retrieved; its re-probe starved on the emptied dpbp pool; MFL reset 10240->1536) — recovered by reboot; mcp 203->199, the ADR-0011 portal leak (3 container cycles + 1 created dpmcp). Rev 2 regenerated: face 2 unplugs its dpni, hook provisions and sequences the witness binds, refusal fixtures asserted. Rev 2 **FAIL, evidentiary** 2026-10-05, 33/35 + hook 18/19 — the frame witness read EXACT +8 on all four counters and the 3x1000 saturation smoke ran clean (cross-dprc-links design D10's wire law holds on the board); both rev-1 fixes worked (the face-2 unplug killed the census competitor, the hook's sequenced two-set provisioning fed dpni_600/601 one-to-one), and the trace teardown ran 36 attributable commands with zero errors. The two FAILs share one root cause: bind/unbind are asynchronous — the sysfs bind path returns on probe ATTEMPT, a deferred probe re-fires only on bus events, and an unbind's allocatables return to the pool seconds later, so face 4's immediate re-bind read false and dpni_500 auto-bound on the returned census, which restool then refused to destroy ("unbind it first", exit 240 — a restool-side guard, not MC). LINK-I1 falsified with the fixture asserted (destroy of still-connected dpni.12 ACCEPTED); DPRC-I5 SKIPped soundly. Standing dpni.0 was evicted in the refusal window BOTH revs (board-wide link flap in rev 2), so the probe is quarantined from rev 3 as the discriminating experiment. Hook residue: net_cleanup lacked the unbind→unplug→destroy ladder, six allocatables left standing (cleared by reboot). Rev 3 regenerated: KernelBind settles bounded-eventually (poll, drivers_probe kick for the admin-unbound case, dprc sync kick for deferred probes, poll), net_cleanup gets the proven ladder, refusal probes banked. rev 3 **passed** 2026-10-05, 35/35 — bind_settle carried both face-4 KernelBind steps (the drivers_probe kick is what re-attaches an admin-unbound device; dprc sync re-fires only deferred probes), the witness repeated exact +8 and the smoke stayed clean, the trace teardown ran fully attributed with one benign 0x6 (unconditional unplug of the already-destroyed dpni_500), and with the LINK-I1 probe quarantined — the quarantine justified by F4 alone (LINK-I1 falsified: the MC accepts destroy of a connected dpni↔dpni end) — the standing management dpni survived THIS run, but rev 3's survival is the probabilistic face of the ADR-0008 §10 removal-burst rescan race, NOT proof the destroy-of-connected-end probe was the trigger: rev 3's refused-cleanup removals happened to thin the burst. Residue: the six hook allocatables (ladder lacked the allocator sysfs-unbind rung restool demands even for --plugged=0; rung added for future runs), plus the standing ADR-0011 mcp leak; cleared by reboot. rev 4 **passed** 2026-10-05, 35/35 — the ladder's added sysfs-unbind rung reclaimed all six hook allocatables (zero object residue; the closing diff carried only the evicted dpni.0 cluster and the ADR-0011 mcp leak). rev 4 ran NO LINK-I1 refusal probe yet still lost standing dpni.0 to the §10 race (`dprc_get_obj(i=94)`/`(i=115) failed: -119`, `2 out of 116 devices could not be retrieved`, then dpni.0 `Link is Down`, driver fsl_dpaa2_eth -> (none), MFL 10240->1536) — the kill without any probe refutes rev 3's destroy-of-connected-end attribution and confirms the eviction is the probabilistic, not-probe-dependent removal-burst race; pacing stays declined (suite near retirement, operators recover by reboot). The VERDICTS.json index key `run` is the operator-ingest label (the results-dir stem, `--label`'s default), not a hand-maintained rev key — latest-rev-only storage is the convention (V-DPSECI-3 stores only its rev 2) |
| V-LINK-6 | `probes.json` | **passed** 2026-10-05 (rev 1), 9/9 — the edge-fate probe V-TRAF-1 quarantined (`cross-dprc-links` task 7.5, LINK-I1): the MC ACCEPTS `dpni destroy` of a still-connected dpni↔dpni root end and auto-removes the edge atomically with the endpoint. The survivor reads back `endpoint: No object associated`, `endpoint state: -1`, link down — the edge gone with zero residue and clean dmesg, so no edge outlives its endpoints (LINK-I1's state face hardware-anchored; the old guard claim that the MC refuses such a destroy is the only thing falsified). Both ends stood bare in the root off the fsl-mc bus (no kernel driver on either end), so the destroy ran clear of the removal-burst rescan race that quarantined the probe under V-TRAF-1. Parser datum: `endpoint state: -1` = no-endpoint, distinct from `0` = down-but-connected. The model weakening lands at `cross-dprc-links` task 7.5 (`destroyConnectedEndRemovesEdgeTest` replaces the retired `destroyConnectedEndRefusedTest` refusal face) |
| V-DPSW-2 | `probes.json` (online driver, `drive --probes`) + `corpus/` | **passed** 2026-10-18 (rev 2), 11/11 — the group-7 discovery sitting (dpsw-typestate task 7.1, bead dpaa2-controlplane-dbf.18), inside the ADR-0003 envelope (class lifecycle, names no dpmac, nothing in total-deny). Answers: (1) DPSW-I3/I9 — a bindable dpsw + dpmcp WITHOUT a dpbp defers silently (three kernel `No more resources of type dpbp` lines, the MC object fully usable meanwhile), and the bind completes once the dpbp lands — but only via the explicit `drivers_probe` kick: the automatic retry on the companion's bus-add failed −12 on both runs, so defer-not-fail holds while auto-rebind does not; (2) DPSW-I4 — `dpsw info` reads back byte-identical pre/post bind, so the bind-time reset leaves the create-visible attribute surface untouched; the VLAN-1/FDB-0 table state that "total" governs stays restool-unreachable (five-verb reach limit), so the model facet stays ResetTotal with that measured bound; (3) DPSW-I5 — the bound switch's runtime dpbp reads bpid 2 against object id 1: bpid ≠ id, the V-READBACK-1 bpid==id coincidence is bounded to non-law; (4) FDB budget (dpsw.md unknown 6) — the MC accepts the tight split verbatim at create, and the kernel BOUND the split-violating shape (max_fdb_entries 2 over 4 ifs): the per-port split is driver convention, enforced by neither MC nor probe, so the control plane's typed overflow refusal is its own law, not hardware's mirror. Rev 1 (same day) answered identically but its teardown left all four allocator-bound companions plugged: the unplug refusals (the V-LIFE-DPIO-1 law) were swallowed by the step's unconditional success guards and the census closed at +4; rev 2 unbinds before unplugging, judges every refusal, verifies no survivor label, and machine-diffs the closing census against the step-0 banked reference — byte-identical at the 97-object baseline. Reproduced on both runs and recorded for the 8.1 doc pass: an eth0 carrier flap plus paired qbman `no response` lines bracket the second switch's probe window, and teardown rescans re-add boot dpmcps with transient `dprc_get_obj` −119s — all without census casualties. The capture tap banked the full 11-step corpus (`corpus/`, parse-covered offline) as #10's encode fixtures |
| V-ADMIT-1 | `intent-over.toml` + `V-ADMIT-1.sh` (hand-authored `dpaa2ctl` suite, read-only — rides any sitting) | **passed** 2026-10-25 rev 1, 6/6 (resource-aware-orchestration task 6.1, bead dpaa2-controlplane-m7a.6) — the live admission-refusal witness: an over-budget intent (one kernel port on dpmac.4 with a +200 dpcon surplus over the derived base — dpcon because its ceiling is Unknown to compile, so feasibility cannot preempt admission the way a known dpbp ceiling would) is refused before any verb reaches the board — `dry-run` renders the dpcon budget row `[refused]` beside the plan and `ensure` exits refused naming the budget, draw and free headroom, while the pre/post `dprc show dprc.1` and the MC-global pools stay byte-identical and the boot residents hold their reference drivers (ADR-0023 design D5/D7/D8; operand pinned offline by `crates/dpaa2-verify/tests/vadmit1_intents.rs`). The sitting also refused dpbp (draw 2 over free headroom 1): the live board is dpbp-tight, so the port's base draw trips admission on its own — a face the offline fixture (free = ceiling) cannot show, and the live anchor for design D7's advisory that a pool-tight board refuses even a modest intent. Operator guidance: on a converged pool-tight board a port-adding intent refuses until teardown frees headroom — resolve as two runs (design D8) Nested-CLI sitting (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51; archive `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz`): **passed** 2026-12-19 (rev 2, the nested commands), 6/6. |
| V-DPSW-5 | `intent-a.toml` + `intent-flat.toml` + `V-DPSW-5.sh` (hand-authored) + `corpus/` | **passed** (structural) 2026-10-18 rev 6 (dpsw-typestate task 6.2, bead dpaa2-controlplane-dbf.16) — the end-to-end switched-domain witness (the system-integration delta, dpsw-typestate design D9/D10), class traffic-bearing, uplink dpmac.7 only (dpmac.3/dpmac.17/dpni.0 never named): steps 0-7 PASS — converge + interposition (a flat edge-dpni↔dpmac.7 severed through the typed severed-witness path before both ends wire into the switch, no driverless interval) + dpsw kernel bind + idempotence + a typed teardown converged to the pre-suite baseline census, no kernel incident; companions per DPSW-I3, dpsw bindable per DPSW-I1, bind judged settled via the pasted `bind_settle`; operands pinned offline by `crates/dpaa2-verify/tests/vdpsw5_intents.rs`; banked V-DPSW-1 rev 2 and V-DPSW-4 rev 1 cited, never re-run. The capture tap banked the full 9-step corpus (`corpus/`, walk-parse green). rev 7 (2026-10-22) re-proved steps 0-5 and closed finding 54 (child dprc unplugged — driver_override then bind is the working path, operator probe on bead dpaa2-controlplane-dbf.19) but was killed at the burst prompt without its teardown trap. Reachability traffic (the V-TRAF-0 pattern, a counted broadcast burst with the member dpni statistics as oracle) is DEFERRED to the named revisit trigger — change #15 resource-aware-orchestration driver-occupancy ordering guard plus the kernel refresh — so task 7.2's DoD is re-scoped to this structural verdict; finding-49 handover hazard, docs/upstream/phylink-dpni-churn-crash.md Nested-CLI sitting (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51; archive `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz`): rev 8 (the nested commands) NOT PASSED 2026-12-19, 12 PASS / 0 FAIL as run: steps 0-5 (flat converge, plan, switched-domain apply, dpsw.0 bound to fsl_dpaa2_switch, interposition, converged plan, idempotent re-apply) passed; then the kernel failed to probe dpni.2 and dpni.1 (`qbman: wqchan config failed, no response`), warned at `kernel/time/timer.c:1738` with `LIST_POISON2`, and the suite's `drivers_probe` write on dpni.2 hung the board (forced power cycle; docs/upstream/findings.md finding 52, `V-DPSW-5-rev8/dmesg-prevboot.txt`). Kernel-side; no re-run in nested-cli: the checks from the traffic leg and teardown (step 6 onward) move to the object-mutations board pass. Kill-class tags: rev 8 finding. Object-commands sitting (object-mutations task 4.1, bead dpaa2-controlplane-zkxr.78; archive `~/dpaa2-board-evidence/object-mutations-s2-2027-01-01.tar.gz`): rev 9 NOT PASSED 2027-01-01, 6 PASS / 0 FAIL as run. Rev 9's capture filter takes dpaa2ctl as well as restool, since dpaa2ctl sends the MC commands itself on the portal backend; every step is rev 8's. Both capture self-tests proved a CMD/RSP pair, one from each binary, and steps 0-3 passed (census, flat converge, switched-domain plan and apply, dpsw.0 standing in dprc.1); then the step-3b bind wait never returned (`restool dprc sync` blocked) and the operator power-cycled the board. The kernel log shows, 11 s after the suite's start marker and during the step-1 flat convergence, the interface driver's probe of dpni.1 in the kernel-bound child dprc.2 failing (`qbman: CDAN cQID 48 failed: code = 0xff`, then `qbman: wqchan config failed, no response` twice) and an Oops in the deferred-probe worker (`deferred_probe_work_func`, pc `__device_links_no_driver+0x68`, fault address `dead00000000012a`); no later probe ran, so dpsw.0 was never probed (docs/upstream/findings.md finding 52, `V-DPSW-5-rev9/dmesg-hang.txt`). Kill-class tags: rev 9 finding. Rev 9 is the suite's second finding, so the common trigger is attacked offline before any re-sit: in both sittings the Oops follows a failed interface-driver probe of the flat intent's dpni in a kernel-bound child container, and why that probe fails is an open question. |
| V-ROLLBACK-1 | `intent-overcommit.toml` + `V-ROLLBACK-1.sh` (hand-authored `dpaa2ctl` suite, class mutating — its own slot, runs LAST, reboot after) | **passed** 2026-11-28 (rev 11), 8/8 (mc-portal-backend task 8.2; beads dpaa2-controlplane-lah.30 and dpaa2-controlplane-lah.30.1; evidence results/V-ROLLBACK-1-rev11) — the mid-run overcommit witness landed end to end on the ioctl-portal transport. The dry-run admitted with drain room on both ledgers (census dpbp draw 2 headroom 59, mc-global bp headroom 5); inside the DPAA2CTL_TEST_HOLD_BEFORE_CHILD_POPULATION hold the writer drained 3/3 dpbp through 5 benign retried opener collisions, so the child-population dpbp create met the empty pool. The run named the refusal as an overcommit with the honest inferred-status suffix (the portal copies no MC status back; errno 119 re-derives no-resources), unwound the 7-step executed prefix in reverse, and reported the typed grow-only root-pool residue (32 dpcon, 18 dpmcp, 2 dpbp; ADR-0020). The re-run refused at admission in the global-budget voice (`refused: mc-global pool dpbp draw 2 exceeds global free headroom 0`), the drained bp row decoding zero per ADR-0011 decision 1 and dispatching nothing. Teardown reclaimed the writer's scratch child (bp 5, absent while drained, 3 after reclaim); dmesg clean; binary provenance recorded. Revision history: **authored 2026-10-25; rev 3 same day — machinery proven, witness not landed, finding recorded** (plan-rollback tasks 7.1/7.3) — rollback under live kernel probing: one `dpaa2ctl ensure` under the default rollback policy is driven into a mid-run overcommit while a kernel dpni on the unwired dpmac.4 is bound and probing (the DPSW-I9 race class). Admission reads the root pool free counts once at run start (ADR-0023 design D5/D7/D8); a suite-owned background writer waits for the kernel bind, then drains the root dpbp pool to exhaustion into its own scratch child, so the later child-population dpbp create refuses MC status 0x8 and the rollback unwinds the executed prefix — the witness greps the overcommit class line, at least one `unwound:` line, the typed `residue:` line (reachable: a grow-pass dpbp is plugged before the refusal, grow-only per ADR-0020), and the closing `re-apply refuses until headroom returns.`; a re-run then refuses at admission in the dpbp headroom voice while the drain holds (plan-rollback spec "Overcommit is named and bounded"), dispatching nothing; the EXIT-trap teardown cascade-destroys the writer's scratch child and the run's grow-only residue is left for the closing reboot. The decisive drain is a suite writer rather than the asynchronous kernel probe (DPSW-I9 defers-not-fail and races), with the kernel probe kept live as the required concurrency. OPERATOR PREREQUISITE: the reference board is dpbp-tight (V-ADMIT-1: dpbp free headroom 1; root dpcon dry), too tight to pass admission for a dpbp-drawing intent and still leave drain room — the operator must stage admission to admit every drawn budget (dpcon was recorded dry at the reference boot) and the root free dpbp headroom strictly above the gross dpbp draw the dry-run reports before the sitting (step 1 reads the verdict and both numbers and skips as a prerequisite-unmet, exit 2, not a FAIL, if unmet); nothing in the suite frees a dpbp itself (that would touch a resident, ADR-0003 §4). Offline gates green at authoring (quality-floor PASS; `sh -n` and shellcheck clean); operand pinned offline by crates/dpaa2-verify/tests/rollback_preflight.rs; sitting is operator-launched. Revision history: revs 1-2 (2026-10-25) were the suite's own exit-2 precondition skips, with the operator staging dpbp then dpcon headroom between them (dpcon creates need --num-priorities=2, the V-CEIL-1 invocation; a bare dpcon create refuses). Rev 3 (2026-10-25, 5 PASS 3 FAIL) proved the machinery — precondition gate, drain writer (57 dpbp created to hardware refusal), full convergence under drain, teardown reclaimed the scratch child, residents tolerance — but the witness did not land: the writer fires on the kernel-bind signal and could not exhaust ~59 bp units before the child-population creates landed ~5 seconds later, so the run converged with exit 0 and no overcommit fired. The run also exposed the standing finding (ADR-0023 Consequences, ADR-0011 open questions, bead dpaa2-controlplane-0rg): the drain vector is invisible to re-admission because the capacity face reads the per-container census while creates draw the MC-global hardware ledger, so the one-rollback-per-drain bound is unenforced for it. Re-sit (rev 4) is blocked on the in-change resolution — the global bp budget row joining the capacity face — plus tight bp pre-staging so the writer needs only a handful of drains inside the race window [SUPERSEDED: rev4g (2026-10-27) hit V-CONC-1's single-opener law — open() EINVAL before any MC command reached the MC; the dpaa2-mc shim now retries portal-open EINVAL under bead dpaa2-controlplane-f59, so witness reachability stays open on bead dpaa2-controlplane-3qv.] [SETTLED by ADR-0024: the mid-run witness is recorded not reachable on the restool transport and the re-sit requirement is retired to its revisit triggers (the ioctl-portal transport, bead dpaa2-controlplane-275); the machinery verdict stands.] [RE-ARMED 2026-11-28 as rev 5 on the portal transport: ADR-0024 trigger 1 fired (all ten families ride the portal); opener semantics re-derived code-level — the engine reopens per command and retries a collision a bounded number of times, at startup and per frame, and the writer retries the same collision in-suite, so collisions are benign and the writer gets a drain window at every engine command boundary; genuine 0x8 exhaustion alone ends the drain; the sitting rides the 8.2 board session (mc-portal-backend task 8.2, bead dpaa2-controlplane-lah.30).] [KILL-CLASS TAGS (Sitting vacuity rule c): rev 5 staging, rev 6 finding, rev 7 race, rev 8 race, rev 9 finding, rev 10 voice, rev 11 passed, rev 12 passed.] Nested-CLI sitting (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51; archive `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz`): **passed** 2026-12-19 (rev 12, the nested commands), 8/8: the apply exited 4 with E0500 mid-run overcommit, undid 7 steps and named the clean-on-reboot residue; the writer drained 4 dpbp; the re-run refused at admission with E0201. A first attempt of rev 12 refused at step 2 with E0416 before acting: the CLI's own open probe misread a busy root device (the single-opener collision) as not accessible. The probe now classifies and retries a busy device as the MC adapter does, and the passing re-run of the same rev replaced that attempt's results. The suite needs the witness build, `cargo build --release -p dpaa2-cli --features board-witness`, because the default build ignores the hold variable and its drain would race again (R23; ADR-0024). Object-commands sitting (object-mutations tasks 4.1 and 4.1.1, bead dpaa2-controlplane-zkxr.78; archive `~/dpaa2-board-evidence/object-mutations-s2-2027-01-01.tar.gz`): **passed** 2027-01-01 (rev 13 and rev 14), 8/8 each, exit 0. Rev 13 refuses a dpaa2ctl without the board-witness feature before any mutating step; a malformed hold value given to `intent check` is refused with E0006 only by the witness build. Rev 13 passed 8/8 by its own grading, but the sitting driver stopped its slot on the step-3 residents helper's `FAIL residents: dpmac.4 ...` line, which the suite printed and then graded as expected (the run's own dpmac.4). Rev 14 keeps that line out of the printed output, since a sitting driver stops a slot on any FAIL line; the line stays in `residents.txt`, and `crates/dpaa2-cli/tests/suites/rollback.rs` pins offline that step 3 prints no FAIL line for the run's own port. Rev 14 passed 8/8 in the slot's second attempt. Every step is rev 12's. Kill-class tags: rev 13 voice (the driver's stop rule met a line the suite prints on a passing run), the suite's second voice tag after rev 10; its trigger was pinned offline before rev 14 sat. |
| V-DPCON-2 | `V-DPCON-2.sh` (hand-authored, class object-lifecycle-only — rides the V-CEIL-1 scratch-children slot) | **passed** 2026-10-27 rev 1, 1 PASS / 64 creates / 1 VERDICT — the disambiguation is settled: every one of 64 `dpcon create --num-priorities=2` in the scratch child drew exactly one `swpch.2wq` unit (112 → 48), NO `cqch.*` row ever moved, and all 64 units credited back symmetrically on destroy; the create loop reached the suite's cap of 64 (the V-CEIL-1 dpcon object ceiling) without a pool refusal, `swpch.2wq` holding 48 free. So the dpcon global budget row, when it joins the capacity face, is the `swpch.2wq` row at draw 1 per dpcon for the engine's fixed `--num-priorities=2` operand (DPCON-I3: the operand never varies today); `swpch.8wq` and the `cqch.*` rows stay unproven (no 8-queue create was exercised; their consumer is not the dpcon create path). The one mid-sitting snapshot delta (`mcp` 203 → 202) is the scratch child's destroyed-portal leak, the known ADR-0011/DPMCP-I6 class, and the closing post-reboot snapshot read 0 deltas. The sitting was the suite as staged below — the dpcon channel-pool disambiguation witness: the MC-global ledger (`dprc show mc.global --resources`) lists dpcon-adjacent rows whose semantics are unproven — `cqch.*` (e.g. `cqch.ctm0.ins0`, `cqch.ctm0.ins1`) and `swpch.*` (e.g. `swpch.2wq`, `swpch.8wq`) — and this sitting proves which row(s) a `dpcon create` draws from, by how much, and whether `dpcon destroy` credits them back symmetrically, so a dpcon global row can join the capacity face with its own proving observation (plan-rollback design D2; spec scenario "A hardware-side drain is bounded too" admits a family "only with [its] own proving observation"). The script, run as root from the checkout root, snapshots the `cqch.*`/`swpch.*` rows and the root dpcon census, creates a scratch child (the V-CEIL-1 ALLOC-bit idiom), then creates dpcon one at a time with `--num-priorities=2` (a bare `dpcon create` refuses, V-ROLLBACK-1's header) re-reading the global rows after each create as per-create deltas, until the create refuses (capturing the refusal text) or the V-CEIL-1 cap of 64; it then destroys every created dpcon and re-reads the rows (the symmetric credit-back check), and its VERDICT lines name which row(s) moved and the per-create rate. All counts are runtime-derived from the live listing, never hardcoded; the EXIT-trap teardown cascade-destroys the scratch child; nothing in the root is touched (object-lifecycle-only, DPRC-I6). The precondition gate (restool present, the root portal renders the listing, and it names at least one `cqch.` and one `swpch.` row) doubles as the offline witness: on a non-board host the script exits 2 (a prerequisite-unmet skip, not a FAIL) having touched nothing. The `swpch.2wq` row is joined to the capacity face under the ADR-0023 Consequences monotonic-growth rule (bead dpaa2-controlplane-qry); bp joined earlier (V-CEIL-1 + V-DPRC-7 rev 2). Offline gates green at authoring (`sh -n` and shellcheck clean; quality-floor PASS); sitting is operator-launched |
| V-DPDMUX-3 | `vdpdmux3.qnt` + `controls.sh` (suite hook, `--pool-record`) | **passed** 2026-10-31 (rev 1), 4/4 + hook 2/2 (rendered dpdmux-typestate task 8.2, bead dpaa2-controlplane-17y.20; sat dpdmux-typestate task 9.1, bead dpaa2-controlplane-17y.22) — the dpdmux discovery sitting (design D9 of dpdmux-typestate); the verdict reproduced across two same-day clean runs. The trace stands the demux in the root, its uplink on the spare dpmac.4, a scratch child and a dpni in it. Control 2: the child dpni connects onto interface 1 with the uplink populated, issued at the root ancestor — exit 0, no MC status, interface 0 still `dpmac.4`, interface 1 the dpni, the dpni endpoint `dpdmux.0.1` — so a downlink accepts a cross-container dpni and the witness topology's cross-dprc mechanism holds. Control 1: the dpmac uplink disconnect from the demux end is clean — exit 0, no MC status, interface 0 and the dpmac endpoint both read back free — so the uplink is a severed-witness edge (dpdmux-typestate design D3's upgrade condition met; `core/connect.qnt` `edgeDemandsSeveredWitness`), unlike the dpni edges V-DPDMUX-2 found un-disconnectable, which stay destroy-only. Unknown 1 (`docs/baseline/dpdmux.md`): MC 10.39 accepts the V4-CREATE pad — create exit 0, `dpdmux info` decodes clean, the capture holds the create's command bytes. Ledger: one dpdmux create draws the MC-global `bp` row 63→62 (returned on destroy) plus QBMan internals (28 changed row lines); the uplink connect draws `cqch.ctm0.ins1` −1 and `lfqmt.ctm0.ins1` −64; the scratch child create burns one `mcp` (203→202), the post-suite census's only delta — the ADR-0011 decision-3 per-boot portal burn, not teardown residue; the object census is clean. Unknown 2 has no probe (design D8 of dpdmux-typestate). V-DPDMUX-1/-2 verdicts are cited, not re-run |
| V-DPDMUX-4 | `intent-shared-uplink.toml` + `V-DPDMUX-4.sh` (hand-authored `dpaa2ctl` suite, class mutating, flagged dpmac.7 uplink — runs LAST, reboot after) + `corpus/` | **passed** (structural) 2026-11-01 rev 1 (dpdmux-typestate task 9.2, bead dpaa2-controlplane-17y.23) — steps 0-7 PASS: the staging gate admitted every drawn family (the dry-run's demux-planning exit 1 recorded, never gated); one ensure converged dpdmux.0 with if 0 dpmac.7, if 1 the kernel dpni, if 2 the `remote` child's dpni; step 3 RECORDed the MC ACCEPTING the plugged-dpni downlink connect, so the engine's create → uplink → downlinks → plug order is board-proven and no deferred-plug rework is needed; the evb bind settled from netdevs alone (`evb0` + `evb0p0` + `evb0p1` inside the first poll, autorescan on, no `dprc sync` fallback); the typed status detail read back `method=MAC num_ifs=2`, `options=[BridgeEn]` and the three endpoints (if 2 link down, the VFIO consumer has no running driver); idempotence hitless (second ensure exit 0, converged dry-run `0 planned transition(s)`); the typed teardown removed demux, consumer dpnis, child dprc and netdevs, container census matching the step-0 baseline; MC-global ledger `bp` 63 → 59 → 62, the standing rows (1 `bp`, 16 `swpch.2wq`, 20 `mcp`) the grow-only root-pool residue (ADR-0020) plus the portal burn (ADR-0011 decision 3), cleared by the closing reboot; dmesg clean, the finding-49 hazard did not fire. The capture tap banked a 7-file corpus (`corpus/`, walk-parse green), #10 encode fixtures — 7 of the 8 captures: the baseline-census capture ends on an unanswered CMD (the recorder's SIGINT raced the response probe) and verbatim-only is the banking rule, so it stays in the local evidence. No traffic claim (the dpsw-typestate reachability deferral). Authored 2026-10-31 (dpdmux-typestate task 8.3, bead dpaa2-controlplane-17y.21) — the shared-uplink witness (the mbt-harness delta "The witness suite converges the shared-uplink structurally", design D9 of dpdmux-typestate): one `dpaa2ctl ensure` converges a kernel-steered dpdmux in the root with its uplink on dpmac.7, the kernel's own dpni and the `remote` tenant's VFIO-child dpni as downlinks 1 and 2 (the cross-dprc connect V-DPDMUX-3 control 2 settled). Step 1 is the staging gate: it reads only the dry-run's admission lines and skips (exit 2, an operator-prerequisite skip, not a FAIL) unless admission admits every drawn family; the fresh-board dry-run's nonzero exit at demux planning is a known defect (bead "fresh-board dry-run previews pending") and is never gated on. Step 3 RECORDs the plugged-dpni downlink connect (the link pass plugs the kernel dpni before the demux connects it, with no prior board evidence — a refusal means a deferred-plug rework). The evb bind is judged only from the demux's registered netdevs (the `evb%d` uplink plus two `evb%dp%d` downlinks, pinned to `board-facts.json`), with one explicit `dprc sync` as the arbitration fallback; then the typed status detail read-back, idempotence (second ensure exit 0, converged dry-run `0 planned transition(s)`), and the typed teardown with a residue check (demux, consumer dpnis, child dprc, netdevs all gone). Capture tap on. No traffic leg (the dpsw-typestate reachability deferral). Operand pinned offline to the R1 pre-check intent by `crates/dpaa2-verify/tests/vdpdmux4_intents.rs` Nested-CLI sitting (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51; archive `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz`): rev 2 (the nested commands) FAILED 2026-12-19, 7/9: the step-2 apply rolled back with E0501 (`No such file or directory`), the VFIO driver override racing the kernel's registration of the new child container; the tool now rescans and waits for the child's device before the override. **passed** 2026-12-19 (rev 3, rev 2's script), 19/19. Kill-class tags: rev 2 race. |
| V-FLIP-DPIO-1 | `../V-LIFE-DPIO-1/vlife_dpio1.itf.json` (livediff, restool baseline, dpio flipped to the portal) + `RUNBOOK.md` + `V-FLIP-DPIO-1-vum.sh` + `verdicts/` + `corpus/` | **passed** 2026-11-22 (rev 3), verdict Equal 10/10 (mc-portal-backend task 7.1, bead dpaa2-controlplane-lah.25) — the dpio calibration sitting, the first family flip: V-LIFE-DPIO-1 run on restool and again with dpio on the portal, referee clean both legs (the candidate's three portal frames — dprc open, dpio create 0x9031, dprc close — byte-paired with the tap), censuses settled at every point, anchor restored after both legs, the typed teardown clean on both; the observe differential names `dpni cfg` and `dpni mac` as its gaps, with no dpio family read. The vum leg banked the dpio, dpcon and dpmcp GET_API_VERSION reads (`corpus/capture-phase-vum-api-version.mc`, bead dpaa2-controlplane-vum). Rev 1 folded to a vacuous pass (bead dpaa2-controlplane-lah.25.8) and rev 2 reported a false create mismatch from canonicalized pairing (bead dpaa2-controlplane-lah.25.9); both were instrument fixes, not board divergence. Sealed the first family flip ("feat(verify): dpio rides the portal and the sitting routes by name") |
| V-FLIP-DPMAC-1 | `vlife_dpmac1.itf.json` (livediff, `dpmac` routed to the portal) + `RUNBOOK.md` + `V-FLIP-DPMAC-1-recreate-probe.sh` + `verdicts/` + `corpus/` | **passed** 2026-11-23 (rev 2), verdict Equal 6/6 (mc-portal-backend task 7.2, bead dpaa2-controlplane-lah.26) — the dpmac flip sitting, the second family flip: the boot dpmac.5 destroyed, recreated under its own mac id and plugged back on both legs, referee clean both legs (106 candidate portal frames byte-paired, the dpmac destroy 0x98c1 and create 0x90c1 among them), censuses settled at every point, anchor restored after both legs, no teardown owed; the observe differential compares the nine dpmacs' stable fields and names `dpni cfg`, `dpni mac` and `dpmac counters` as its gaps. The refusal probe (`--mac-id=11`, no DPC entry) refused on both wires: restool with status 0xC, the portal with errno 19 and no status copied back. The recreate probe beforehand (`verdicts/probe-rev1.log`, bead dpaa2-controlplane-lah.26.6) banked the first dpmac create and destroy frames (`corpus/capture-probe-recreate.mc`). Sealed the second family flip ("feat(mc): dpmac rides the portal and its rows cite the sitting") |
| V-FLIP-DPNI-1 | `../V-LIFE-DPNI-1/vlife_dpni1.itf.json` (livediff, `dpni` routed to the portal) + `verdicts/` | **passed** 2026-11-24 (rev 2), verdict Equal 18/18 (mc-portal-backend task 7.3, bead dpaa2-controlplane-lah.27.4) — the dpni flip sitting, the third family flip: V-LIFE-DPNI-1 run on the ledger and again with dpni on the portal, referee clean both legs (the candidate's three portal frames — dprc open, dpni create 0x9017, dprc close — byte-paired with the tap), censuses settled at every point, anchor restored after both legs, the typed teardown clean on both; the observe differential compares dpni.0's link state and names no gap. Rev 1 died on the created dpni's MAC, which dpaa2-eth randomizes at every probe, so the census now compares that column by presence only on rows the run created (bead dpaa2-controlplane-lah.27.3). Sealed the third family flip ("feat(mc): dpni rides the portal and its rows cite the sitting") |
| V-FLIP-DPSW-1 | `vdpsw1.itf.json` (livediff, `--route dpsw=portal --dead-open`) + `verdicts/` + `corpus/` | **passed** 2026-11-25 (rev 1), verdict Equal 16/16 (mc-portal-backend task 7.3, bead dpaa2-controlplane-lah.27.10) — the dpsw flip sitting: V-DPSW-1's walk run on the ledger and again with dpsw routed to the portal, referee clean both legs (the candidate's three portal frames — dprc open, dpsw create 0x9023, dprc close — byte-paired with the tap), censuses settled at every point, anchor restored after both legs; the observe differential names exactly `dpsw ifaces` as its gap, and the family observe ran with no dpsw resident, so the attribute compare stands on the banked corpus and the offline law, not a live read. The dead-open probe banked the campaign's first open-of-a-destroyed-id: MC No resources (0x8), kernel-mapped to ENAVAIL with no response copy-back (`corpus/capture-deadopen-portal.mc`) — falsifying the prior Configuration-error prediction and carrying the destroy absence witness dpsw, dpdmux and dpseci wait on. Sealed the fourth family flip ("feat(mc): dpsw rides the portal and its rows cite the sitting") |
| V-FLIP-DPDMUX-1 | `../V-DPDMUX-1/vdpdmux1.itf.json` (livediff, `--route dpdmux=portal`) + `verdicts/` | **passed** 2026-11-26 (rev 1), verdict Equal 12/12 (mc-portal-backend task 7.3, bead dpaa2-controlplane-lah.27.16) — the dpdmux flip sitting: V-DPDMUX-1's walk run on the ledger and again with dpdmux routed to the portal, referee clean both legs (the candidate's three portal frames — dprc open, dpdmux create, dprc close — byte-paired with the tap; baseline 473 foreign, candidate 469, zero mismatched or residue), censuses settled at every point on one hash, anchor restored after both legs, typed teardown clean on both (dpdmux.0 and dpmcp.53 unbound-confirmed, unplugged, destroyed, twice); the observe differential compares the per-port faces and names exactly `dpdmux counters` as its gap, and the family observe ran with no dpdmux resident, so the attribute compare stands on the banked corpus and the offline law, not a live read. No probe rode the sitting: the destroy absence witness was already banked at dpsw, and the nonzero `default_if` capture stays a named deferral (the witness creates the default config). dmesg clean (expected evb/mcp/mac probe lines only). Sealed the fifth family flip ("feat(mc): dpdmux rides the portal and its rows cite the sitting") |
| V-FLIP-DPSECI-1 | `../V-LIFE-DPSECI-1/vlife_dpseci1.itf.json` (livediff, `--route dpseci=portal`) + `verdicts/` | **passed** 2026-11-26 (rev 1, first try), verdict Equal 10/10 (mc-portal-backend task 7.3, bead dpaa2-controlplane-lah.27.20) — the dpseci flip sitting: V-LIFE-DPSECI-1's walk run on the ledger and again with dpseci routed to the portal, referee clean both legs (the candidate's three portal frames — dprc open, dpseci create 0x9093, dprc close — byte-paired with the tap; baseline 430 foreign, candidate 426, zero mismatched or residue), censuses settled at every point on one hash (`74a5a5155880087f`), anchor restored after both legs, typed teardown clean on both (dpseci.1 and dpmcp.53 unbound-confirmed, unplugged, destroyed, twice); the observe differential compares the boot-resident dpseci.0 live, non-vacuous, and names no gap. No probe rode the sitting: the destroy absence witness was already banked at dpsw, and the nonzero `options`/`priorities2` capture stays a named deferral (the witness creates neither). dmesg carries one symmetric, explained artifact: on both legs `dpaa2_caam`'s probe of dpseci.1 failed EEXIST (-17) on every alg name, because the boot dpseci.0 already holds the caam alg registrations, so dpseci.1 stayed unbound (bead dpaa2-controlplane-cwn). Sealed the sixth family flip ("feat(mc): dpseci rides the portal and its rows cite the sitting") |
| V-FLIP-DPCON-1 | `../V-LIFE-DPNI-1/vlife_dpni1.itf.json` (livediff, `--route dpcon=portal`) + `verdicts/` | **passed** 2026-11-27 (rev 1, first try), verdict Equal 18/18 (mc-portal-backend task 7.3, bead dpaa2-controlplane-lah.27.26) — the dpcon flip sitting, one of three livediff passes in one board session, one routed family each (the one-family-delta law bars a multi-route run): V-LIFE-DPNI-1's walk run on the ledger and again with dpcon routed to the portal, referee clean both legs (baseline 865 foreign, agreed 3; candidate 861 foreign, agreed 6; zero mismatched, refused, or residue, chatter 0). The baseline's three portal frames are the already-flipped dpni's create session (dprc open, dpni create 0x9017, dprc close); the candidate adds exactly dpcon's own (dprc open, dpcon create 0x9081 answering id 16, so dpcon.16, dprc close), byte-paired with the tap. Censuses settled at every point, anchor and floor restored at `74a5a5155880087f` (24 rows) before, between, and after both legs; the baseline and candidate censuses (30 rows, `8d5ffad9b5da140c` and `059dd7123fa667e3`) hash apart yet judge Equal, because the census compares the run-created dpni's randomized MAC by presence only (bead dpaa2-controlplane-lah.27.3). Typed teardown clean on both (dpni.1, dpcon.16, dpbp.1, dpmcp.53 unbound-confirmed, unplugged, destroyed, twice). The livediff names dpbp, dpcon, and dpmcp in the root container uncounted: the census cannot see those classes, so their clean-up rests on the typed teardown, not on the census. The observe differential reads `observe_pool(dpcon)` live on both backends over the boot residents' root rows, non-vacuous and a first for the pool families, and names no gap. No probe rode the sitting: the destroy absence witness was already banked at dpsw, and non-default dpcon priorities stay the named deferral DPCON-I3. dmesg clean (the livediff marker and the expected fsl_mc_allocator/fsl_dpaa2_eth bind lines for both legs only). Sealed the seventh family flip ("feat(mc): dpcon rides the portal and its rows cite the sitting") |
| V-FLIP-DPMCP-1 | `../V-LIFE-DPNI-1/vlife_dpni1.itf.json` (livediff, `--route dpmcp=portal`) + `verdicts/` | **passed** 2026-11-27 (rev 1, first try), verdict Equal 18/18 (mc-portal-backend task 7.3, bead dpaa2-controlplane-lah.27.26) — the dpmcp flip sitting, one of three livediff passes in one board session, one routed family each (the one-family-delta law bars a multi-route run): V-LIFE-DPNI-1's walk run on the ledger and again with dpmcp routed to the portal, referee clean both legs (baseline 865 foreign, agreed 3; candidate 861 foreign, agreed 6; zero mismatched, refused, or residue, chatter 0). The baseline's three portal frames are the already-flipped dpni's create session (dprc open, dpni create 0x9017, dprc close); the candidate adds exactly dpmcp's own (dprc open, dpmcp create 0x90b2 (portal id 0xffffffff) answering id 53, so dpmcp.53, dprc close), byte-paired with the tap. Censuses settled at every point, anchor and floor restored at `74a5a5155880087f` (24 rows) before, between, and after both legs; the baseline and candidate censuses (30 rows, `dc1ac5d58c990405` and `f1777bd8bdc6b48a`) hash apart yet judge Equal, because the census compares the run-created dpni's randomized MAC by presence only (bead dpaa2-controlplane-lah.27.3). Typed teardown clean on both (dpni.1, dpcon.16, dpbp.1, dpmcp.53 unbound-confirmed, unplugged, destroyed, twice). The livediff names dpbp, dpcon, and dpmcp in the root container uncounted: the census cannot see those classes, so their clean-up rests on the typed teardown, not on the census. The observe differential reads `observe_pool(dpmcp)` live on both backends over the boot residents' root rows, non-vacuous and a first for the pool families, and names no gap. No probe rode the sitting: the destroy absence witness was already banked at dpsw. dmesg clean (the livediff marker and the expected fsl_mc_allocator/fsl_dpaa2_eth bind lines for both legs only). Sealed the eighth family flip ("feat(mc): dpmcp rides the portal and its rows cite the sitting") |
| V-FLIP-DPBP-1 | `../V-LIFE-DPNI-1/vlife_dpni1.itf.json` (livediff, `--route dpbp=portal`) + `verdicts/` | **passed** 2026-11-27 (rev 1, first try), verdict Equal 18/18 (mc-portal-backend task 7.3, bead dpaa2-controlplane-lah.27.26) — the dpbp flip sitting, one of three livediff passes in one board session, one routed family each (the one-family-delta law bars a multi-route run): V-LIFE-DPNI-1's walk run on the ledger and again with dpbp routed to the portal, referee clean both legs (baseline 865 foreign, agreed 3; candidate 861 foreign, agreed 6; zero mismatched, refused, or residue, chatter 0). The baseline's three portal frames are the already-flipped dpni's create session (dprc open, dpni create 0x9017, dprc close); the candidate adds exactly dpbp's own (dprc open, dpbp create 0x9041 answering id 1, so dpbp.1, dprc close), byte-paired with the tap. Censuses settled at every point, anchor and floor restored at `74a5a5155880087f` (24 rows) before, between, and after both legs; the baseline and candidate censuses (30 rows, `163805c24be0cd53` and `cd7f506e7866cc2b`) hash apart yet judge Equal, because the census compares the run-created dpni's randomized MAC by presence only (bead dpaa2-controlplane-lah.27.3). Typed teardown clean on both (dpni.1, dpcon.16, dpbp.1, dpmcp.53 unbound-confirmed, unplugged, destroyed, twice). The livediff names dpbp, dpcon, and dpmcp in the root container uncounted: the census cannot see those classes, so their clean-up rests on the typed teardown, not on the census. The observe differential reads `observe_pool(dpbp)` live on both backends over the boot residents' root rows, non-vacuous and a first for the pool families, and names no gap. No probe rode the sitting: the destroy absence witness was already banked at dpsw. dmesg clean (the livediff marker and the expected fsl_mc_allocator/fsl_dpaa2_eth bind lines for both legs only). Sealed the ninth family flip ("feat(mc): dpbp rides the portal and its rows cite the sitting") |
| V-FLIP-DPRC-1 | `../V-DPRC-1/vdprc1.itf.json` (livediff, `--route dprc=portal --lock-probe`) + `verdicts/` + `corpus/` | **passed** 2026-11-27 (rev 2), verdict Equal 26/26 (mc-portal-backend task 7.4, bead dpaa2-controlplane-lah.28) — the dprc container-lifecycle flip sitting: V-DPRC-1's walk run on the ledger and again with dprc routed to the portal, referee clean both legs (baseline 920 foreign, agreed 119; candidate 666 foreign, agreed 577; zero mismatched, refused, or residue, chatter 0), the candidate adding dprc's own container create and destroy, assign and unassign sessions byte-paired with the tap. Censuses settled at every point on the anchor hash `74a5a5155880087f` (24 rows), floor restored after both legs. V-DPRC-1 restores its own objects, so the typed teardown planned nothing and ran nothing on either leg. The observe differential names no gap. The lock probe passed on both legs, six steps ok each: a scratch dprc.2 created, labelled, read back as `vlock`, locked, unlocked, and destroyed through the leg's own backend, nothing stranded; its captures (`corpus/capture-lockprobe-restool.mc`, `corpus/capture-lockprobe-portal.mc`) bank the campaign's first dprc `set_locked` frames beside `set_obj_label` and a labelled container create. Rev 1 (`verdicts/rev1-transcript.jsonl`) died Incomplete on the baseline leg's teardown before the candidate leg or the probe ran: the planner laddered four objects the trace had already removed, so the unplugs of the absent dpbp.1 and dpni.1 drew MC status 0x8 and the destroys met restool's existence guard; an instrument fix, not board divergence (bead dpaa2-controlplane-lah.28.3, "fix(verify): the teardown plan nets the trace's own destroys") Sealed the tenth family flip ("feat(mc): dprc rides the portal and its rows cite the sittings"). |
| V-FLIP-DPRC-2 | `../V-TRAF-1/vtraf1.face2.itf.json` (livediff, `--route dprc=portal`) + `verdicts/` | **passed** 2026-11-27 (rev 1, first try), verdict Equal 16/16 (mc-portal-backend task 7.4, bead dpaa2-controlplane-lah.28) — the dprc connect-bearing flip sitting: V-TRAF-1 face 2's walk run on the ledger and again with dprc routed to the portal, referee clean both legs (baseline 505 foreign, agreed 6; candidate 481 foreign, agreed 24; zero mismatched, refused, or residue, chatter 0). The baseline's six portal frames are the already-flipped dpni's two create sessions; the candidate adds dprc's own container create, the dpni↔dpni connect twice, the disconnect between them, and the plug and unplug assigns, byte-paired with the tap. Censuses settled at every point, anchor and floor restored at `74a5a5155880087f` (24 rows) before, between, and after both legs, both legs' censuses on one hash (`728b8091bb711c42`, 36 rows). Typed teardown clean on both (dpni.2, dpni.1 unbound-confirmed, unplugged, destroyed; dprc.2 destroyed, twice). The observe differential names no gap Its connect face joins the same seal ("feat(mc): dprc rides the portal and its rows cite the sittings"). |
| V-TIERC-S1-1 | `V-TIERC-S1-1.sh` (hand-authored livediff orchestrator, no reboot) + `vtiercs1_dpdbg.qnt` + `verdicts/` | **passed** rev4 (2026-11-30, tier-c-families task 6.2, bead dpaa2-controlplane-lvt1.14; revs 1-3 killed offline-reachably before any wire traffic — route admission, tap delete-warning, observe under-enumeration — each class closed by an offline guard; rev4 Equal 4/4, census-clean, and the dpdbg recreate probe witnessed the tap-level 0x8/ENAVAIL second-create refusal on the portal leg, calibration captures banked in `corpus/`) — renders the S1 sitting (tier-c-families design D5): four `dpaa2-verify livediff` passes, restool baseline against the portal candidate, each driven create carrying its CUE-pinned operands (`--shaped-create`): dpci on `../V-DPCI-1/vdpci1.itf.json`, dpdcei on `../V-LIFE-DPDCEI-1/vlife_dpdcei1.itf.json`, dpdmai on `../V-LIFE-DPDMAI-1/vlife_dpdmai1.itf.json`, and dpdbg on its own create-only `vtiercs1_dpdbg.itf.json` with `--recreate-probe dpdbg`. Step 0 is a census-clean precondition: any dpci, dpdcei, dpdmai or dpdbg already in dprc.1 skips the suite with exit 2, since a stray dpdbg.0 would alias the second-create refusal. The dpdbg trace is create-only by contract: the recreate probe needs the singleton alive at walk end (each leg's teardown destroys it), and an unattended walk aborts on any later step naming the dpdbg. The probe's MC status is banked, never pinned (tier-c-families design D6). Step 5 re-reads dprc.1 and must find none of the four families. Offline preflight: `crates/dpaa2-verify/tests/lifecycle_families_preflight.rs` |
| V-TIERC-S2-1 | `V-TIERC-S2-1.sh` (hand-authored livediff + drive orchestrator, ATTENDED, destructive last, closing reboot) + `vtiercs2.qnt` + `postboot.probes.json` | **passed** rev1 (2026-12-01, tier-c-families task 7.2, bead dpaa2-controlplane-lvt1.17; first try: steps 2-3 Equal with a clean referee, every declared probe refused at the tap, the attended portal destroy of dprtc.0 Completed, postboot 2/2 with dprtc.0 and kernel PTP restored; the seven probe brackets banked in `corpus/`, the consumed transcripts and the postboot pair in `record/`; the dpaiop create and the open of the never-created dpaiop.0 witnessed 0x6 under ENXIO, falsifying the open's declared 0x8, and the absent destroy, the token-0 API version read and the dprtc second create witnessed 0x8 under ENAVAIL, `docs/findings/mc-status-errno-witnesses.md`) — renders the S2 sitting (tier-c-families design D5): a hard S1 bank gate (exit 1, `s1-bank-refusal.txt`) unless V-TIERC-S1-1's rev4 verdicts, transcripts and recreate-probe captures are banked; step 0 skips (exit 2) on any dpaiop in dprc.1 and refuses without the DPL-born dprtc.0, step 1 refuses unless `fsl_dpaa2_ptp` holds it. Steps 2-3 fire the CUE-declared refusal probes (`--refusal-probes dpaiop`, `--refusal-probes dprtc`; ruling R-7.1-1 on bead dpaa2-controlplane-lvt1.16) over the init-only `vtiercs2_probes.itf.json`, each probe leg under its own tap bracket `capture-refusal-probes-<leg>-<probe-id>.mc`: dpaiop create (0x6, both legs), open (0x6; declared 0x8 until rev1 witnessed 0x6) and destroy (0x8) of the absent dpaiop.0 (portal only: restool has no bare open and refuses the destroy client-side), the token-0 get_api_version (module-linked unknown, banked either way), and the dprtc second create (0x8, both legs). Step 3's observe differential also reads dprtc.0's attributes and API version in one session through each backend (open, get_attr, get_api_version, close; ruling R-7.1-4 on bead dpaa2-controlplane-lvt1.16), so the pass witnesses the dprtc read verbs portal-side. Any FAIL there refuses the destructive half. Steps 4-8 are the destructive half, V-DPRTC-3's shape: `restool dprtc info dprtc.0`, the sysfs unbind through `fsl_dpaa2_ptp`, a `drive` of the one-step `vtiercs2_dprtc_destroy.itf.json` with dprtc routed to the portal (the operator confirms the root-resident destroy, ruling R-7.1-2), and the read-back of absence; then the closing reboot, after which `postboot.probes.json` (index key `V-TIERC-S2-1-postboot`) checks dprtc.0, its driver and /dev/ptp restored. Offline preflight: `crates/dpaa2-verify/tests/refusal_probes_preflight.rs` |
| V-HAL-1 | `V-HAL-1.sh` + `intent.toml` (hand-authored `dpaa2ctl` suite, object-lifecycle-only, restool hidden, execve tap) | **passed** rev1 (2026-12-01, tier-c-families task 8.3, bead dpaa2-controlplane-lvt1.21; first try: all eight step exits 0 and every step verdict green, admission admitted the unstaged board with no refused row, the prune named and destroyed the one child dprc.2; the tap saw five dpaa2ctl execs and no restool exec (`record/execve-tap.txt`, `record/tap-verdict.txt`), the closing sysfs census byte-identical to step 0 (`record/step-0-out.txt` = `record/step-7-out.txt`: no residue, no reboot), restool hidden for the window (`record/restool-absent.txt`) and restored by the trap; the converge leg's stderr carries two benign compile warnings, `UnknownCeiling` for dprc and dpio (`record/step-3-err.txt`, exit 0); witnesses banked in `record/`) — renders the restool-absent acceptance (mc-backend scenario "The engine runs with no restool binary"; rulings R-8.3-1..3 on bead dpaa2-controlplane-lvt1.21): with the ledger holding no restool row, one converge, observe and teardown cycle over a minimal operand — one `hal` userspace child dprc holding a dpni on the unwired dpmac.5 at the 10G rate class (6 dpio / 3 dpcon / 2 dpbp / 1 dpmcp), no kernel port and no root-pool grow, so admission admits the unstaged board (any refused row skips at step 2, exit 2). Step 0 censuses sysfs and scans through dpaa2ctl, whose portal open runs the firmware GET_VERSION assertion; the script then moves restool aside (`<path>.v-hal-1-hidden`, restored first by the EXIT trap on every path) and starts a system-wide bpftrace execve tap before the cycle. Steps 2-7: dry-run (root pool hitless, the child create disruptive), `ensure --no-link --allow disruptive`, `status --detail` plus scan and the VFIO bind read from sysfs, the empty-intent `ensure --prune --allow disruptive --no-link` teardown, and the closing sysfs census diffed against step 0 (a child dprc left is a FAIL; the residents the root takes back are a RESIDUE line, reboot to reclaim). The verdict: zero restool exec lines and at least one dpaa2ctl line in `execve-tap.txt`. Offline preflight: `crates/dpaa2-verify/tests/restool_absent_preflight.rs` Nested-CLI sitting (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51; archive `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz`): **passed** 2026-12-19 (rev 2, the nested commands), 18/18; the tap saw no restool exec and the closing census reported no residue, so no reboot. |
| V-CONTENTION-1 | `README.md` (sitting assumptions; no runnable suite yet) | **named unknown, not yet sat** (mc-portal-backend task 8.1, bead dpaa2-controlplane-lah.29) — does a long `dpaa2ctl ensure` converge degrade, stall, or misreport while sustained kernel-side portal traffic contends for the same root portal `/dev/dprc.1`? Unwitnessed, so it is recorded as a named unknown until a sitting witnesses it; no assumption is recorded as fact. V-CONC-1 settled the single-opener law: `/dev/dprc.1` admits one opener at a time and a second opener fails `EINVAL` before any command reaches the MC (ADR-0006). The portal transport reopens the device per command (`ReopeningPortal`, `crates/dpaa2-mc/src/portal_backend.rs`) and retries a collision a bounded number of times (`open_retrying`, `EINVAL`/`EBUSY`, exhaustion reads Busy), so sustained contention means repeated benign collisions; their aggregate effect on a long converge is the unknown. **The trigger:** the first sitting that drives a long converge while a concurrent kernel-side portal writer runs inside the ADR-0003 envelope. The instrument already exists offline: the D18 attempt journal records N refusals and one answer as N+1 attempts beside one capture (mc-portal-backend design D18). The sitting assumptions are pinned in `V-CONTENTION-1/README.md` |
| V-SHOW-1 | `V-SHOW-1.sh` (hand-authored `dpaa2ctl` suite, read-only — no reboot after) | **passed** 2026-12-19 (rev 1), 25/25 (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51; archive `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz`; the census before and after matched byte for byte) — `dpaa2ctl object <family> show` on the boot objects of the families the tool reads over the wire, each as a table and as JSON: dprtc.0 (id, container, label, plugged, API version) and dpseci.0 (id, container, label, plugged, queue counts, transmit priorities, options and API version through the root portal), the JSON's kind and schema_version keys, and a `dpaa2ctl mc objects` census before and after that must match byte for byte. dpci, dpdcei and dpdmai hold no boot object, so they are not probed. Runs in slot 1 of the nested-CLI sitting; offline preflight `crates/dpaa2-cli/tests/suites/show.rs` |
| V-CLI-S1-1 | `V-CLI-S1-1.sh` (hand-authored sitting driver, one slot per invocation, never reboots) | **sat** 2026-12-19 (rev 1; archive `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz`, record `models/board/evidence/nested-cli-s1-2026-12-19.record.txt`): all eight slots ran; every suite passed except V-DPDMUX-4 rev 2 (slot 3, re-run as rev 3 in slot 8), V-DPMAC-3 rev 2 (slot 4, unstaged, re-run as rev 3) and V-DPSW-5 rev 8 (slot 6, kernel hang); outcome per slot under "Sitting: nested CLI" below; the verdicts are the suites' own rows (nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51) — runs the nested-CLI sitting: every suite that speaks the nested commands, in eight slots placed around the reboots the suites' headers ask for, each slot's staging through `stage-admission.sh` first (slot table: "Sitting: nested CLI" below). Each slot records every act's exit and results dir in `results/V-CLI-S1-1-rev1/slot<N>/record.txt` and leaves a `done` marker there; a slot refuses without the previous slot's marker and refuses any results dir that already exists. After slot 8 it prints the `scripts/archive-board-evidence.sh nested-cli-s1 …` command naming every results dir of the sitting. Offline check: `crates/dpaa2-verify/tests/sitting_slots.rs` |
| V-OBJECT-1 | `V-OBJECT-1.sh` (hand-authored `dpaa2ctl` suite, object-lifecycle-only, root work last, reboot after) | **passed** 2027-01-01 rev 1, 200 PASS / 0 FAIL, exit 0 (object-mutations task 4.1.1, bead dpaa2-controlplane-zkxr.78; archive `~/dpaa2-board-evidence/object-mutations-s2-2027-01-01.tar.gz`). The RECORD steps' board answers: the board took the label and the MAC of a child dpni set from the root (step 502); the two dpci parted (step 604); the kernel did not take the root dpni on dpmac.6, exit 3 (step 1003); dpsw interface 0 parted from dpmac.5 (step 1106); dpsw interface 1 parted from its dpni (step 1107); no driver took the plugged dpsw.0 (step 1109); the bound destroy was not asked, since no driver held dpsw.0 (step 1110); the dpdmux uplink parted from dpmac.4 (step 1207); sysfs linked the plugged dpdmux.0 to dpaa2_evb (step 1209); the board made a new clock, dprtc.0, after the boot clock's destroy (step 1505). The plugged root dpbp: the allocator took it (step 1401), and its destroy, its unplug and its second destroy were each refused with exit 3 (steps 1402-1404), so it stayed until the reboot as the one object beyond the census (step 1602). The new dprtc.0 read driver fsl_dpaa2_ptp after the clock steps and was left out of the residents check (step 1601). — `dpaa2ctl object <family> <verb>` on every family the tool creates, each step one command judged by its exit code and a read-back that must agree. Part 1 works in a scratch child container: a create of each leaf family with a label, read back labelled and plugged (the first board show of a dpdcei and a dpdmai), a dpbp created unplugged then plugged by `dprc assign`, a dpio off its default channel mode and priority count, the label and MAC of a child dpni set from the root, two dpci connected and parted and a third of another priority count refused with E0429, then every object destroyed and the child with them. Root work starts at Part 2 and runs last. Part 2 moves a dpbp born in the root into a second child and back, locks that child and hands it to VFIO and to the kernel in turn. Part 3 stays in the root: the plugged creates and the plug the kernel's boot-only drivers refuse with E0430; a dpni on the unwired dpmac.6, a dpsw on dpmac.5 and a dpdmux on dpmac.4, each connected, parted, bound and torn down; the debug object and a second one refused with E0428; a plugged root dpbp whose destroy, unplug and second destroy are RECORD steps, asking whether the tool can take back a pool object the kernel's allocator holds; one dpmcp; and the clock last of all, whose unbind, destroy and create are the suite's one destructive block: last, run only when no earlier step failed, and followed only by read-backs. A RECORD line is a step whose board answer is not on record; it passes when the exit and the read-back agree. A residents check and a sysfs census run before and after; the boot ends with a reboot, which returns the destroyed command portal and the clock. Offline preflight `crates/dpaa2-cli/tests/suites/object.rs` |
| V-CLI-S2-1 | `V-CLI-S2-1.sh` (hand-authored sitting driver, one slot per invocation, never reboots) | **sat** 2027-01-01 (rev 1; archive `~/dpaa2-board-evidence/object-mutations-s2-2027-01-01.tar.gz`, record `models/board/evidence/object-mutations-s2-2027-01-01.record.txt`): slots 1 and 2 finished and slot 3 stopped; V-OBJECT-1 rev 1 and V-ROLLBACK-1 rev 14 passed, slot 2's first attempt (V-ROLLBACK-1 rev 13) stopped on a FAIL line the suite printed and then graded as expected, and V-DPSW-5 rev 9 did not pass (slot 3, kernel Oops, power cycle); outcome per slot under "Sitting: object commands" below; the verdicts are the suites' own rows (object-mutations task 4.1.1, bead dpaa2-controlplane-zkxr.78) — runs the object-commands sitting: V-OBJECT-1, V-ROLLBACK-1 rev 14 and V-DPSW-5 rev 9, one slot per boot, a slot's staging through `stage-admission.sh` first when it has one (slot table: "Sitting: object commands" below). Each slot records every act's exit and results dir in `results/V-CLI-S2-1-rev1/slot<N>/record.txt` and leaves a `done` marker there; a slot refuses without the previous slot's marker and refuses any results dir that already exists. After slot 3 it prints the `scripts/archive-board-evidence.sh object-mutations-s2 …` command naming every results dir of the sitting. Offline check: `crates/dpaa2-verify/tests/sitting_slots.rs` |

V-LIFE-DPNI-1 carries the "per-family lifecycle scenarios" of design
D7 (ADR-0005) step 2 for the dpni family: the §5 canonical order through the
kernel's own probe, judged on the sysfs driver link. Its objects live
in dprc.1 by necessity (kernel binds happen in the Linux root only,
DPRC-I6); the teardown trap restores the container.

V-ADMIT-1 is read-only against the MC — admission refuses the over-budget
intent before any verb reaches the board — so it rides any sitting; run it
from the checkout root, like the sitting blocks below:

```sh
sh models/board/V-ADMIT-1/V-ADMIT-1.sh results/V-ADMIT-1-rev2
```

V-ROLLBACK-1 is the opposite: it is MUTATING and binds a kernel dpni, so it
takes its own slot, runs LAST in a sitting, and the operator reboots after it
(it leaves grow-only root-pool residue the rollback cannot reverse, ADR-0020 /
ADR-0003 §7). It also carries an operator prerequisite the ledger row states:
because admission reads budgets once at run start and never reserves
(ADR-0023 design D5/D7/D8), an overcommit is witnessed only if admission PASSES
first and a concurrent writer then drains the budget — the reference board is
dpbp-tight (V-ADMIT-1 recorded dpbp free headroom 1), too tight to both pass
admission and leave the writer drain room. The operator must stage admission to
admit every drawn budget (dpcon was recorded dry at the reference boot) and the
root free dpbp headroom strictly above the intent's gross dpbp draw (reported by
the suite's own `intent plan`) before the sitting; the script reads the verdict and
both numbers from the plan and skips loudly (exit 2, a prerequisite-unmet
skip, not a FAIL) when the board is too tight. Run it from the checkout root:

```sh
sh models/board/V-ROLLBACK-1/V-ROLLBACK-1.sh results/V-ROLLBACK-1-rev12
```

V-DPCON-2 is object-lifecycle-only and does all its work in a scratch child
that drains the MC-wide channel pools for the seconds between its creates and
its destroys, so it rides the same slot as V-CEIL-1 — the MC-wide pool suites
run after the checkpoint snapshot/diff, before the reboot (the V-CONC-1/V-CEIL-1
scratch-children slot in the sitting run order above). It is not mutating of the
root and leaves no residue (the EXIT-trap cascade-destroys its child), so it does
not force the run-LAST/reboot discipline V-ROLLBACK-1 carries; a closing snapshot
diff is the leak check. Run it as root from the checkout root:

```sh
sh models/board/V-DPCON-2/V-DPCON-2.sh results/V-DPCON-2-rev1
```

## Sitting vacuity

Board sittings are the scarce resource, so a sitting never spends a revision on
something an offline run could have caught. Five rules hold for every suite:

1. **Every deterministic step ships a pipeline preflight.** A plan, an
   admission refusal or a run report is replayed offline through the binary's
   own stage order (`dpaa2_tools::compile_on_board`, `dpaa2_tools::ensure_gate`)
   or through the suite's own `dpaa2ctl` command run in-process (`dpaa2_cli::run`,
   `crates/dpaa2-cli/tests/suites/`) against fixtures parsed verbatim from banked
   captures, and asserts the suite's own grep strings. It is green before the commit-before-run record. Each suite
   grep is either consumed by a preflight or named live-only with its reason.
   The lint `every_preflighted_suite_passes_the_vacuity_lint`
   (`crates/dpaa2-verify/tests/suite_vacuity.rs`) finds every preflighted suite
   by convention: a test file that declares `PREFLIGHT_GREPS` and embeds a
   `models/board/*/*.sh` suite with `include_str!` carries that suite's
   preflight, and nothing is registered per suite. Against that file's
   `PREFLIGHT_GREPS` and `LIVE_ONLY` it refuses a suite grep with neither, and
   an entry naming a grep the suite no longer runs. Its recorded reach, the
   `REACH` list of suite names, must equal the set it found, so a suite that
   drops out of reach is refused too; a new preflighted suite bumps that list.
   The floor runs it through `scripts/checks/suite-vacuity.sh`.
2. **A witness that depends on winning a race gets an ordering seam at design
   time.** The step names the race and the deterministic hold that orders it,
   before the first sitting (precedent: the
   `DPAA2CTL_TEST_HOLD_BEFORE_CHILD_POPULATION` hold, V-ROLLBACK-1 rev 9).
3. **Each burned revision gets a one-word kill-class tag in the suite's ledger
   row** (e.g. `staging`, `race`, `voice`; `finding` for a revision that
   produced a genuine finding). A second tag of the same class mandates
   attacking the common trigger offline before any re-sit.
4. **Every family a sitting exercises carries a recorded vacuity ruling.** A
   preflight file declares those families in a module-level `FAMILIES` const.
   Each family needs a row in the lint's `RULINGS` table, which holds one
   sentence naming that family's non-vacuous observable. For example, the
   dpaiop row names the tap-witnessed refusal, so a suite that only checks
   refusals still passes. The lint refuses a declared family with no ruling,
   so the sitting does not run (tier-c-families mbt-harness requirement
   "Tier-C vacuity rulings precede the sittings").
5. **A destructive act is the last act of its sitting.** Only its read-back
   and the closing reboot follow it, and any FAIL before it refuses it, so a
   kill never costs the destructive act (tier-c-families design D5; V-TIERC-S2-1
   destroys the DPL-born dprtc.0 last). The preflight asserts the order over
   the script.

## Batch-suite expressibility — deferred §1 scenarios

A batch suite renders the steps a trace *took*; a refused action is a
disabled action, not a step, so refusal probes cannot be traced. And
the adapter's observation surface today is present / plugged /
endpoint / driver-bound — probes beyond it need the online driver
(ADR-0002 §4) or an adapter extension taken when a scenario demands
it. Dispositions for the §1 rows not yet generated (no silent drops,
design D9; ADR-0006):

| Scenario | Why deferred | Where it goes |
|---|---|---|
| V-DPNI-2 | attribute read-back (num_queues ceiling) and the dead-option *exit-shape* probe (DPNI-I6 inversion) | landed as `V-DPNI-2/probes.json` (verify-foundation task 5.9), ran 2026-08-29 |
| V-DPNI-4 | raw command via `/dev/dprc.N` | kernel patch or VFIO transport (#10): the command is outside the `/dev/dprc.N` whitelist (`docs/baseline/mc-ioctl-policy.md` §3, verify-foundation task 6.5) |
| V-DPMAC-2 | the model forbids dpmac create (DPMAC-I1) — the probe deliberately tests an unknown against a model law; a board answer amends the model | online driver |
| V-DPSECI-1 | create-validation refusals (priority range, count-vs-num-queues); the positive lifecycle face is V-LIFE-DPSECI-1 | landed as `V-DPSECI-1/probes.json` (verify-foundation task 5.9), ran 2026-08-29 |
| V-DPSECI-2 | raw GET_ATTR attribute read-back | landed as a `V-DPSECI-3` suite hook (dpseci-typestate task 5.1), ran 2026-10-03 (rev 2) |
| V-DPSW-2..3 | V-DPSW-2 (the raw-reset DPSW-I4, bpid DPSW-I5 and FDB-budget discovery) landed as `V-DPSW-2/probes.json` (dpsw-typestate task 6.2, bead dpaa2-controlplane-dbf.16); V-DPSW-3 (per-scenario endpoint counts) stays deferred as written. The positive create+connect face landed as V-DPSW-1 | online driver (V-DPSW-2 passed 2026-10-18 rev 2; V-DPSW-3 pending) |
| V-DPDMUX-2 | the dpni-uplink refusal is model-forbidden (like V-DPMAC-2) so it cannot be traced; carried in a suite hook instead. The positive uplink connect landed as V-DPDMUX-1 | landed as `V-DPDMUX-2/` (verify-foundation task 5.9), ran 2026-08-29, final (rev 5) |
| dpdmux unknown 2 (cross-regime reset probe) | evb probe-reset vs stored skip flags is unwitnessable on the restool transport: no available owner can write the resetable mask or pre-bind rules, so nothing exists to observe surviving the reset (design D8 of dpdmux-typestate; `docs/baseline/dpdmux.md` unknown 2) | deferred to the ioctl-portal trigger (design D8 of dpdmux-typestate; the ADR-0024 deferral precedent); no suite id |
| V-DPCI-2's OPR face | options-discard hardware probe (OPR config, dpci.md unknown 6); the generated V-DPCI-2 carries the connect and ceiling faces (unknowns 3–5), not this one | online driver |
| V-LINK-3 | raw `SET_LINK_STATE` commands through `/dev/dprc.N` that no crate code drives; its kernel-path half is already answered by V-LINK-2 (dpmac.md unknown #2) | kernel patch or VFIO transport (#10): the command is outside the `/dev/dprc.N` whitelist (`docs/baseline/mc-ioctl-policy.md` §3, verify-foundation task 6.5) |
| V-DPDCEI-1 probes | GET_API_VERSION / dce_version reads; the create face is V-LIFE-DPDCEI-1 | online driver |

Which roadmap change owns each deferred scenario is recorded per
invariant in `models/COVERAGE.md` (verify-foundation task 5.6): the family's own change
for its probes, `mc-portal-backend` for the raw-command ones,
`dpl-tape-out` for the `generate-dpl` audit.

Batch 2 (all five passed, ledger above) covers the remaining positive
lifecycle faces that render with the adapter as-is: dpio/dpseci/dpdmai
canonical orders in the root, dpdcei in a scratch container, and the
dpci pair connect. Batch 3 closed the sweep with the dpsw and dpdmux
positive create+connect faces; every remaining scenario in the deferral
table now belongs to the online driver.

The three root-container suites all read back an unbound object where
the model expected a bind, each for its own reason: the dpio seats are
filled at boot, the crypto algorithm names are claimed by the first
dpseci of the boot, and no qdma driver exists for a dpdmai to bind to.
A loaded driver is not the same claim as a driver that takes an object
created after boot, so that became its own per-family property
(ADR-0008) and the suites now assert the negative face. The board never
diverged; the model's expectation did.

dpdcei and dpseci turned out to need `create_args` rows of their own —
the same gap that gates batch 3, found a batch early. The two refuse
differently worded (dpdcei names each missing flag, dpseci demands its
queue count and priorities as a pair), which is why only the board
sitting caught the second. dpdmai and dpci bare creates did land on the
board, so those two stay bare.

The same sitting exposed a teardown gap. Every root-resident suite left
its plugged dpmcp companion behind: after `dprc sync` the kernel's
allocator claims free companions into its portal pool, and restool
refuses to unplug an object that holds a driver, so the trap's unplug
was rejected and the destroy after it had nothing to remove. The
refusal was invisible because teardown discarded stderr — the same
read-back lesson the step layer already learned, one layer down: an
unchecked command is not a completed one. Teardown now unbinds a
root-resident object through sysfs before unplugging it, and its stderr
goes to `teardown.log` in the results directory. Child-container
objects never bind (DPRC-I6), so they skip the unbind. The fix held on
the re-sitting: no residue anywhere, and every dpmcp companion was
reclaimed cleanly.

Batch 3 turned that leftover sitting risk into a fixed one. Destroying
objects in the Linux root races the bus's own rescan, and a bystander
in that container can be silently detached from its driver — no log
entry, device directory still in place (ADR-0008 §4–§6). The dpdmux
suite's first run made it plain: two destroys cost three boot residents
their drivers at once. Teardown now waits after every destroy, which
gives each rescan a container nobody is still changing, and the
re-sitting produced no markers and no casualties across five destroys.
Reading the boot dpseci's driver link is still worth doing as a
post-sitting health check, and any anomaly still means rebooting before
the next sitting.

The five batch-2 scripts predated that settle when they ran; they have
since been regenerated with the rest (bead dpaa2-controlplane-bhd), so the
spaced teardown is what executes now.

Connecting a switch-family object to a dpmac wakes the mac driver on
the peer: both sittings logged the dpmac configuring its link mode the
moment the edge came up, without anything else touching that dpmac.
Worth knowing before reading a sitting's log as unexplained activity.

Batch 4 closes the batchable half of link signaling: V-LINK-1 and
V-LINK-2 passed, V-LINK-5 answered its unknown and retired, and only
V-LINK-3 and V-LINK-4 remain, both in the deferral table above. These
are the first suites to run explicitly flagged against a wired pair,
and the wiring changed how a suite asks for help: an operator
acknowledgment is no longer a keystroke but an assertion, with both
faces of the state — the kernel's carrier flag and restool's own
read-back — required to agree before the run continues, because the
MC-visible link lags the local one. Teardown gained the matching
repair: a suite that severs a boot connection restores it before
finishing. On the live bare boot that step is vacuous, since the boot
pair the reference capture shows is a provisioned-moment artifact and
no such edge exists to restore (reference-environment.md).

## dpni option-walk suites

The `dpni-typestate` change (task 5.1, bead dpaa2-controlplane-guu.7)
renders six dpni suites that probe the create-option surface the family
model types (`models/families/dpni.qnt`); they ran at the task-5.2
sitting (2026-09-19, bead dpaa2-controlplane-guu.8) and their verdicts
live in the suite ledger above. Each is scratch-first and self-cleaning,
asserts the reference pair, and takes read-back as its only observation.
The option masks and sizes ride the generator's `--create-args` (options
are not a lifecycle attribute the object machine tracks); the `dpni
info` attribute read-back is a suite hook, the V-READBACK-1 shape,
because the adapter's observation surface is
present/plugged/endpoint/driver-bound only. The hooks are also why the
per-step learning half of that sitting moved back to batch: `drive
--trace` replays trace steps only, so a hook-borne probe never runs
online and trace-created objects outlive the session (bead
dpaa2-controlplane-4nx).

| dpni suite | Probes |
|---|---|
| V-DPNI-5 | the PMD option profile created and read back at full granularity (SINGLE_SENDER, CUSTOM_CG, HAS_KEY_MASKING, HAS_OPR, OPR_PER_TC, 0x80000000; 16q/16tc; num_cgs 24) |
| V-DPNI-6 | the kernel option profile created and read back (HAS_KEY_MASKING only; 1q/1tc) |
| V-DPNI-7 | the unread option flags TX_FRM_RELEASE, HAS_POLICING, SHARED_CONGESTION created and observed (dpni.md unknown-register #6) |
| V-DPNI-8 | the sizing-field bracket walks over num_cgs, num_opr and the write-only dist_key_size, read-back only (dpni.md unknown-register #3; DPNI-I12) |
| V-DPNI-9 | the HAS_REPLICATION 0x4000 accept/reject probe — the MC's answer is recorded either way and the run is not failed by a refusal (dpni.md unknown-register #8; mbt-harness "A probe refusal is an answer") |
| V-DPNI-10 | the primary-MAC mutation — the one runtime setter restool drives — set and read back (dpni-typestate design D1) |

V-DPNI-4 is not one of these: the suite ledger's deferral table reserves
it for the raw-command probe that needs the `/dev/dprc.N` transport
(mc-portal-backend, #10), so this series continues at V-DPNI-5.

## Regenerating

Before the pre-run record commit, a sitting whose suite drives
`dpaa2ctl` intents runs the offline pre-check: render the suite and
converge its intents end to end against the fake backend; any typed
refusal kills the sitting before it starts (dpsw-hardening, review
synthesis rule R1 — the V-DPSW-5 missing-dispatch class, where the
engine had no switch pass and only the offline pre-check caught it
before a board slot was spent). The offline pre-checks also pin every
suite-authored kernel-facing literal (driver basename, kernel symbol,
`/sys/bus/fsl-mc` path shape) against `models/board/board-facts.json` via
`crates/dpaa2-verify/tests/board_facts_pins.rs`; a newly board-observed
basename, symbol or path shape is recorded there with its provenance
before a sitting (bead dpaa2-controlplane-28o).

A sitting builds `dpaa2ctl` with the board witness feature,
`cargo build --release -p dpaa2-cli --features board-witness`: the
child-population hold V-ROLLBACK-1 orders its drain with exists only in
that build (R23; ADR-0024).

Each module's header records its freeze command. Then:

```sh
cargo run -p dpaa2-verify -- generate --trace models/board/<ID>/<t>.itf.json --id <ID> --out models/board/<ID>
```

(V-RECOVERY-1 adds `--recovery-verification`.) A generated script carries
only the suite's own lines and sources `models/board/harness-lib.sh` for the
kernel-log window, the safety self-check, the step helpers and the teardown
ladder (bead dpaa2-controlplane-bhd). It finds the library one directory above
its own and refuses by name when it is missing, so a sitting copies the suite
directory together with the library. The library is hand-blessed: a plumbing
change is one reviewed edit there, never a mass regeneration. Committed suites
are byte-pinned by `crates/dpaa2-verify/tests/board_artifacts.rs`; regenerate
them all with `WRITE_SUITES=1 cargo test -p dpaa2-verify --test board_artifacts`.
Offline diff after a sitting:

```sh
cargo run -p dpaa2-verify -- diff --plan models/board/<ID>/<ID>.plan.json --results results/<dir>
```

Besides the printed report, `diff` writes `results/<dir>/verdict.json`
— suite, revision, plan hash, the pinned reference pair, pass/fail,
every step's conformance with its exit codes, observed read-back and
any MC status text from `step-N-err.txt`, the created ids, and the
hook's `PASS`/`FAIL` lines — and records a one-line summary in
`models/board/VERDICTS.json` under the run label (the results directory
name, e.g. `V-DPRC-1-rev3`). A run passes only when every judged step
conforms **and** its hook printed no `FAIL` line; the process exit
follows that verdict. The revision comes from the `-revN` suffix of the
results directory and the date from its newest file; both take
overrides (`--revision`, `--date`), as does the label (`--label`, used
for `results/results-recovery` → `V-RECOVERY-1`). `--archive <path>`
records where the sitting's tarball went; `--no-index` writes the
verdict file only.

Online runs get the same treatment. `drive` writes
`<transcript stem>.verdict.json` beside its transcript on the board
(one transcript per run, `probes-rev2.jsonl` style), and back on the
workstation

```sh
cargo run -p dpaa2-verify -- diff --transcript results/<ID>/probes-rev2.jsonl
```

re-derives that verdict and indexes it under `<ID>/probes-rev2`; a
trace transcript carries no suite id, so it takes `--id <ID>`. The
postboot halves index under their own suite id (`V-DPRTC-3-postboot`).

The index was back-filled once from every results directory on disk
(verify-foundation task 6.2). Two caveats travel with those entries: a revision that
predates a plan regeneration is judged against the *current* plan, so
an early V-LIFE revision whose divergence was the model's bind
expectation now conforms — the entry's plan hash is the tell, and the
suite-ledger prose stays the authority on why a revision was re-run;
and revisions overwritten in place before the archive rule (V-DPSW-1
rev 1, V-LINK-2 revs 1–2) have no entry at all.

A suite whose face needs the created objects standing (V-TRAF-0's
frames) adds `--hook <file>`: the generated script sources the file
after its last step and before its teardown trap, so the hook sees the
script's variables (`$OBJ_…`, `$RESULTS`) and never has to name or
reclaim anything itself. Hooks are screened by the safety envelope at
generation and by the script's own self-check at run time.

A suite that must create an object or container with non-default
`restool` arguments (e.g. a dpio on `DPIO_NO_CHANNEL`, or a dprc on a
non-default `--options=` permission mask) adds `--create-args
<fam>=<args>`: the generated script renders those arguments for that
family — including the `dprc` container create — and the plan records
them, while the model stays free of the create detail.

A step the board is expected to refuse names the status it must be
refused with (`docs/baseline/mc-status.md`, verify-foundation task 6.4). In a probe plan
that is `"refusal": "No privilege"` beside the step's `cmd`; for a
generated suite it is `--expect-refusal <step>=<status>` at
generation, which records the status on the plan step and drops that
step's model read-back (the refused action never reaches the model's
post-state). `diff` scores the step from its exit file and
`step-N-err.txt`, the verdict keeps the status text observed, and the
index lists every status a run scored, so a refusal without a register
row — or a register row without a verdict — fails `cargo test`.

Every restool verb a generated suite, a probe plan or the adapter can
issue crosses the kernel's `/dev/dprc.N` command whitelist before the
firmware sees it; `docs/baseline/mc-ioctl-policy.md` is that whitelist
as a table (verify-foundation task 6.5), regenerated by `models/helpers/mc-ioctl-policy.py`
from the reference kernel and restool trees whose commits it records,
together with `models/core/ioctl_policy.qnt`, the same list as a Quint
module. The model is where the law lives: every action records the §2
verb keys it emits (`lastVerbs` in the machine), `IOCTL_OK` requires
each verb's `VERB_OK`, and the ITF traces the suites are generated from
carry those verbs per step, so the harness is checked against the model, not the other
way round. A command the kernel would refuse `-EACCES` therefore
cannot reach a suite unnoticed, and a suite whose steps the kernel
gates on `CAP_NET_ADMIN` says so in its header (`# operator: run as
root — …`). The table's §3
is the list of commands no restool verb reaches: the two raw probes in
the deferral table (V-DPNI-4, V-LINK-3), whose route is a kernel patch
or the VFIO transport, not the online driver.

### Sitting 5.9: the refusal and read-back suites

The sitting ran 2026-08-29 from a clean boot: the four batch/hook suites
first (V-READBACK-1 rev 2, then V-DPSW-4, V-DPDMUX-2, V-DPRC-6 into their
own rev directories), a reboot, then the three online probe plans
(V-DPAIOP-1, V-DPSECI-1, V-DPNI-2), and the closing driver-link and
snapshot census. Every suite is folded into the ledgers above and its
verdict recorded in `VERDICTS.json`. Only V-DPDMUX-2 diverged (rev 1
through rev 5): the model guard is kept (ADR-0009).

The sitting is complete (2026-08-29): V-DPDMUX-2 closed at rev 5, which
settled the downlink from a fresh boot — accepted with the state
agreeing and un-disconnectable from any end — and confirmed no pairing
survives a reboot or a destroy-and-recreate. Rev 5's hook ran an in-run
phase-4 destroy that tripped the ADR-0008 §4 rescan race and took the
management interface down until a rebind; that phase is removed from the
committed hook and the incident's rule is ADR-0008 §7 (a hook never
destroys in the root — only the spaced teardown does).

### Sitting 5.10: what the board reports without being changed

The sitting ran 2026-08-29 in one pass: the three read-only probe
plans first (V-DPMAC-1, V-DPRC-4, V-DPRTC-2 rev 2), then the scratch-
child suites in rising order of root involvement (the five V-DPRC-2
option-bit faces, V-GENDPL-1, V-DPRC-3, V-DPRC-5, and V-DPCI-2 last
since its teardown destroys a connected root pair, ADR-0008 §7), then
the closing snapshot — zero deltas against the clean-boot reference.
Every run is folded into the ledger above and `VERDICTS.json`.

Nine runs pass. Three carry a FAIL verdict that is the register's
prediction being wrong, not the board diverging: V-DPRC-2-NOCREATE-1
(the create the bit was expected to refuse was accepted — restool
creates through the root portal, which the bit does not gate),
V-DPRC-2-NOSPAWN-1 and V-DPRC-2-NOALLOC-1 (refused as predicted, with
Configuration error and No resources rather than No privilege), and
V-DPRC-3's one hook line (`set-label` survives a lock). Those oracles
are corrected in place — the plans regenerated, the hook edited — and
their rev 2 runs ride along with the 5.11 sitting; the rev 1 verdicts
stand as recorded. The option-bit matrix, the id-reuse law and the
ABA hazard it creates are written up in dprc.md, object-model.md §6
and ADR-0010.

### Sitting 5.11: the riskier set — design notes before generation

This is the last board sitting of the change and the first whose
scenarios touch the kernel from the outside: binding a container by
hand, holding portals open, rewriting a netdev's state, draining MC
pools, racing two writers, and a reboot. Each scenario below therefore
got a design note *before* any suite was generated (verify-foundation task 5.11's
condition), stating what it observes, how, what it can break, and when
it stops. The notes are the plan; the generated suites implement them
and the fold judges against them.

**Rule shared by every hook here.** A hook reads the boot residents'
driver links (`/sys/bus/fsl-mc/devices/<obj>/driver` for every object
the clean-boot reference lists as bound) before its first face and
after its last, and prints one `FAIL` line if any changed. That is the
abort rule: a changed link means a boot resident lost or swapped its
driver (ADR-0008 §4–§5), the sitting stops there, and the board is
rebooted before anything else runs. The read lives in one sourced file
beside the suites (`models/board/residents.sh`) so eight hooks do not
carry eight copies. No hook destroys anything in the root (ADR-0008 §7);
hooks that create do so in a scratch child only, and reclaim it
themselves before the generated teardown runs.

**Run order.** Rising root involvement, riskiest last, with a snapshot
diff as a checkpoint before the two MC-wide scenarios and the reboot at
the very end healing whatever the last two left:

1. rev 2 of the four corrected 5.10 oracles — V-DPRC-2-NOCREATE-1,
   V-DPRC-2-NOSPAWN-1, V-DPRC-2-NOALLOC-1, V-DPRC-3 (scratch children
   only, nothing new);
2. V-POOL-1, V-POOL-2 (a scratch child, bound to the kernel by hand);
3. V-POOL-3 (root uapi, transient);
4. V-DPNI-3 (a root-bound scratch dpni);
5. V-LINK-4 (root-bound scratch dpni on the flagged dpmac.7);
6. snapshot and diff — the checkpoint;
7. V-CONC-1, then V-CEIL-1 (scratch children, MC-wide pools);
8. snapshot and diff;
9. V-DPDMAI-2 pre-half, reboot, post-half, closing snapshot and diff
   (the reboot restoring the 97-object reference is the sitting's
   milestone).

#### V-POOL-1 — pool mechanics in a kernel-bound scratch child

*What it observes.* DPBP-I2's plugged-vs-allocator split, DPBP-I4's
exhaustion-then-top-up cycle, and DPRC-I8's claim that plugging pool
objects and their consumer in one batch lets the consumer probe. All
three need a kernel that probes consumers against a pool that is not
the root's — and 5.10 proved the kernel never scans a scratch child's
residents on its own (DPRC-I6). dprc.md records that the kernel *can*
drive a child container, with its own bus and pools, when the child
dprc is bound to `fsl_mc_dprc`; a restool-created child evidently is
not bound. Binding it by hand is the untested step this scenario
turns on.

*How.* The trace creates a scratch child with two dpmcps, two dpcons,
two dpbps and two unconnected dpnis, and plugs everything except the
second dpbp — that is DPRC-I8's batch, minus one pool object. The hook
then (a) records that the plugged residents are MC-listed but have no
sysfs node (the child half of DPBP-I2); (b) writes the child's name to
`/sys/bus/fsl-mc/drivers/fsl_mc_dprc/bind` and reads back the child's
driver link and whether its residents now appear on the bus; (c)
expects the first dpni bound and the second not, with `No more
resources of type dpbp` in the kernel log — exhaustion is a deferred
probe, not a refusal; (d) plugs the second dpbp and expects the
deferred dpni to bind (DPBP-I4's top-up); (e) unbinds the child dprc
again so the generated teardown finds the child exactly as its
trace left it. The dpio question is recorded, not assumed: dpaa2-eth
draws dpbp/dpcon/dpmcp from its own container (DPRC-I1) but selects a
dpio from a global service, so a child dpni may or may not probe with
no dpio of its own; if neither dpni ever binds, that is the finding.

*Blast radius.* The child and its residents. Binding the child scans
the child only; the root is neither rescanned nor destroyed in, so the
ADR-0008 §4 race is not in play. Pool draws never cross containers
(DPRC-I1), so the root's residents keep theirs.

*Guard and abort.* The shared residents rule. If step (b) leaves the
child unbound, faces (c)–(e) are skipped and DPBP-I4/DPRC-I8 re-anchor
to `pool-objects` (#6) with "a hand-bound scratch dprc does not probe
its residents on this BSP" as the reason; face (a) is still judged.

*Settles or re-anchors.* DPBP-I2 (child half), DPBP-I4 (kernel side),
DPRC-I8.

#### V-POOL-2 — what a pool object carries across owners

*What it observes.* DPBP-I3 and DPCON-I5 say a freed pool object is not
clean: the kernel frees a dpbp as `drain → disable → close` with no
reset, so the next allocator's reset is what cleans it. DPMCP-I3 says
the same of portals, with no reset anywhere. The board can show the
dpbp half through restool — `dpbp info` prints the object's plugged
state and bpid, and the kernel's drain is what decides whether any
buffer state survives — but restool exposes nothing of a dpmcp's
state, so the portal half has no observable here.

*How.* The same module and trace as V-POOL-1 (the group is the same;
only the hook differs), bound the same way. The hook binds the child,
waits for the first dpni to bind, records `dpbp info` of its dpbp,
unbinds that dpni through sysfs (the kernel's drain-and-free path),
records `dpbp info` again, rebinds the dpni and records a third time.
Every line is a `RECORD`; the only judged line is that the dpbp stays
plugged and MC-listed through the cycle, because the free path is
Linux-side and never reaches the MC object (dprc.md, object removal).

*Blast radius and guard.* As V-POOL-1: the child only, the shared
residents rule, the child unbound before the hook returns.

*Settles or re-anchors.* DPBP-I3 and DPCON-I5 settle to "the free path
is not MC-observable; cleanliness is the next allocator's job" if the
read-backs are identical across the cycle, and stay open otherwise.
DPMCP-I3 re-anchors to `pool-objects` (#6) with "restool exposes no
portal state" as the reason, whatever the run shows.

#### V-POOL-3 — the uapi opener law

*What it observes.* DPMCP-I2: N simultaneous openers of `/dev/dprc.1`
need N−1 free dpmcps in the root pool, the first opener rides the
root's own portal, and exhaustion is `open()` failing with `ENXIO`.
The reference boot has 52 dpmcps in the root and a 203-portal MC pool
(V-DPRC-4), so the expected ceiling is roughly the free count plus one.

*How.* This scenario is inherently root-side — the uapi is the root
container's device — and it is the one place the sitting touches the
root's pool. The trace is the smallest there is (one scratch child, so
the suite has a teardown and a results directory); the hook spawns
openers that each open the device and hold it, until one fails,
records N and the errno, releases every opener at once, and then
proves the pool recovered: `restool dprc show dprc.1` answers again
and the residents rule holds. No restool call happens while openers
are held, because restool is itself an opener.

*Blast radius.* The root's *free* dpmcps, for the seconds the openers
are held. Boot residents already hold theirs (allocated at probe) and
lose nothing; the only thing that cannot happen during the hold is a
new kernel probe needing a portal, and none is scheduled.

*Guard and abort.* Hold cap of a few seconds enforced by the openers
themselves (they exit on a timer whatever the hook does); the shared
residents rule after release; if `dprc show` does not answer after
release the hook prints `FAIL` and the sitting stops.

*Settles or re-anchors.* DPMCP-I2.

#### V-DPNI-3 — netdev runtime state across unbind and rebind

*What it observes.* DPNI-I2 (MC state set before a bind does not
survive the bind: the probe resets the object) and DPNI-I8 (a clean
unbind resets the object, but only the read-back proves it), plus
dpni.md unknown 4 (what `dpni_reset` clears) as far as the primary MAC
shows it. MTU is deliberately not the probe: the kernel never sends an
MTU change to the MC (max frame length stays pinned; dpni.md runtime
knob map), so it cannot say anything about MC-side state.

*How.* V-LIFE-DPNI-1's root group — dpmcp, dpbp, dpcon and one
unconnected dpni, plugged and bound — and a hook that walks one
cycle: (a) record the bound netdev's MAC and `dpni info`'s; (b)
`ip link set address` to a locally administered MAC, expect `dpni
info` to show it (the kernel's `dpni_set_primary_mac_addr` path); (c)
unbind through sysfs, expect `dpni info` *not* to show it (DPNI-I8: the
remove path reset the object) and record `max frame length`; (d) while
unbound, `restool dpni update --mac-addr=` a second MAC — MC state set
before a bind; (e) rebind through sysfs and expect neither the netdev
nor `dpni info` to carry the second MAC (DPNI-I2: the probe reset it
and re-derived a random MAC, since the dpni has no dpmac to inherit
from, DPNI-I3).

*Blast radius.* One root-bound scratch dpni and its companions, the
same set the generated teardown already unbinds and destroys. The
hook's own unbind and rebind are sysfs writes to that one object; they
trigger a probe, not a bus rescan, so no root destroy and no ADR-0008
§4 window.

*Guard and abort.* The shared residents rule. A rebind that does not
produce a driver link within the wait is a `FAIL` (the object would be
left for teardown in the state the trace expects anyway).

*Settles or re-anchors.* DPNI-I2, DPNI-I8; unknown 4 narrows to "the
primary MAC is cleared".

#### V-LINK-4 — the peer-request channel

*What it observes.* DPMAC-I4: the MC keeps two directional link
channels — requests flowing down from the dpni (`dpni_set_link_cfg`,
read by the MAC side as `dpmac_get_link_cfg`) and reality flowing up
from the PHY (`dpmac_set_link_state`, read by the dpni as
`dpni_get_link_state`) — and a model must not fold them into one link
variable. `restool dpmac info` never issues `dpmac_get_link_cfg`
(dpmac_commands.c), so the request channel has no restool read-back;
the bead anticipated this and the note records it. What *is*
observable is the kernel's echo: `ethtool -A` writes the request
channel and `ethtool -a` reads the reality channel back
(`dpni_get_link_state` options, dpni.md), so a request that does not
reappear in the read-back is the two channels being distinct.

*How.* V-TRAF-0's module and fourteen-step trace, verbatim — one
kernel-bound dpni on dpmac.7 brought to a confirmed link-up, which
needs the peer port admin-up as V-TRAF-0 did — with a different hook
and no frames (class link-signaling, flagged dpmac.7). The hook: (a)
records `ethtool -a` as bound (the driver forces pause on at probe);
(b) writes `ethtool -A rx off tx off` and immediately reads `ethtool
-a`, `dpni info` link status and the kernel log for dpmac.7; (c) asks
the operator to bounce the peer port, waits for the local carrier and
restool's link read-back to agree again (V-LINK-2's acknowledgment),
and reads `ethtool -a` once more — a bounce is a PHY-reality push, so
this is the read that shows what reality carries; (d) restores
`ethtool -A rx on tx on` and reads it back before returning. A pause
read-back that stays "on" through (b) and only changes, if at all, at
(c) is the two-channel law holding; one that flips at (b) says the MC
mirrors requests into state and the model may use one variable.

*Blast radius.* The scratch dpni and dpmac.7's pause configuration,
restored by the hook. dpmac.7 is the flagged wired port; on the bare
boot it carries no boot connection to sever or restore.

*Guard and abort.* The shared residents rule; the pause restore in (d)
must read back before the hook returns, else `FAIL`.

*Settles or re-anchors.* DPMAC-I4 settles on the kernel-side evidence
if (b)/(c) separate the channels; the restool gap is recorded in
dpmac.md either way and the raw `dpmac_get_link_cfg` read stays with
`dpmac-typestate` (#7). Re-anchored to #10 by dpmac-typestate 1.3.

#### V-DPDMAI-2 — a runtime dpdmai across a reboot

*What it observes.* dpdmai.md unknown 4 asks whether a created dpdmai
survives a kernel shutdown, because `dpaa2_qdma_shutdown` destroys the
object with the wrong token. On this BSP no qdma driver binds a dpdmai
at all (V-LIFE-DPDMAI-1, ADR-0008), so the shutdown path never runs and
the wrong-token question is unanswerable here; what the board can
answer is the persistence half — whether a runtime-created root
resident of this family outlives a reboot — which V-RECOVERY-1 answered
for a container and a dpbp and this suite answers for a dpdmai.

*How.* V-RECOVERY-1's two-script shape. The pre-half creates one bare
dpdmai in the root (unplugged: nothing for the bus to scan) and captures
`dprc show dprc.1` and `dpdmai info`; it has no teardown trap — the
reboot is the teardown. The post-half, run after the reboot with the
same results directory, expects the dpdmai absent from `dprc show` and
`dpdmai info` to say it does not exist, and the closing snapshot diff
against the clean-boot reference reports zero deltas.

*Blast radius.* One unplugged root resident until the reboot, and the
reboot itself, which is why this runs last.

*Guard and abort.* The residents rule before the reboot; after it, the
snapshot diff is the judge — any delta means the reboot did not restore
the reference and the recovery guarantee (ADR-0003 §7) is re-examined
before the marker is trusted again.

*Settles or re-anchors.* dpdmai.md unknown 4 re-anchors to "no qdma
driver on this BSP; persistence face answered".

#### V-CEIL-1 — MC resource ceilings by create-until-refused

*What it observes.* `dprc show mc.global --resources` lists the MC's
pools — bp 63, mcp 203, swp 49, fq 1981, cg 253, qd 253, opr 256
(V-DPRC-4) — and the reference boot's draw on them is known from the
snapshot. Whether a create is refused exactly when its pool runs dry,
with which status, and whether every refused create leaves the census
untouched, is what a scratch child can show without starving anyone:
boot residents already hold their draws, and a child with the ALLOC
bit draws the rest from the same MC pools (5.10, V-DPRC-2-NOALLOC-1).

*How.* A one-step trace (the scratch child) and a hook that, per
family in a fixed order — dpbp, dpcon, dpmcp, dpci, dpdmai, dpdcei,
dpni — creates in the child until restool is refused or a per-family
cap of 64 is reached, records the count and the MC status text of the
refusal, reads `mc.global --resources` after each family, then destroys
what it created (in the child, never the root; ADR-0008 §7 allows it)
and reads the resources again. The prediction per family is the free
count of its gating pool: dpbp is refused at the 63rd (bp 63, one drawn
at boot) with `No resources`; the others either meet a pool or the cap.
dpio, dpseci, dpsw, dpdmux and dprtc are out: dpio seats and the crypto
algorithm claim belong to boot residents (ADR-0008), dpsw/dpdmux need
endpoint counts per create, and dprtc is a singleton already probed.

*Blast radius.* The child's residents (bus-invisible, DPRC-I6, so no
scan and no driver) and the MC pools, drained to zero for the seconds
between the last accepted create and the family's destroys. The root's
free dpmcps are not touched by the child's dpmcp creates (they draw from
the MC pool, not the root's), so restool keeps working throughout.

*Guard and abort.* A refusal with `No memory available` (0x9) or a
timeout (0x7) stops the family and the hook at once — those say the MC
itself, not a pool, is short. `restool dprc show dprc.1` must answer
between families. The residents rule after the destroys. The snapshot
diff that follows is the leak check; a resources read that does not
return to its pre-family value is a `FAIL` line.

*Settles or re-anchors.* dpci.md unknown 4 (the ceiling above 19),
dpni.md's per-object resource cost, and the mc-status register gains
whichever code the refusals carry. A ceiling met below its pool's free
count is an ambivalence for an ADR, not a verdict.

#### V-CONC-1 — two writers and a rapid create/destroy loop

*What it observes.* ADR-0006 assumes one initiating writer during a
pass and calls a second one an operational violation, not a modeled
transition. Whether that assumption is load-bearing at the MC — whether
two portals issuing creates and destroys into one container can lose
an object, corrupt a listing, or hang a command — is what this run
learns. Every restool invocation opens its own portal (V-POOL-3's law),
so two restool loops are two writers.

*How.* A one-step trace (the scratch child) and a hook with three
faces, all inside the child: (a) two loops each create 32 dpbps
concurrently; expect 64 objects listed, 64 distinct ids, no MC error;
(b) one loop creates and destroys a dpbp repeatedly while the other
lists the child repeatedly; expect every listing to succeed and the
final count to match; (c) one loop destroys an object while the other
reads it; expect each read to be either the object or "does not exist",
never a hang. Ids are expected to be reused lowest-free throughout
(ADR-0010), and the hook counts how often a destroyed id came back.
The hook destroys everything it made, in the child, before returning.

*Blast radius.* The child only — bus-invisible residents, no rescan,
so the rescan race ADR-0008 describes (the one real concurrency hazard
the program has met) is not in play. Two portals from the root's free
dpmcps, returned on exit.

*Guard and abort.* A `Device is busy` (0xA) or timeout (0x7) status
stops the hook immediately and is the finding; the residents rule
after. Loops are bounded (32 iterations each).

*Settles or re-anchors.* Not an invariant row: the result amends
ADR-0006 — either "the MC serializes concurrent portal commands; the
single-writer contract is about plan consistency, not command safety"
or, if anything is lost or hangs, "the contract is load-bearing at the
MC and must be enforced". Either way the assumption stops being
unexamined.

#### Running the sitting

On the board, from a clean boot, from the checkout root, in this order.
A hook's `FAIL residents` line or a non-zero snapshot diff stops the
sitting at that point: reboot, report, do not continue.

```sh
# 1. rev 2 of the four corrected 5.10 oracles
for s in V-DPRC-2-NOCREATE-1 V-DPRC-2-NOSPAWN-1 V-DPRC-2-NOALLOC-1 V-DPRC-3; do
  sh models/board/$s/$s.sh results/$s-rev2; done
# 2–5. the kernel-driving suites, rising root involvement
sh models/board/V-POOL-1/V-POOL-1.sh results/V-POOL-1-rev1
sh models/board/V-POOL-2/V-POOL-2.sh results/V-POOL-2-rev1
sh models/board/V-POOL-3/V-POOL-3.sh results/V-POOL-3-rev1
sh models/board/V-DPNI-3/V-DPNI-3.sh results/V-DPNI-3-rev1
sh models/board/V-LINK-4/V-LINK-4.sh results/V-LINK-4-rev1   # peer port facing dpmac.7 admin-up first; the hook asks for one bounce
# 6. checkpoint
sh models/board/baselines/snapshot.sh results/5.11-snapshot-a
# 7. the MC-wide pair
sh models/board/V-CONC-1/V-CONC-1.sh results/V-CONC-1-rev1
sh models/board/V-CEIL-1/V-CEIL-1.sh results/V-CEIL-1-rev1
# 8. checkpoint
sh models/board/baselines/snapshot.sh results/5.11-snapshot-b
# 9. the reboot pair
sh models/board/V-DPDMAI-2/V-DPDMAI-2.sh results/V-DPDMAI-2-rev1
reboot
# after the reboot
sh models/board/V-DPDMAI-2/V-DPDMAI-2-postboot.sh results/V-DPDMAI-2-rev1
sh models/board/baselines/snapshot.sh results/5.11-snapshot-c
```

Back on the workstation, with `results/` copied over: `diff --plan` per
suite (the postboot half indexes under `V-DPDMAI-2-postboot`), then
`snapshot parse` + `snapshot diff` for each of the three captures, as
"After every sitting" describes.

#### What the board answered

The sitting ran 2026-08-29 in one pass, in the order above, and the
reboot restored the 97-object reference: the closing snapshot has zero
deltas. The two mid-sitting snapshots each carry one delta — dpmac.7
without its driver from V-LINK-4 onward — which no hook saw and which
turned out to be a teardown-order law, not a race (ADR-0008 §8). Every
run is indexed in `VERDICTS.json`; the four rev 2 re-runs of the 5.10
oracles all pass, so those corrections stand.

Nine of the twelve runs pass and three carry a FAIL verdict. As in 5.10,
a FAIL here is a prediction being wrong or a finding the hook could not
have known to expect, never a leaked object: the residents rule passed
in every hook and the reboot healed the one loss it could not see.

- **The management device admits one opener** (V-POOL-3, V-CONC-1).
  The uapi law said N openers need N−1 free portals and fail `ENXIO`
  when out. The board never got there: the second opener of
  `/dev/dprc.1` fails `open()` with `EINVAL` while the first is held,
  with over a hundred portals free — 119 of 120 held openers, 27 of 32
  concurrent reads, and half of a two-writer create race, all the same
  errno. The cause is in the kernel: the uapi allocates the extra
  portal on the root container's behalf and records the root as the
  consumer of its own child dpmcp, a dependency cycle the device core
  refuses. DPMCP-I2 is falsified in that form; ADR-0006's single-writer
  stance is now enforced by the kernel rather than asked of operators;
  and the firmware-side concurrency question V-CONC-1 was built for
  stays open, since no second command ever reached the MC. V-CONC-1's
  one real reading survives: 26 of 32 destroyed ids were minted again
  (ADR-0010). V-POOL-3's hook counted the refused openers as zero
  because a failed `exec` ends the subshell before the counter — the
  RECORD lines carry the truth; the hook is corrected for a rev 2.
- **The primary MAC survives both an unbind and a rebind** (V-DPNI-3).
  A MAC set from the netdev reached the firmware; after the unbind the
  firmware still carried it (the remove path's reset does not clear
  it); a second MAC set through restool while unbound was carried by
  both the firmware and the new netdev after the rebind. DPNI-I2
  ("state set before a bind does not survive the bind") and DPNI-I8
  ("a clean unbind resets the object") are both falsified for the
  primary MAC: the driver keeps a non-zero firmware MAC and randomizes
  only a zero one (DPNI-I3). Max frame length read 1536 while unbound.
- **A restool-created child container is unplugged** (V-POOL-1,
  V-POOL-2), so it has no device on the bus and nothing to bind. The
  hand-bind the notes planned wrote to a device that did not exist;
  faces (c)–(e) were skipped as designed and DPBP-I4/DPRC-I8 keep their
  online-driver anchor for now. The finding cuts deeper than the
  skipped faces: 5.10's DPRC-I6 evidence ("a child's residents never
  reach the bus") was gathered on an unplugged child too. Whether a
  *plugged* child is driven by the kernel — its own bus, its own pools,
  its residents probed — is the question a rev 2 with the plug as a
  trace step answers, and it decides whether pool exhaustion can ever
  be observed outside the root. (Rev 2, below: the plug is refused by
  restool itself.)
- **The pause channels could not be separated as designed** (V-LINK-4).
  The netdev came up with pause off on both sides — the PHY negotiated
  "flow control off" and that reality overwrote the driver's probe-time
  request — so writing "off" onto "off" observed nothing, and only the
  restoring write showed the mechanism: `ethtool -a` reports the last
  request immediately after a write and the firmware's reality after a
  link event, because the driver caches the request until the next
  link interrupt. The channels are separable, with the write inverted
  against the current reading and a bounce after it; that is the rev 2
  face. DPMAC-I4 stays open with that sharper reason. (Rev 2, below:
  this reading was wrong — on a PHY-typed port ethtool never touches
  either channel.)
- **Ceilings** (V-CEIL-1). A dpbp is refused exactly at the pool's
  free count (63, `No resources`); dpcon, dpmcp, dpci, dpdmai and
  dpdcei all reach the cap of 64 in a scratch child with their pools
  restored after the destroys; a dpni is refused at the 18th on the
  board with every listed pool showing room. And a destroyed dpmcp does
  not return its portal to the parent's listing — 64 created, 62 drawn,
  none back after 64 clean destroys. Both ambivalent findings, and the
  reconciler's stance until they settle, are ADR-0011; the snapshot
  script now captures the pools so the next diff can answer. (Rev 2,
  below: the portals never come back within a boot.)
- **A runtime dpdmai does not survive a reboot** (V-DPDMAI-2): created
  bare and unplugged in the root, absent after the reboot, recovery
  diff clean. dpdmai.md unknown 4's shutdown-path half is unanswerable
  here (no DMA driver ever binds), its persistence half is answered.

Corrections landed in place and ran as a rev 2 the same day (next
section): V-POOL-1 and
V-POOL-2 plug the child as a trace step, rescan once before waiting for
the kernel to hold it (a plug's own rescan is unproven), and judge the
inverse claim — a kernel-driven child's residents *are* bus-visible;
V-LINK-4 inverts the pause write against its first reading; V-POOL-3
counts refused openers from the subshell's exit; `residents.sh`
compares against the reference's drivers and lets a hook declare the
one resident its own trace evicts (V-LINK-4 names dpmac.7); the
generator severs a connected, bound dpni's edge before unbinding it
(ADR-0008 §8) and V-LINK-4 is regenerated with that teardown;
`snapshot.sh` captures `mc.global --resources`.

#### Rev 2 (2026-08-29): what the corrections answered

The five corrected suites and the resource-carrying snapshot ran the
same day: V-POOL-1, V-POOL-2, V-POOL-3, V-LINK-4, a checkpoint,
V-CEIL-1, a checkpoint, the reboot, a closing checkpoint. All three
snapshots show zero deltas — the sever-before-unbind teardown hands
dpmac.7's driver back, so ADR-0008 §8 holds on the board — and the
residents rule passed in every hook.

- **A child container cannot be plugged through restool** (V-POOL-1,
  V-POOL-2). The plug step fails before the firmware is asked: restool
  refuses `--plugged` on a dprc with "Cannot change plugged state of
  dprc" — a rule it applies itself, and one dprc.md had recorded from
  the tool's help; the design overlooked it. The kernel's bus match
  refuses unplugged objects and exempts only the root dprc, so a
  runtime-created child never gets a driver and its residents never
  reach the bus. That turns 5.10's DPRC-I6 evidence from qualified to
  settled for every child restool can make: pool exhaustion is
  observable in the root only, and a kernel-driven child exists only
  when the DPL defines it at boot. Whether the firmware would accept
  the plug from a raw command is the one route left
  (`mc-portal-backend`, #10); both suites retire at rev 2.
- **The opener law, counted** (V-POOL-3): one held, 119 refused with
  `EINVAL`, the pool answering after the release. The rev 1 finding
  stands with its numbers.
- **Neither link channel is visible through ethtool on a PHY-typed
  port** (V-LINK-4). dpmac.7 is `DPMAC_LINK_TYPE_PHY`, and for such
  ports the ethernet driver routes both `ethtool -A` and `ethtool -a`
  to phylink: the read returns phylink's own configuration — autoneg
  on, manual rx/tx bits — and the write updates that configuration and
  the PHY's advertisement; `dpni_set_link_cfg` and `dpni_get_link_state`
  are never touched. So (a)'s off/off was phylink's default, not a
  negotiated reality; the inverted on/on read straight back, survived
  the bounce, and off/off restored. Rev 1's reading — the PHY's reality
  overwriting a probe-time request — was wrong. DPMAC-I4 has no
  kernel-side observable here; the raw reads stay with
  `dpmac-typestate` (#7). Re-anchored to #10 by dpmac-typestate 1.3.
- **A destroyed dpmcp's portal is gone until the reboot** (V-CEIL-1
  and the snapshots). The family drew the portal count from 200 to 138
  and returned none on destroy, as before; the new reading is the
  checkpoint after the scratch child itself was destroyed: still 138.
  Only the reboot restored 203. Of ADR-0011 §3's two readings, the
  firmware leak is the one that holds, and the reconciler's rule —
  create portals once, never recycle one through destroy — is now
  grounded rather than cautious. The listing's arithmetic stays odd
  (62 drawn for 64 creates; 203 to 200 by the first checkpoint in both
  sittings, after five and six earlier create/destroy pairs) and is
  left as an open question in the ADR.

The reference snapshot now carries the pool counts from the post-reboot
capture, so every later diff compares them.

### Sitting 5.12: the companion draw, measured — design note before generation

The verify-foundation task 5.12 puts one sentence to the board — "one dpmcp per
portal-consuming object, including each dpio" — and ADR-0012's open
question 1 hangs on it: the poll-mode child carries 3 dpmcps as a
script constant, and the rule would derive a different number. The
sentence splits in two before any suite is generated, because "portal"
names two different resources:

- The **kernel's draw is a pool object**: `fsl_mc_portal_allocate`
  takes a dpmcp from the consumer's container when the consumer's driver
  probes (`dpmcp.md` census, `dpio.md`). A restool-created child is
  unplugged and never kernel-driven (V-POOL-1 rev 2), so no scratch-child
  suite can watch this draw; it is source-read and already
  board-anchored for the kernel regime (`DPMCP_I1Test`; V-LIFE-DPIO-1
  rev 1: after `dprc sync` the allocator claimed a plugged dpmcp).
- The **firmware's draw is an MC portal** — the `mcp` line of
  `dprc show mc.global --resources` — and a dpmcp create takes one for
  the rest of the boot (DPMCP-I6). Whether a dpio or a dpni create takes
  one too is the reading the task names, and it decides whether a
  container's dpmcp count is a firmware cost per object or purely the
  consumer's requirement. That is what the board can settle.

The poll-mode half of question 1 is answered by source, not by the
board. The two buses NXP wrote for the MC — the kernel's fsl-mc bus and
DPDK's fslmc bus — are the record of how the firmware is meant to be
used, and where the kernel's draw cannot be observed here, the DPDK bus
stands proxy. That bus maps **one dpmcp per process**: the primary
process maps the first unblocked dpmcp it lists and drops the rest from
its device list ("Ideally there is only a single dpmcp, but in case
multiple exists, looping on remaining devices"); a secondary process
takes the last one, and with a single dpmcp in the container it finds
none and refuses to start. Every driver on that bus — dpio, dpni, dpbp,
dpci, dprc — sends its MC commands through that one mapped portal
(`MC_PORTAL_INDEX` 0). So the poll-mode count is `1 + 1 if a secondary
process attaches`, independent of dpio and dpni counts; the 3 the
board's poll-mode child carries is that number plus one idle portal,
and every idle portal is an `mcp` drawn for the boot (DPMCP-I6).
Source: dpdk-26.03 `drivers/bus/fslmc/fslmc_vfio.c`
(`fslmc_vfio_process_group`) and `portal/dpaa2_hw_pvt.h`.

#### V-POOL-4 — what a dpio and a dpni create draw from the MC pools

*What it observes.* Per create, the delta of every line of
`dprc show mc.global --resources` — the `mcp` line above all — for a
dpio and then for a dpni in a scratch child, and per destroy whether
each delta comes back. V-CEIL-1 read the pools only before a family and
at its ceiling, and left dpio out; the one dpni number it gave is an
aggregate: 17 dpnis moved ten lines (fq 68, cg 34, qd 34, kp 68, plcye
51, qpr 51, ifp 17, prp 17 + 17, plcy 17) and `mcp` not at all. Every
total is a multiple of 17, so the per-dpni prediction is exact: 4 fq,
2 cg, 2 qd, 4 kp.wr0.ctlui, 3 plcye.wr0.ctlui, 3 qpr, 1 ifp.wr0,
1 prp.wr0.ctlue, 1 prp.wr0.ctlui, 1 plcy.wr0.ctlui, and **0 mcp**. For
a dpio the prediction is 1 `swp` (plus one `swpch.8wq` channel for
restool's default local channel) and **0 mcp**; every draw returns on
destroy.

*How.* The same one-step trace as V-CEIL-1 (one scratch child under
dprc.1, restool's default create) and a hook `pool4.sh` that, for dpio
and then dpni: reads the pools, creates three objects one at a time
reading after each, then destroys them one at a time reading after
each. Three is the smallest count that tells a per-object draw from a
one-off one: one object cannot, two cannot separate "the first is
special" from "alternating", three can — the second and third deltas
equal means linear, a different first delta names a one-off cost.
`RECORD` lines carry every changed pool line per create and per destroy
(an awk join of two readings — the board has no jq); the `PASS` lines
are `mcp` unchanged across the family, the second and third deltas
equal to the first (a linear draw), and the pools back at their
pre-family reading after the destroys. All creates and destroys are in
the child (ADR-0008 §7).

*Blast radius.* The child's residents (an unplugged child has no bus
node, so nothing is scanned or bound) and the MC pools a dpio and a dpni
draw from, by three objects for seconds. A dpio created there never
probes, so the root's dpio seats and the kernel's portal service are
untouched. If a dpio's draw never returns (DPMCP-I6 is the precedent),
the loss is three `swp` of the 23 no consumer holds (49 listed; 16
kernel, 10 in the poll-mode child).

*Guard and abort.* An MC-short status (`No memory available` 0x9, a
timeout 0x7) stops the hook; `restool dprc show dprc.1` must answer
between the two families; the residents rule before and after. A draw
that does not return on destroy is a `FAIL` line, and the snapshot diff
after the suite is the standing leak check.

*Settles or re-anchors.* ADR-0012 open question 1, with the source
half above: the poll-mode dpmcp count is `1 + secondaries`, the kernel
count is one per probing consumer including each dpio, and neither is
a firmware cost of the dpio or dpni itself. `dpmcp.md` gains
DPMCP-I7 (board-settled): a dpio or dpni create draws no MC portal —
the dpmcp count of a container is the consumer's requirement, not the
object's. `dpni.md`'s per-object resource cost gets the per-unit draw
of the listed pools (ADR-0011 §2's unlisted resource stays what it
is — the 18th dpni was refused with every listed pool showing room).
`dpio.md` unknown 3 narrows: the bus keeps one MC portal; its per-thread
QBMan portal types stay outside the corpus. If a dpio or dpni create
*does* move `mcp`, the count is a firmware cost per object, the ADR's
rule holds in both regimes, and question 1's answer becomes
`objects + 1 per process` — a number either way.

*Model side.* A pure derivation, `models/core/companions.qnt`:
`companionDraw(regime, cpus, threads, processes, dpnis)` →
`{ dpio, dpbp, dpmcp }`, Kernel: dpio = one per CPU, dpbp = one per
dpni, dpmcp = one per probing consumer including each dpio; PollMode:
dpio = 2 × T, dpbp = 2, dpmcp = processes. Two directed runs in
`main.qnt` (`ADR0012KernelDrawTest`, `ADR0012PollModeDrawTest`) pin the
board's numbers — 16 kernel dpios for 16 CPUs; 10 / 2 / 1 for T = 5 with
one process — under `pnpm model:test`, and ADR-0012's decision section
cites the module as the place the numbers are derived, not stated.

#### Running the sitting

One suite and one checkpoint; the snapshot diff is the leak check the
hook's `PASS` lines are judged against:

```sh
sh models/board/V-POOL-4/V-POOL-4.sh results/V-POOL-4-rev1
sh models/board/baselines/snapshot.sh results/5.12-snapshot-a
```

then, on the workstation, `snapshot parse` + `snapshot diff` for the
capture and `diff --plan` for the suite, as the section below says.

#### What the board answered

A dpio create drew one `swp` and one `swpch.8wq`; a dpni create drew 4
fq, 2 cg, 2 qd, 4 kp.wr0.ctlui, 3 plcye.wr0.ctlui, 3 qpr, 1 ifp.wr0,
1 prp.wr0.ctlue, 1 prp.wr0.ctlui and 1 plcy.wr0.ctlui. The draw is
linear — the second and third objects of each family moved their pools
by the same amount as the first — every unit came back on destroy, and
both snapshots read 0 deltas.

Neither create touched `mcp`. So the dpmcp count of a container is the
consumer's requirement, not a firmware cost of the object: in the kernel
regime one per probing consumer, each dpio included; on the DPDK bus one
per process. With the source reading of the fslmc bus above, that settles
ADR-0012 open question 1 — the poll-mode count is one per process, not
three; the two extra portals the board's poll-mode child carries are
idle MC portals drawn for the boot (DPMCP-I6). `dpmcp.md` gains
DPMCP-I7.

The lesson from the rev 1 → rev 2 correction is to compare draws, not
readings: rev 1 read the identical twelve RECORD lines, but its hook's
linearity check compared the `old->new` strings whose absolute readings
differ at every step by construction, printing two FAIL lines the board
never earned. Rev 2's hook compares signed differences and passes 8/8.

### Sitting: nested CLI

The sitting proves on the board that every suite rewritten to the nested commands
still witnesses what it did under the flat ones, that the regenerated fit check runs,
and that the boot objects of the wire-read families show through the portal
(nested-cli task 5.10, bead dpaa2-controlplane-zkxr.51).
`models/board/V-CLI-S1-1/V-CLI-S1-1.sh` runs it in eight slots, placed around the
reboots the suites' headers ask for:

| Slot | Staging (`stage-admission.sh`) | Suites, in order | After the slot |
|---|---|---|---|
| 1 | — | V-FIT-1 rev 3, V-SHOW-1 rev 1, V-DPRC-9 rev 2, V-ADMIT-1 rev 2, V-HAL-1 rev 2 | reboot only if V-HAL-1 reports RESIDUE |
| 2 | `V-ROLLBACK-1/intent-overcommit.toml dpbp=+1 global-dpbp=~2` | V-ROLLBACK-1 rev 12 | reboot |
| 3 | `V-DPDMUX-4/intent-shared-uplink.toml` | V-DPDMUX-4 rev 2 | reboot |
| 4 | `V-DPMAC-3/intent-a.toml` | V-DPMAC-3 rev 3 (rev 2 was refused at admission unstaged) | reboot |
| 5 | `V-POOL-6/intent-a.toml` | V-POOL-6 rev 8 | reboot |
| 6 | `V-DPSW-5/intent-a.toml` | V-DPSW-5 rev 8, attended: the operator sends the peer's burst at its traffic step and reads its step-2 admission table | reboot |
| 7 | `V-MVP-1/intent.toml` | V-MVP-1 rev 8 | reboot |
| 8 | `V-DPDMUX-4/intent-shared-uplink.toml` | V-DPDMUX-4 rev 3 (slot 3's rev 2 rolled back on the child VFIO handoff race) | reboot, then archive |

The sitting ran on 2026-12-19 (evidence `~/dpaa2-board-evidence/nested-cli-s1-2026-12-19.tar.gz`,
record `models/board/evidence/nested-cli-s1-2026-12-19.record.txt`; verdicts in `VERDICTS.json`):

| Slot | Outcome |
|---|---|
| 1 | V-FIT-1 rev 3 11/11, V-SHOW-1 rev 1 25/25, V-DPRC-9 rev 2 9/9, V-ADMIT-1 rev 2 6/6, V-HAL-1 rev 2 18/18, all passed; no residue. V-FIT-1 and V-DPRC-9 print FAIL without a non-zero exit, so their verdicts are judged from the step exit files |
| 2 | V-ROLLBACK-1 rev 12 passed 8/8. A first attempt refused at step 2 with E0416: the CLI's own open probe misread a busy root device as not accessible. The probe now retries a busy device; the re-run of the same rev replaced that attempt's results |
| 3 | V-DPDMUX-4 rev 2 failed 7/9: the step-2 apply rolled back with E0501, the VFIO driver override racing the kernel's registration of the new child container. The tool now waits for the child's device; re-run in slot 8 |
| 4 | V-DPMAC-3 rev 2 refused at admission (E0200, board not staged), 8/17; V-DPMAC-3 rev 3, staged, passed 18/18 |
| 5 | V-POOL-6 rev 8 passed 23/23 |
| 6 | V-DPSW-5 rev 8 not passed: steps 0-5 passed (12/12), then failed dpaa2-eth probes, a `timer.c:1738` warning and a hung `drivers_probe` write forced a power cycle (kernel-side, docs/upstream/findings.md finding 52). Not re-run here; its traffic and teardown checks move to the object-mutations board pass |
| 7 | V-MVP-1 rev 8 passed 41/41 |
| 8 | V-DPDMUX-4 rev 3 passed 19/19 |

V-DPSECI-3 is not in the sitting; its ledger row says why. The operator starts from a
fresh boot and runs one slot per invocation, as root, from the repo root:

```sh
sh models/board/V-CLI-S1-1/V-CLI-S1-1.sh 1
```

Each suite writes `results/<suite>-rev<N>`, each staging run
`results/stage-admission-<suite>-rev<N>` with the suite name lower-cased and its dashes
dropped (`stage-admission-vmvp1-rev8`), and every act's exit code and results dir
go to `results/V-CLI-S1-1-rev1/slot<N>/record.txt` with the act's PASS and FAIL line counts;
each act's output is also kept in `slot<N>/<act>.log`. An act fails on a non-zero exit or on
any output line starting with `FAIL`, since several suites print FAIL and still exit 0. The
script stops at the first failed act, refuses a slot whose previous slot left no `done` marker, refuses a results dir
that already exists, and never reboots. A stopped slot (no `done` marker) may run again: its
earlier `record.txt` and act logs move to `slot<N>/attempt<K>/` and the new attempt writes
fresh, while a slot with `done` refuses. It ends by printing the next step: the reboot
and the next slot, or after slot 8 the `scripts/archive-board-evidence.sh` command that
names every results dir the slot records list, earlier attempts included. The slot table is pinned offline by
`crates/dpaa2-verify/tests/sitting_slots.rs`.

### Sitting: object commands

The sitting proves on the board that every `dpaa2ctl object <family> <verb>` command does
what its read-back says, that the rollback witness refuses a build without its hold, and
that the switched-domain capture sees the MC commands dpaa2ctl sends itself
(object-mutations task 4.1.1, bead dpaa2-controlplane-zkxr.78).
`models/board/V-CLI-S2-1/V-CLI-S2-1.sh` runs it in three slots, one boot each:

| Slot | Staging (`stage-admission.sh`) | Suites, in order | After the slot |
|---|---|---|---|
| 1 | — | V-OBJECT-1 rev 1 | reboot |
| 2 | `V-ROLLBACK-1/intent-overcommit.toml dpbp=+1 global-dpbp=~2` | V-ROLLBACK-1 rev 14 (rev 13 passed, but the slot stopped on a FAIL line the suite printed and then graded as expected) | reboot |
| 3 | `V-DPSW-5/intent-a.toml` | V-DPSW-5 rev 9, attended: the operator sends the peer's burst at its traffic step and reads its step-2 admission table | reboot, then archive |

The sitting ran on 2027-01-01 (evidence `~/dpaa2-board-evidence/object-mutations-s2-2027-01-01.tar.gz`,
record `models/board/evidence/object-mutations-s2-2027-01-01.record.txt`; verdicts in `VERDICTS.json`):

| Slot | Outcome |
|---|---|
| 1 | V-OBJECT-1 rev 1 passed 200/200, exit 0; its RECORD answers are in its ledger row. The plugged root dpbp, whose destroy and unplug were refused, was the one object beyond the census and stayed for the reboot |
| 2 | First attempt: V-ROLLBACK-1 rev 13 passed 8/8 by its own grading, exit 0, but the driver stopped the slot on the residents helper's FAIL line for the run's own dpmac.4, which the suite printed at step 3 and then graded as expected. Second attempt: V-ROLLBACK-1 rev 14, which keeps that line out of its printed output, passed 8/8, exit 0 |
| 3 | V-DPSW-5 rev 9 not passed: both capture self-tests and steps 0-3 passed (6/6), then the step-3b bind wait never returned and the operator power-cycled the board. During the step-1 flat convergence the interface driver's probe of dpni.1 in the kernel-bound child dprc.2 failed and the deferred-probe worker hit an Oops, so dpsw.0 was never probed (kernel-side, docs/upstream/findings.md finding 52) |

Slot 3 is last because its traffic leg hung the board at rev 8 (docs/upstream/findings.md
finding 52); the operator is ready to power-cycle. V-ROLLBACK-1 refuses a default build,
so the sitting runs on the witness build, and the driver refuses a default build before slot 1:

```sh
cargo build --release -p dpaa2-cli --features board-witness
```

The operator starts from a fresh boot and runs one slot per invocation, as root, from the
repo root:

```sh
sh models/board/V-CLI-S2-1/V-CLI-S2-1.sh 1
```

The script records, stops, refuses and resumes as the nested-CLI sitting's does, in
`results/V-CLI-S2-1-rev1/slot<N>/`. After slot 3 it prints the
`scripts/archive-board-evidence.sh object-mutations-s2` command that names every results dir
the slot records list. The slot table is pinned offline by
`crates/dpaa2-verify/tests/sitting_slots.rs`.

### After every sitting: snapshot and diff

Run the read-only census on the board, then parse and diff it against
the committed clean-boot reference:

```sh
sh models/board/baselines/snapshot.sh results/<ID>-snapshot   # on the board
cargo run -p dpaa2-verify -- snapshot parse results/<ID>-snapshot --out results/<ID>-snapshot/snapshot.json
cargo run -p dpaa2-verify -- snapshot diff models/board/baselines/reference.json results/<ID>-snapshot/snapshot.json
```

This replaces the `restool dprc show dprc.1 | head -1` object-count
census: it reads every container and object back, not just the root
count, so a swapped driver or a changed attribute shows up too. A
zero-delta diff is the "no residue" verdict; any line is a leaked or
mutated object to explain before the next sitting.

Then archive the sitting's results outside the checkout and point the
verdict at the archive:

```sh
mkdir -p ~/dpaa2-board-evidence
tar czf ~/dpaa2-board-evidence/<ID>-$(date +%F).tar.gz -C results <ID> <ID>-snapshot
cargo run -p dpaa2-verify -- diff --plan models/board/<ID>/<ID>.plan.json --results results/<ID> --archive ~/dpaa2-board-evidence/<ID>-$(date +%F).tar.gz
```

The second `diff` is idempotent — it rewrites the same index entry with
the archive path filled in. Commit `VERDICTS.json` with the ledger
edits of the sitting; `cargo test` refuses a ledger cell that claims
more than the index holds.

`results/` is gitignored operator material and a revision was lost once
by being overwritten in place (V-DPSW-1 rev 1), so every sitting's
results are archived at `~/dpaa2-board-evidence/` before the next
revision runs. The sittings of `verify-foundation` were archived once at
change close as a single tarball of the whole `results/` tree
(`~/dpaa2-board-evidence/verify-foundation-2026-08-30.tar.gz`), so every
entry of that change in `VERDICTS.json` names the same archive; from the
next change on, each sitting is archived on its own as above.
Scripts generated from now on also leave `step-N-err.txt`
per step and `dmesg.txt` from the teardown. Every committed generated
suite was regenerated once onto the harness library (bead
dpaa2-controlplane-bhd) and is byte-pinned to its frozen trace, so a
committed script is always the current generator's output — except
V-LINK-5, retired with its answer and left in its committed bytes.
