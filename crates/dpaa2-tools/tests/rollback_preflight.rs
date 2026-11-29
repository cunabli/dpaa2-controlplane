//! Pins the board-suite V-ROLLBACK-1 operand offline (plan-rollback task 7.1, the
//! rule-R1 offline pre-check): the committed overcommit TOML the sitting runs through
//! `dpaa2ctl`, the draw the suite reads from the dry-run, and the exact report strings
//! the suite greps from `ensure` stdout must all agree with the shipped code, so a drift
//! in the operand, the draw derivation, or the report wording fails here instead of on
//! the board mid-sitting. No board is touched — the operand is parsed by the shipped
//! `dpaa2-config` parser, completed exactly as `compile_intent` completes it (the
//! reserved-kernel injection via `dpaa2_tools::complete_kernel`), compiled against the
//! snapshot inventory, judged by the shipped `plan_admission` against a hardware-free
//! `FakeBackend` holding that same inventory, and its report rendered by the shipped
//! renderers (`render_failure_policy`/`render_failure_disposition`/`render_admission`).
//!
//! What the suite (models/board/V-ROLLBACK-1/V-ROLLBACK-1.sh) assumes, pinned here:
//! - step 1 (dry-run) greps `on failure: rollback`, the row `dpbp draw=<D> headroom=<F>`,
//!   and the overall `admission (...) [admitted]:` header — admission must PASS before the
//!   drain, and D must be a real draw so the writer has a unit to drain past.
//! - step 2 (ensure under the drain) greps the overcommit class line, a `  unwound: ` line,
//!   a `  residue: ` line, and `re-apply refuses until headroom returns.` — the mid-run 0x8
//!   overcommit the rollback policy unwinds, leaving grow-only root-pool residue.
//!
//! The staging premise (why dpbp is the raced family and residue is reachable) lives in the
//! compiled plan's container placement: the kernel port's companions — the dpbp among them —
//! land in ROOT (grow-only residue on unwind), and the remote tenant's dpni + dpbp companion
//! land in its own CHILD container (the drained, child-population verb). The offline twin
//! crates/dpaa2-verify/tests/rollback_overcommit.rs stages the same 0x8 drain over the
//! executor; this file pins the operand and the operator-facing text around it.

use std::collections::{BTreeMap, BTreeSet};

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::Ceiling;
use dpaa2_api::core::model::{DpniId, DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::intent::Intent;
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::intent::refuse::Warning;
use dpaa2_api::plan::admission::{AdmissionRefusal, GrossDraw};
use dpaa2_api::plan::capacity::{CapacityFace, FdbBudget, GlobalBudget, PoolBudget, PoolHeadroom};
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_api::plan::rollback::{ActuationRecord, FailurePolicy, Residue};
use dpaa2_api::plan::rollback_exec::{FailureDisposition, RollbackReport};
use dpaa2_api::testkit::ref_inventory;
use dpaa2_tools::engine::Admission;

const CPUS: u32 = 16;

/// Reads, completes and compiles the committed operand from the suite dir — the
/// `compile_intent` pipeline (crates/dpaa2-tools/src/main.rs): parse, inject the reserved
/// kernel when a port names it and none is declared (`dpaa2_tools::complete_kernel`), then
/// compile against the snapshot inventory. Mirrors the vadmit1 exemplar, pointed here.
fn compile_operand(file: &str) -> dpaa2_api::intent::refuse::Compiled {
    let toml = std::fs::read_to_string(format!(
        "{}/../../models/board/V-ROLLBACK-1/{file}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap_or_else(|e| panic!("read {file}: {e}"));
    let mut intent: Intent =
        dpaa2_config::parse_str(&toml).unwrap_or_else(|e| panic!("{file}: parse: {e}"));
    dpaa2_tools::complete_kernel(&mut intent, CPUS);
    dpaa2_api::intent::refuse::compile(&intent, &ref_inventory(CPUS))
        .unwrap_or_else(|e| panic!("{file}: compile: {e:?}"))
}

/// The compile accepts and carries only unknown-ceiling admit-and-warn warnings (ADR-0011):
/// the reserved kernel and the remote userspace-poll tenant draw dprc/dpio/dpcon objects whose
/// reference ceilings are Unknown, so feasibility cannot check them and compile defers them
/// (the vadmit1 precedent). Every warning is this shape — a NEW warning class is operand drift.
#[test]
fn the_committed_operand_compiles_clean_against_the_snapshot_inventory() {
    let compiled = compile_operand("intent-overcommit.toml");

    assert!(
        compiled
            .warnings
            .iter()
            .all(|w| matches!(w, Warning::UnknownCeiling { .. })),
        "every compile warning is an unknown-ceiling admit-and-warn: {:?}",
        compiled.warnings
    );
    let deferred: BTreeSet<Family> = compiled
        .warnings
        .iter()
        .filter_map(|w| match w {
            Warning::UnknownCeiling { family, .. } => Some(*family),
            Warning::UnmeasuredCombination { .. } => None,
        })
        .collect();
    assert_eq!(
        deferred,
        BTreeSet::from([Family::Dprc, Family::Dpio, Family::Dpcon]),
        "the unknown-ceiling families compile deferred are exactly dprc, dpio, dpcon: {:?}",
        compiled.warnings
    );
}

/// The gross dpbp draw D the suite's step-1 sed reads from the dry-run row — inventory-independent,
/// derived from the plan's pending creates. The suite needs D >= 1 so the writer has a unit to drain
/// past the admitted draw.
fn dpbp_draw(admission: &Admission) -> i64 {
    admission.draw.pool.get(&Family::Dpbp).copied().unwrap_or(0)
}

/// The honest offline observable, and the suite header's own precondition narrative: the
/// reference board as recorded is pool-tight (dpbp near-dry, dpcon dry), so `plan_admission`
/// against the snapshot inventory REFUSES every tight drawn budget — dpbp among them — at
/// planning time. The operator stages free headroom LIVE before the sitting (the step-1
/// PRECONDITION gate); the snapshot cannot represent that staged board. This pins the
/// necessity of that precondition: a snapshot that silently went flush would fail here.
#[test]
fn the_recorded_snapshot_refuses_the_pool_tight_intent_naming_dpbp() {
    let compiled = compile_operand("intent-overcommit.toml");
    let snapshot = FakeBackend::new().with_inventory(ref_inventory(CPUS));
    let (admission, _drift, _switches) =
        dpaa2_tools::engine::plan_admission(&compiled.plan, &snapshot)
            .expect("admission judges the operand");

    let refusals = admission
        .verdict
        .as_ref()
        .expect_err("the pool-tight snapshot refuses at planning time")
        .clone();
    assert!(
        refusals.iter().any(|r| matches!(
            r,
            AdmissionRefusal::Pool { family, .. } if *family == Family::Dpbp
        )),
        "the tight dpbp budget is named in the snapshot refusal: {refusals:?}"
    );

    assert!(
        dpbp_draw(&admission) >= 1,
        "the intent draws at least one dpbp (D >= 1)"
    );

    let table = dpaa2_tools::render::render_admission(&admission);
    assert!(
        table
            .lines()
            .any(|l| { l.trim_start().starts_with("dpbp draw=") && l.contains(" headroom=") }),
        "the dpbp draw/headroom row shape the suite's sed keys on is rendered:\n{table}"
    );
}

/// Mirrors the suite's step-1 operator PRECONDITION offline: stage free root-pool headroom
/// F = D + 1 > D for every drawn reclaimable budget (the exact `F > D` arithmetic the suite
/// checks), driven by the real draw so this never drifts from the operand. The staged objects
/// are DPL-born (empty label), so they count as free headroom and are prune-exempt — no pool
/// churn. On this staged board admission ADMITS, exactly as the operator-staged live board
/// does, and `render_admission` emits the `[admitted]:` header and `dpbp draw=D headroom=F` row
/// the suite greps.
#[test]
fn the_operator_staged_board_admits_the_intent_and_renders_the_admitted_row() {
    let compiled = compile_operand("intent-overcommit.toml");

    let snapshot = FakeBackend::new().with_inventory(ref_inventory(CPUS));
    let (snap_admission, _d, _s) = dpaa2_tools::engine::plan_admission(&compiled.plan, &snapshot)
        .expect("admission judges the operand");
    let draw = snap_admission.draw.pool.clone();

    // Stage F = draw + 1 free DPL-born objects per reclaimable drawn family (dpio is a
    // non-reclaimable seat, headroom Spent — it never refuses and needs no staging).
    let mut staged = FakeBackend::new().with_inventory(ref_inventory(CPUS));
    let mut ordinal = 1000;
    for (&family, &d) in &draw {
        if d > 0 && family != Family::Dpio {
            for _ in 0..=d {
                staged = staged.with_pool_object(
                    DprcId::ROOT,
                    ObservedPoolObject {
                        object: ObjectRef::new(family, ordinal),
                        label: RawLabel::from(""),
                        plugged: true,
                        drawn: false,
                    },
                );
                ordinal += 1;
            }
        }
    }

    let (admission, _drift, _switches) =
        dpaa2_tools::engine::plan_admission(&compiled.plan, &staged)
            .expect("admission judges the operand");
    assert!(
        admission.verdict.is_ok(),
        "the operator-staged board admits every drawn budget: {:?}",
        admission.verdict
    );
    assert!(
        dpbp_draw(&admission) >= 1,
        "the intent draws at least one dpbp (D >= 1)"
    );

    // The shapes the suite's step-1 grep keys on: the admitted overall header and a `dpbp draw=`
    // row carrying headroom and the [admitted] marker, with F > D (the suite's precondition).
    let table = dpaa2_tools::render::render_admission(&admission);
    assert!(
        table
            .lines()
            .any(|l| l.starts_with("admission (") && l.ends_with(") [admitted]:")),
        "the admitted-verdict header the suite greps for is present:\n{table}"
    );
    let dpbp_row = table
        .lines()
        .find(|l| l.trim_start().starts_with("dpbp draw="))
        .unwrap_or_else(|| panic!("a dpbp budget row is rendered:\n{table}"));
    assert!(
        dpbp_row.contains(" headroom=") && dpbp_row.trim_end().ends_with("[admitted]"),
        "the dpbp budget row carries headroom and the [admitted] marker: {dpbp_row:?}"
    );
}

/// The dpcon MC-global row joins the face from a `Counted` dpcon ceiling (V-DPCON-2; bead
/// dpaa2-controlplane-qry): an inventory minting `swpch.2wq` free 1 yields a `(Dpcon, 1)`
/// global row, the pool grow prices that same live free (the pending dpcon create is capped
/// at 1, the bp dual-service precedent), and the row renders in the generic `mc-global`
/// voice. Test-local inventory: `ref_inventory` mirrors the model's `REF_INVENTORY`, whose
/// dpcon ceiling stays Unknown.
#[test]
fn a_counted_dpcon_ceiling_joins_the_global_row_in_the_face() {
    let compiled = compile_operand("intent-overcommit.toml");
    let mut inventory = ref_inventory(CPUS);
    inventory
        .ceilings
        .insert(Family::Dpcon, Ceiling::Counted(1));
    let mc = FakeBackend::new().with_inventory(inventory);
    let (admission, _drift, _switches) = dpaa2_tools::engine::plan_admission(&compiled.plan, &mc)
        .expect("admission judges the operand");

    assert!(
        admission.face.globals.contains(&GlobalBudget {
            family: Family::Dpcon,
            free: 1,
        }),
        "the dpcon global row is in the face: {:?}",
        admission.face.globals
    );
    assert_eq!(admission.draw.pool.get(&Family::Dpcon), Some(&1));
    let table = dpaa2_tools::render::render_admission(&admission);
    // Was draw=1 [admitted]: the global row now also prices the remote child's 6 dpcon creates
    // beside the capped root grow 1 (results/V-ROLLBACK-1-rev6: a root-only draw undercounts).
    assert!(
        table
            .lines()
            .any(|l| l.trim_start() == "mc-global dpcon draw=7 headroom=1 [refused]"),
        "the dpcon global row renders generically:\n{table}"
    );
}

/// The MC-global bp draw sums every dpbp create leg (plan-rollback design D2: a create draws
/// the global row wherever it lands). Evidence results/V-ROLLBACK-1-rev6: the dry-run rendered
/// `mc-global dpbp draw=2 headroom=4 [admitted]`, yet the live ensure drew 4 units — the root
/// grow (2) plus the child-population dpbp creates (2) — and zeroed the row. Fresh board: the
/// child is not created yet, so its whole derived requirement is pending.
#[test]
fn the_global_bp_draw_sums_the_root_grow_and_the_child_population() {
    let compiled = compile_operand("intent-overcommit.toml");
    let child_dpbp = compiled
        .plan
        .objects
        .iter()
        .filter(|o| {
            o.key().family == Family::Dpbp
                && matches!(o.container(), Container::Child(t) if t.as_str() == "remote")
        })
        .count();
    assert_eq!(child_dpbp, 2, "the remote child carries two dpbp creates");

    let mut inventory = ref_inventory(CPUS);
    inventory.ceilings.insert(Family::Dpbp, Ceiling::Counted(4));
    let mc = FakeBackend::new().with_inventory(inventory.clone());
    let (admission, _drift, _switches) = dpaa2_tools::engine::plan_admission(&compiled.plan, &mc)
        .expect("admission judges the operand");
    assert_eq!(
        admission.draw.pool.get(&Family::Dpbp),
        Some(&2),
        "root census draw is the root grow alone"
    );
    assert_eq!(
        admission.draw.global.get(&Family::Dpbp),
        Some(&4),
        "global draw = root grow 2 + child 2"
    );
    let table = dpaa2_tools::render::render_admission(&admission);
    assert!(
        table
            .lines()
            .any(|l| l.trim_start() == "mc-global dpbp draw=4 headroom=4 [admitted]"),
        "the rev-6 row now states the real draw:\n{table}"
    );

    // One unit short of the summed draw refuses on the global row (it admitted at draw 2 before).
    inventory.ceilings.insert(Family::Dpbp, Ceiling::Counted(3));
    let mc = FakeBackend::new().with_inventory(inventory);
    let (admission, _drift, _switches) = dpaa2_tools::engine::plan_admission(&compiled.plan, &mc)
        .expect("admission judges the operand");
    assert!(
        admission
            .verdict
            .as_ref()
            .expect_err("global free 3 cannot cover the summed draw 4")
            .contains(&AdmissionRefusal::GlobalPool {
                family: Family::Dpbp,
                draw: 4,
                headroom: 3,
            }),
        "{:?}",
        admission.verdict
    );
}

/// Aged board (bd aged-board-fixture-rule): root already holds 60 standing dpbp and the child
/// exists holding one of its two, while the live bp free reads 2 — free != ceiling - population.
/// The global draw is root grow 2 + the child's remaining 1 = 3, refused at the live free 2.
#[test]
fn an_aged_board_sums_the_child_remainder_against_the_live_global_free() {
    let compiled = compile_operand("intent-overcommit.toml");
    let mut inventory = ref_inventory(CPUS);
    inventory.ceilings.insert(Family::Dpbp, Ceiling::Counted(2));
    let child = DprcId::new(2);
    let mut mc = FakeBackend::new().with_inventory(inventory).with_container(
        child,
        ObservedContainer {
            state: ContainerState::Created,
            options: Options::DEFAULT,
            label: ConstructName::from("remote"),
            placement: Container::Child("remote".into()),
            residents: BTreeMap::new(),
        },
    );
    // 60 foreign standing dpbp in root (drawn, not free) and one managed dpbp in the child.
    for ordinal in 0..60 {
        mc = mc.with_pool_object(
            DprcId::ROOT,
            ObservedPoolObject {
                object: ObjectRef::new(Family::Dpbp, ordinal),
                label: RawLabel::from("foreign"),
                plugged: true,
                drawn: true,
            },
        );
    }
    mc = mc.with_pool_object(
        child,
        ObservedPoolObject {
            object: ObjectRef::new(Family::Dpbp, 100),
            label: RawLabel::from("remote"),
            plugged: true,
            drawn: false,
        },
    );
    let (admission, _drift, _switches) = dpaa2_tools::engine::plan_admission(&compiled.plan, &mc)
        .expect("admission judges the operand");
    assert_eq!(admission.draw.global.get(&Family::Dpbp), Some(&3));
    assert!(
        admission
            .verdict
            .as_ref()
            .expect_err("summed draw 3 exceeds the live global free 2")
            .contains(&AdmissionRefusal::GlobalPool {
                family: Family::Dpbp,
                draw: 3,
                headroom: 2,
            }),
        "{:?}",
        admission.verdict
    );
}

#[test]
fn the_compiled_plan_stages_the_kernel_companions_in_root_and_the_tenant_in_a_child() {
    let compiled = compile_operand("intent-overcommit.toml");
    let objects = &compiled.plan.objects;

    // The kernel port's dpbp companion lands in ROOT: on unwind this is grow-only reboot-named
    // residue (ADR-0020), the `  residue: ` line the suite grades.
    assert!(
        objects.iter().any(|o| o.key().family == Family::Dpbp
            && *o.container() == Container::Root
            && o.key().tenant.is_kernel()),
        "a kernel-owned dpbp companion is staged in the root container:\n{objects:#?}"
    );

    // The remote tenant's dpni lands in its own CHILD container (RemoteOwned, VFIO).
    assert!(
        objects.iter().any(|o| o.key().family == Family::Dpni
            && matches!(o.container(), Container::Child(t) if t.as_str() == "remote")),
        "the remote tenant's dpni is staged in its child container:\n{objects:#?}"
    );

    // The remote tenant's dpbp companion lands in the SAME child container: this is the
    // child-population dpbp create the suite drains out from under (the drained verb), distinct
    // from the root residue above.
    assert!(
        objects.iter().any(|o| o.key().family == Family::Dpbp
            && matches!(o.container(), Container::Child(t) if t.as_str() == "remote")),
        "the remote tenant's dpbp companion is staged in its child container:\n{objects:#?}"
    );
}

// The suite's grep strings, copied verbatim from models/board/V-ROLLBACK-1/V-ROLLBACK-1.sh, so a
// drift on EITHER the renderer side or the suite side breaks the tests that assert them.
const DRY_RUN_POLICY: &str = "on failure: rollback";
const OVERCOMMIT_CLASS: &str =
    "refused: overcommit — admission passed, but the resource budget was exhausted mid-run";
const UNWOUND_PREFIX: &str = "  unwound: ";
const RESIDUE_PREFIX: &str = "  residue: ";
const REAPPLY_CLOSE: &str = "re-apply refuses until headroom returns.";
// Step 1 greps the admitted header and seds the census row.
const STEP1_ADMITTED_GREP: &str = r"admission (.*) \[admitted\]:";
const CENSUS_ROW_SHAPE: &str = "dpbp draw=";
// Step 1 (rev 4) also parses the MC-global bp row; its sed keys on this shape.
const GLOBAL_ROW_SHAPE: &str = "mc-global dpbp draw=";
// Step 4 (rev 4) greps the global-budget planning-time refusal in this voice.
const STEP4_GLOBAL_GREP: &str =
    "refused: mc-global pool dpbp draw [0-9]+ exceeds global free headroom [0-9]+";
const STEP4_GLOBAL_REFUSAL: &str =
    "refused: mc-global pool dpbp draw 2 exceeds global free headroom 0";

#[test]
fn the_suite_grep_strings_re_derive_from_the_shipped_renderers() {
    // Step 1 previews the default (rollback) policy; the dry-run greps this line.
    let policy = dpaa2_tools::render::render_failure_policy(FailurePolicy::Rollback);
    assert!(
        policy.contains(DRY_RUN_POLICY),
        "the rollback policy preview carries the dry-run grep string: {policy:?}"
    );

    // Step 2 renders the mid-run 0x8 overcommit under rollback: the class line, at least one
    // unwound record, the typed root-population residue, and the re-apply closing sentence.
    let report = RollbackReport {
        unwound: vec![ActuationRecord::DpniCreated {
            dpni: DpniId::new(7),
            container: Some(DprcId::new(2)),
        }],
        residue: vec![Residue::RootPopulation {
            object: ObjectRef::new(Family::Dpbp, 1),
        }],
        unreversed: vec![],
    };
    let failure = Error::McStatus { status: 0x8 };
    let text = dpaa2_tools::render::render_failure_disposition(
        &failure,
        &FailureDisposition::RolledBack(report),
    );

    for needle in [
        OVERCOMMIT_CLASS,
        UNWOUND_PREFIX,
        RESIDUE_PREFIX,
        REAPPLY_CLOSE,
    ] {
        assert!(
            text.contains(needle),
            "the overcommit rollback report carries the suite grep string {needle:?}:\n{text}"
        );
    }

    // A proven GlobalBudget bp row renders beside the census row (plan-rollback design D7).
    let global_adm = Admission {
        face: CapacityFace {
            pools: vec![PoolBudget {
                family: Family::Dpbp,
                headroom: PoolHeadroom::Free(5),
            }],
            globals: vec![GlobalBudget {
                family: Family::Dpbp,
                free: 1,
            }],
            fdb: FdbBudget {
                bracket: Ceiling::Unknown,
                draw: 0,
            },
        },
        draw: GrossDraw {
            pool: BTreeMap::from([(Family::Dpbp, 2)]),
            fdb: 0,
            global: BTreeMap::from([(Family::Dpbp, 2)]),
        },
        verdict: Err(vec![AdmissionRefusal::GlobalPool {
            family: Family::Dpbp,
            draw: 2,
            headroom: 1,
        }]),
    };
    let table = dpaa2_tools::render::render_admission(&global_adm);
    assert!(
        table
            .lines()
            .any(|l| l.trim_start().starts_with(GLOBAL_ROW_SHAPE) && l.contains(" headroom=")),
        "the mc-global dpbp row shape the suite's step-1 sed keys on is rendered:\n{table}"
    );

    // The step-4 line re-derives from render_admission_refusal on a dpbp GlobalPool refusal.
    let refusal = dpaa2_tools::render::render_admission_refusal(&[AdmissionRefusal::GlobalPool {
        family: Family::Dpbp,
        draw: 2,
        headroom: 0,
    }]);
    assert!(
        refusal.contains(STEP4_GLOBAL_REFUSAL),
        "the global-budget refusal voice carries the suite's step-4 grep string {STEP4_GLOBAL_REFUSAL:?}:\n{refusal}"
    );
}

/// Rev-9 step-4 pins (results/V-ROLLBACK-1-rev9: pool-baseline.txt `bp: 5`, pool-post.txt
/// no `bp:` row, pool-teardown.txt `bp: 3`; step-4-err.txt warned `UnknownCeiling` on Dpbp
/// and dispatched). A drained row the listing drops decodes as global free 0 (ADR-0011
/// decision 1), so the re-run refuses at admission on the bp row instead of dispatching.
fn rev9_drained(mc: &FakeBackend) -> Vec<AdmissionRefusal> {
    let compiled = compile_operand("intent-overcommit.toml");
    let (admission, _drift, _switches) = dpaa2_tools::engine::plan_admission(&compiled.plan, mc)
        .expect("admission judges the operand");
    admission.verdict.expect_err("the drained bp row refuses")
}

fn rev9_inventory() -> dpaa2_api::core::inventory::Inventory {
    let mut inventory = ref_inventory(CPUS);
    inventory.ceilings.insert(Family::Dpbp, Ceiling::Counted(0));
    inventory
}

/// Fresh census: zero free caps the root grow at 0 (`pool_lifecycle` "zero free ⇒ create 0"),
/// so the child's 2 creates are the draw the drained row refuses.
#[test]
fn the_rev9_rerun_refuses_on_the_drained_bp_row() {
    let refusals = rev9_drained(&FakeBackend::new().with_inventory(rev9_inventory()));
    assert!(
        refusals.contains(&AdmissionRefusal::GlobalPool {
            family: Family::Dpbp,
            draw: 2,
            headroom: 0,
        }),
        "{refusals:?}"
    );
}

/// Aged board (bd aged-board-fixture-rule), the rev-9 step-4 root as step-3-show-dprc1.txt
/// lists it: 59 DPL-born unplugged dpbp the census counts free and the two kernel dpbp the
/// step-2 run left as residue, while the live global free is 0. Only the child's 2 remain.
#[test]
fn an_aged_rev9_board_refuses_the_child_draw_on_the_drained_bp_row() {
    let mut mc = FakeBackend::new().with_inventory(rev9_inventory());
    for ordinal in 0..61 {
        let kernel = ordinal >= 59;
        mc = mc.with_pool_object(
            DprcId::ROOT,
            ObservedPoolObject {
                object: ObjectRef::new(Family::Dpbp, ordinal),
                label: RawLabel::from(if kernel { "kernel" } else { "" }),
                plugged: kernel,
                drawn: kernel,
            },
        );
    }
    let refusals = rev9_drained(&mc);
    assert!(
        refusals.contains(&AdmissionRefusal::GlobalPool {
            family: Family::Dpbp,
            draw: 2,
            headroom: 0,
        }),
        "{refusals:?}"
    );
}

/// A board fixture parsed verbatim from a rev-10 sitting capture pair: the MC-global listing
/// decoded by the backends' own `ceiling_of`, and the root `dprc show` rows as the census
/// (the shim never reads the draw, so every row is undrawn).
fn rev10_board(show: &str, pools: &str) -> FakeBackend {
    let listing = dpaa2_mc::parse::parse_resources(pools);
    let mut inventory = ref_inventory(CPUS);
    for (family, ceiling) in &mut inventory.ceilings {
        *ceiling = dpaa2_mc::ceiling_of(*family, &listing);
    }
    let mut mc = FakeBackend::new().with_inventory(inventory);
    for row in dpaa2_mc::parse::parse_dprc_rows(show) {
        if matches!(
            row.family,
            Family::Dpbp | Family::Dpcon | Family::Dpmcp | Family::Dpio
        ) {
            mc = mc.with_pool_object(
                DprcId::ROOT,
                ObservedPoolObject {
                    object: ObjectRef::new(row.family, row.num),
                    label: RawLabel::from(row.label.as_str()),
                    plugged: row.plugged,
                    drawn: false,
                },
            );
        }
    }
    mc
}

/// The committed operand, parsed but not compiled: the pipeline compiles it on the board.
fn operand() -> Intent {
    let toml = std::fs::read_to_string(format!(
        "{}/../../models/board/V-ROLLBACK-1/intent-overcommit.toml",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("read the operand");
    dpaa2_config::parse_str(&toml).expect("parse the operand")
}

/// Step-1 preflight through the CLI's own stages (compile on the live inventory, then
/// admission): the rev-10 staged board admits and renders the rows the suite seds, with drain
/// room on both ledgers (results/V-ROLLBACK-1-rev10 step-0-show-dprc1.txt, pool-baseline.txt).
#[test]
fn the_rev10_step1_dry_run_admits_with_drain_room_on_both_ledgers() {
    let mc = rev10_board(
        include_str!("../../../models/board/V-ROLLBACK-1/record/step-0-show-dprc1.txt"),
        include_str!("../../../models/board/V-ROLLBACK-1/record/pool-baseline.txt"),
    );
    let (_intent, compiled) = dpaa2_tools::compile_on_board(&mc, operand())
        .expect("the board reads")
        .unwrap_or_else(|refusal| panic!("step 1 compiles on the staged board:\n{refusal}"));
    let (admission, _drift, _switches) =
        dpaa2_tools::engine::plan_admission(&compiled.plan, &mc).expect("admission judges");
    let text = format!(
        "{}{}",
        dpaa2_tools::render::render_admission(&admission),
        dpaa2_tools::render::render_failure_policy(FailurePolicy::Rollback)
    );
    assert_step_greps(1, &text);
    // The suite's seds: D and F from the first census row, G from the global row.
    let numbers = |shape: &str| -> (i64, i64) {
        let line = text
            .lines()
            .map(str::trim_start)
            .find(|l| l.starts_with(shape))
            .unwrap_or_else(|| panic!("a {shape:?} row:\n{text}"));
        let field = |key: &str| -> i64 {
            line.split_whitespace()
                .find_map(|t| t.strip_prefix(key))
                .and_then(|n| n.parse().ok())
                .unwrap_or_else(|| panic!("{key} in {line:?}"))
        };
        (field("draw="), field("headroom="))
    };
    let (d, f) = numbers(CENSUS_ROW_SHAPE);
    let (_, g) = numbers(GLOBAL_ROW_SHAPE);
    assert_eq!(
        (d, f, g),
        (2, 59, 5),
        "the rev-10 step-1 row values:\n{text}"
    );
}

/// Step-4 preflight, the acceptance head: the drained board (pool-post.txt drops the `bp` row;
/// step-3-show-dprc1.txt is the census) passes compile and refuses at admission in the suite's
/// global-budget voice through `ensure`'s own gate (results/V-ROLLBACK-1-rev10 step-4-out.txt
/// printed a compile refusal instead).
#[test]
fn the_rev10_step4_rerun_refuses_at_admission_in_the_global_voice() {
    let mc = rev10_board(
        include_str!("../../../models/board/V-ROLLBACK-1/record/step-3-show-dprc1.txt"),
        include_str!("../../../models/board/V-ROLLBACK-1/record/pool-post.txt"),
    );
    let refusal = dpaa2_tools::ensure_gate(&mc, operand())
        .expect("the board reads")
        .expect_err("step 4 refuses before any verb");
    assert!(!refusal.contains("compilation refused"), "{refusal}");
    assert!(
        refusal.lines().any(|l| l == STEP4_GLOBAL_REFUSAL),
        "{refusal}"
    );
    assert_step_greps(4, &refusal);
}

/// Fixpoint (repo rule 6) on an aged board: every derived pool object of the operand already
/// stands, while the live bp free reads 1 against a plan total of 4 dpbp — free != ceiling −
/// population. Rule 10 checks static brackets only (V-CEIL-1), so the converged intent still
/// compiles on the board and re-admits with nothing left to draw.
#[test]
fn a_converged_operand_re_admits_though_live_bp_free_is_below_its_total() {
    let mut inventory = ref_inventory(CPUS);
    inventory.ceilings.insert(Family::Dpbp, Ceiling::Counted(1));
    let compiled = compile_operand("intent-overcommit.toml");
    let child = DprcId::new(2);
    let mut mc = FakeBackend::new().with_inventory(inventory).with_container(
        child,
        ObservedContainer {
            state: ContainerState::Created,
            options: Options::DEFAULT,
            label: ConstructName::from("remote"),
            placement: Container::Child("remote".into()),
            residents: BTreeMap::new(),
        },
    );
    for (ordinal, o) in (0u32..).zip(compiled.plan.objects.iter()) {
        let family = o.key().family;
        if !matches!(
            family,
            Family::Dpbp | Family::Dpcon | Family::Dpmcp | Family::Dpio
        ) {
            continue;
        }
        let at = match o.container() {
            Container::Child(_) => child,
            Container::Root => DprcId::ROOT,
        };
        mc = mc.with_pool_object(
            at,
            ObservedPoolObject {
                object: ObjectRef::new(family, ordinal),
                label: RawLabel::from(o.key().tenant.as_str()),
                plugged: true,
                drawn: true,
            },
        );
    }
    let (_intent, recompiled) = dpaa2_tools::compile_on_board(&mc, operand())
        .expect("the board reads")
        .unwrap_or_else(|refusal| panic!("the converged intent compiles:\n{refusal}"));
    let (admission, _drift, _switches) =
        dpaa2_tools::engine::plan_admission(&recompiled.plan, &mc).expect("admission judges");
    assert!(admission.verdict.is_ok(), "{:?}", admission.verdict);
    assert_eq!(admission.draw, GrossDraw::default(), "nothing left to draw");
}

// ---- sitting vacuity: every suite PASS grep is preflighted or named live-only ----

/// The suite's PASS greps a preflight replays, keyed by step: each step's preflight runs
/// [`assert_step_greps`] over its rendered output, so an entry here is consumed structurally.
const PREFLIGHT_GREPS: [(u32, &str); 3] = [
    (1, DRY_RUN_POLICY),
    (1, STEP1_ADMITTED_GREP),
    (4, STEP4_GLOBAL_GREP),
];

/// The suite's PASS greps no offline fixture can witness, each with its reason.
const LIVE_ONLY: [(u32, &str, &str); 4] = [
    (
        2,
        OVERCOMMIT_CLASS,
        "the mid-run refusal needs the writer to win the drain race live",
    ),
    (
        2,
        "^  unwound: ",
        "the unwind follows the live mid-run refusal",
    ),
    (
        2,
        REAPPLY_CLOSE,
        "the closing sentence follows the live mid-run refusal",
    ),
    (
        2,
        "^  residue: ",
        "residue is the live run's plugged root grow",
    ),
];

/// Asserts every preflighted suite grep of `step` matches a line of `text`.
fn assert_step_greps(step: u32, text: &str) {
    for (_, pattern) in PREFLIGHT_GREPS.iter().filter(|(s, _)| *s == step) {
        assert!(
            text.lines().any(|l| grep_matches(pattern, l)),
            "step {step} grep {pattern:?} misses the preflight output:\n{text}"
        );
    }
}

enum GrepTok {
    Lit(char),
    AnyRun,
    DigitRun,
}

/// An unanchored line match for the regex subset the suite's preflighted greps use: literals,
/// `\x` escapes, a leading `^`, `.*` and `[0-9]+`. Anything else panics, so a suite edit that
/// outgrows the subset fails loudly instead of matching vacuously.
fn grep_matches(pattern: &str, line: &str) -> bool {
    fn at(toks: &[GrepTok], s: &str) -> bool {
        let boundaries = |s: &str| {
            (0..=s.len())
                .filter(|i| s.is_char_boundary(*i))
                .collect::<Vec<_>>()
        };
        match toks.split_first() {
            None => true,
            Some((GrepTok::Lit(c), rest)) => s.strip_prefix(*c).is_some_and(|t| at(rest, t)),
            Some((GrepTok::AnyRun, rest)) => boundaries(s).into_iter().any(|i| at(rest, &s[i..])),
            Some((GrepTok::DigitRun, rest)) => {
                let n = s.bytes().take_while(u8::is_ascii_digit).count();
                (1..=n).any(|k| at(rest, &s[k..]))
            }
        }
    }
    let (anchored, body) = pattern
        .strip_prefix('^')
        .map_or((false, pattern), |b| (true, b));
    let mut toks = Vec::new();
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => toks.push(GrepTok::Lit(chars.next().expect("a dangling escape"))),
            '.' if chars.next_if_eq(&'*').is_some() => toks.push(GrepTok::AnyRun),
            '[' => {
                let class: String = chars.by_ref().take(5).collect();
                assert_eq!(class, "0-9]+", "unsupported class in {pattern:?}");
                toks.push(GrepTok::DigitRun);
            }
            '.' | '*' | '+' | '?' | '|' | '{' | '$' => panic!("unsupported {c:?} in {pattern:?}"),
            c => toks.push(GrepTok::Lit(c)),
        }
    }
    if anchored {
        at(&toks, line)
    } else {
        (0..=line.len())
            .filter(|i| line.is_char_boundary(*i))
            .any(|i| at(&toks, &line[i..]))
    }
}

/// Every `grep -q…` the suite runs against a step's output, as `(step, pattern)`: the quoted
/// arguments between `grep` and the `"$RESULTS/step-N-out.txt"` target (single or double
/// quotes, one or several `-e`). The writer's own error greps target `$WERR`, not a step.
fn suite_step_greps() -> Vec<(u32, String)> {
    const SUITE: &str = include_str!("../../../models/board/V-ROLLBACK-1/V-ROLLBACK-1.sh");
    let mut greps = Vec::new();
    for line in SUITE.lines() {
        let mut rest = line;
        while let Some(at) = rest.find("grep -q") {
            let tail = &rest[at..];
            let Some(target) = tail.find("\"$RESULTS/step-") else {
                break;
            };
            let step: u32 = tail[target + "\"$RESULTS/step-".len()..]
                .split('-')
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or_else(|| panic!("a step number in {line:?}"));
            let mut args = &tail[..target];
            while let Some(open) = args.find(['\'', '"']) {
                let quote = &args[open..=open];
                let close = args[open + 1..]
                    .find(quote)
                    .unwrap_or_else(|| panic!("an unclosed quote in {line:?}"));
                greps.push((step, args[open + 1..open + 1 + close].to_owned()));
                args = &args[open + close + 2..];
            }
            rest = &tail[target..];
        }
    }
    greps
}

/// The suite's greps and the Rust side close the loop: a new suite grep with neither a
/// preflight nor a live-only reason fails here, and so does an entry naming a grep the suite
/// no longer runs (models/board/README.md "Sitting vacuity").
#[test]
fn every_suite_grep_is_preflighted_or_named_live_only() {
    let suite = suite_step_greps();
    assert!(!suite.is_empty(), "the extraction found the suite's greps");
    let named: Vec<(u32, &str)> = PREFLIGHT_GREPS
        .iter()
        .copied()
        .chain(LIVE_ONLY.iter().map(|(s, p, _)| (*s, *p)))
        .collect();
    for (step, pattern) in &suite {
        assert!(
            named.contains(&(*step, pattern.as_str())),
            "step {step} grep {pattern:?} has neither a preflight nor a live-only reason"
        );
    }
    for (step, pattern) in &named {
        assert!(
            suite.iter().any(|(s, p)| s == step && p == pattern),
            "step {step} entry {pattern:?} names a grep the suite no longer runs"
        );
    }
}
