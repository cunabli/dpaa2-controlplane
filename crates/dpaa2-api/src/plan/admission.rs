//! The gross draw derivation and the admission verdict — the pure judgment the engine
//! runs after `compile` and before dispatch (ADR-0023 design D5/D8; ADR-0011). The Rust
//! twin of the `pipeline.qnt` `grossPoolDraw`/`grossFdbDraw` folds and the `admit` action.
//!
//! Pure and stateless: [`GrossDraw::from_pending`] folds the per-family pending counts — the
//! creates the run's passes would actually dispatch, so the Rust basis equals the model's
//! `pending` fold (ADR-0023 design D8) — routing each family through the one draw source
//! [`TABLE`], never a second match over families. An already-converged object draws nothing,
//! so admission admits the fixpoint its own convergence produced. [`admit`] holds no
//! reservation; the board stays the only ledger and dispatch truth stays re-observation
//! (ADR-0023 design D7). Same face + same draw yield an identical verdict (the spec scenario
//! "Refusals are stable").

use std::collections::BTreeMap;

use crate::core::family::Family;
use crate::plan::capacity::{CapacityFace, PoolHeadroom};
use crate::plan::dispatch::{Disposition, DrawKind, TABLE};

/// An intent's gross draw against the two budgets (ADR-0023 design D8): the pending creates
/// counted, already-converged objects and planned frees not counted — a teardown is a
/// reconcile transition, never a draw here. The pool draw is per family so dpio (spent,
/// non-reclaimable) separates from the reclaimable trio at admission.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GrossDraw {
    /// Per-pool-family draw — the count of planned [`DrawKind::PoolDraw`] creates keyed by
    /// family (dpbp/dpio/dpcon/dpmcp; ADR-0011).
    pub pool: BTreeMap<Family, i64>,
    /// The dpsw FDB draw — the count of planned [`DrawKind::FdbDraw`] creates (V-DPSW-2).
    /// The model's port-wire `+1` (`pipeline.qnt` `grossFdbDraw` `WANT_PORT`) is an edge, not
    /// a dispatch-classified create, so it stays a dispatch-time re-observation (ADR-0023 design D7/D9).
    pub fdb: i64,
    /// Per-row MC-global draw — the planned creates keyed by the global row they draw through
    /// `GLOBAL_ROW_OF`, so a dpdmux create lands on the bp row (V-DPDMUX-3 rev 1; ADR-0011).
    pub global: BTreeMap<Family, i64>,
}

/// The MC-global row each drawing family's create draws (ADR-0011; plan-rollback design D2):
/// dpbp and dpcon draw their own rows (V-CEIL-1, V-DPCON-2); dpdmux draws the bp row, one per
/// create and returned on destroy (V-DPDMUX-3 rev 1). The twin of `pipeline.qnt` `GLOBAL_ROWS`.
const GLOBAL_ROW_OF: [(Family, Family); 3] = [
    (Family::Dpbp, Family::Dpbp),
    (Family::Dpcon, Family::Dpcon),
    (Family::Dpdmux, Family::Dpbp),
];

/// A typed admission refusal — data only, operator terms, no law IDs (ADR-0023 design D5;
/// ADR-0013 vocabulary). A sibling of [`crate::intent::refuse::Refusal`], kept apart so
/// `compile` stays untouched: admission is a separate pure judgment over `(Compiled, face)`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum AdmissionRefusal {
    /// A pool family's draw exceeds its observed reclaimable free headroom.
    Pool {
        /// The pool family budget overdrawn.
        family: Family,
        /// The gross draw on that family.
        draw: i64,
        /// The observed free headroom it exceeded.
        headroom: i64,
    },
    /// A global row's draw exceeds the observed MC-global free row — the second ledger a
    /// hardware-side drain empties though the census shows headroom (plan-rollback design D2;
    /// V-ROLLBACK-1 rev 3). Keyed by ROW family: a dpdmux-caused overdraw names the bp row it
    /// shares with dpbp (V-DPDMUX-3 rev 1).
    GlobalPool {
        /// The row family whose MC-global row the draw overran.
        family: Family,
        /// The gross draw on that row, summed over every family drawing it.
        draw: i64,
        /// The observed MC-global free headroom it exceeded.
        headroom: i64,
    },
    /// The dpsw FDB draw exceeds the observed V-DPSW-2 bracket free headroom.
    Fdb {
        /// The gross FDB draw.
        draw: i64,
        /// The observed free headroom it exceeded.
        headroom: i64,
    },
}

impl GrossDraw {
    /// Folds the per-family pending creates into the draw (ADR-0023 design D8), routing each
    /// family's count through the one draw source [`TABLE`] by [`Family`] — the Rust twin of
    /// the model's `grossPoolDraw`/`grossFdbDraw` fold over `pending`. The caller supplies the
    /// pending counts from the passes' own convergence reads (the creates the run would
    /// dispatch), so a converged object contributes nothing. A family routed to
    /// `PlainCreate`/`NoCreate` draws nothing budgeted; an `Unimplemented` family draws nothing
    /// (it refuses whole at dispatch, task 3.x). Non-positive counts are skipped.
    #[must_use]
    pub fn from_pending(pending: &BTreeMap<Family, i64>) -> Self {
        let mut draw = Self::default();
        for (&family, &count) in pending {
            if count <= 0 {
                continue;
            }
            if let Some(Disposition::Execute { draw: kind, .. }) =
                TABLE.iter().find(|(f, _)| *f == family).map(|(_, d)| *d)
            {
                match kind {
                    DrawKind::PoolDraw => *draw.pool.entry(family).or_insert(0) += count,
                    DrawKind::FdbDraw => draw.fdb += count,
                    DrawKind::PlainCreate | DrawKind::NoCreate => {}
                }
            }
            draw.add_global(family, count);
        }
        draw
    }

    /// Adds the creates the child-population leg dispatches inside child containers to the
    /// MC-global rows only: a create draws the global row wherever it lands, but never the
    /// root census (plan-rollback design D2). Without it the stated bp draw undercounts the
    /// live one (V-ROLLBACK-1 rev 6: stated 2, drawn 4). Non-positive counts are skipped.
    #[must_use]
    pub fn with_child_creates(mut self, pending: &BTreeMap<Family, i64>) -> Self {
        for (&family, &count) in pending {
            if count > 0 {
                self.add_global(family, count);
            }
        }
        self
    }

    /// Routes `count` creates of `family` onto the MC-global row it draws, if any (`GLOBAL_ROW_OF`).
    fn add_global(&mut self, family: Family, count: i64) {
        if let Some(&(_, row)) = GLOBAL_ROW_OF.iter().find(|(f, _)| *f == family) {
            *self.global.entry(row).or_insert(0) += count;
        }
    }
}

/// The admission verdict (ADR-0023 design D5/D8): the complete set of budgets the gross draw
/// overdraws, else admit. A per-family draw is judged against two independent ledgers
/// (plan-rollback design D2; V-ROLLBACK-1 rev 3): the per-container census pool row and the
/// MC-global free row (bp and dpcon). A reclaimable census row ([`PoolHeadroom::Free`]) refuses
/// when the draw exceeds it; dpio's spent row ([`PoolHeadroom::Spent`], ADR-0003 §7
/// non-reclaimable) and an unobserved family carry no free count, so their draws take the
/// refusal-free path (the spec's "a budget row joins only with the change that proves its
/// observation"). The global ledger is the same: a family with a `globals` row refuses when the
/// draw exceeds its free count, a family with none takes the refusal-free path. Both ledgers can
/// refuse one family — the verdict is the complete set. An Unknown FDB bracket (`free() == None`)
/// admits, never refuses (ADR-0011 warn-on-unknown; the warn rides `compile`'s
/// `Warning::UnknownCeiling` for dpsw). Deterministic: the refusal set is sorted before return,
/// so repeated calls are byte-identical.
///
/// # Errors
///
/// Returns the complete, sorted set of [`AdmissionRefusal`]s the gross draw triggered.
pub fn admit(face: &CapacityFace, draw: &GrossDraw) -> Result<(), Vec<AdmissionRefusal>> {
    let mut refusals = Vec::new();
    for (&family, &d) in &draw.pool {
        if d <= 0 {
            continue;
        }
        if let Some(PoolHeadroom::Free(n)) = face
            .pools
            .iter()
            .find(|p| p.family == family)
            .map(|p| p.headroom)
            && d > n
        {
            refusals.push(AdmissionRefusal::Pool {
                family,
                draw: d,
                headroom: n,
            });
        }
    }
    for (&family, &d) in &draw.global {
        if d <= 0 {
            continue;
        }
        if let Some(free) = face
            .globals
            .iter()
            .find(|g| g.family == family)
            .map(|g| g.free)
            && d > free
        {
            refusals.push(AdmissionRefusal::GlobalPool {
                family,
                draw: d,
                headroom: free,
            });
        }
    }
    if draw.fdb > 0
        && let Some(n) = face.fdb.free()
        && draw.fdb > n
    {
        refusals.push(AdmissionRefusal::Fdb {
            draw: draw.fdb,
            headroom: n,
        });
    }
    if refusals.is_empty() {
        Ok(())
    } else {
        refusals.sort();
        Err(refusals)
    }
}

#[cfg(test)]
mod tests {
    //! Admission is a pure judgment of the gross draw against the face (ADR-0023 design D5/D8):
    //! a pool over-draw refuses naming budget/draw/headroom, an FDB over-draw refuses, an
    //! Unknown bracket admits (ADR-0011), a fitting plan admits, and the verdict is identical
    //! across repeated calls (the spec scenario "Refusals are stable").

    use super::*;
    use crate::core::inventory::Ceiling;
    use crate::plan::capacity::{FdbBudget, GlobalBudget, PoolBudget};

    fn draw(dpbp: i64, dpsw: i64) -> GrossDraw {
        let mut pending = BTreeMap::new();
        if dpbp != 0 {
            pending.insert(Family::Dpbp, dpbp);
        }
        if dpsw != 0 {
            pending.insert(Family::Dpsw, dpsw);
        }
        GrossDraw::from_pending(&pending)
    }

    fn face(dpbp_free: i64, fdb_bracket: Ceiling, fdb_draw: i64) -> CapacityFace {
        CapacityFace {
            pools: vec![
                PoolBudget {
                    family: Family::Dpbp,
                    headroom: PoolHeadroom::Free(dpbp_free),
                },
                PoolBudget {
                    family: Family::Dpio,
                    headroom: PoolHeadroom::Spent(16),
                },
            ],
            globals: vec![],
            fdb: FdbBudget {
                bracket: fdb_bracket,
                draw: fdb_draw,
            },
        }
    }

    fn observed(n: i64) -> Ceiling {
        Ceiling::Observed {
            n,
            provenance: "V-DPSW-2".to_owned(),
        }
    }

    // A face carrying a census dpbp free count and an MC-global bp free row (the second
    // ledger, plan-rollback design D2).
    fn face_g(dpbp_free: i64, global_bp_free: i64) -> CapacityFace {
        let mut f = face(dpbp_free, Ceiling::Unknown, 0);
        f.globals = vec![GlobalBudget {
            family: Family::Dpbp,
            free: global_bp_free,
        }];
        f
    }

    #[test]
    fn pool_over_draw_refuses_naming_budget_draw_headroom() {
        let draw = draw(2, 0);
        assert_eq!(draw.pool.get(&Family::Dpbp), Some(&2));
        let err = admit(&face(1, observed(2), 0), &draw).unwrap_err();
        assert_eq!(
            err,
            vec![AdmissionRefusal::Pool {
                family: Family::Dpbp,
                draw: 2,
                headroom: 1,
            }]
        );
    }

    #[test]
    fn fdb_over_draw_refuses_naming_budget_draw_headroom() {
        let draw = draw(0, 2);
        assert_eq!(draw.fdb, 2);
        // bracket 2 − observed draw 1 ⇒ free 1; the gross draw 2 overruns it.
        let err = admit(&face(4, observed(2), 1), &draw).unwrap_err();
        assert_eq!(
            err,
            vec![AdmissionRefusal::Fdb {
                draw: 2,
                headroom: 1,
            }]
        );
    }

    #[test]
    fn unknown_fdb_bracket_admits_never_refuses() {
        // free() == None (ADR-0011): a draw against an unobserved bracket admits, warn rides compile.
        let draw = draw(0, 3);
        assert!(admit(&face(4, Ceiling::Unknown, 0), &draw).is_ok());
    }

    #[test]
    fn a_fitting_plan_admits() {
        let draw = draw(1, 1);
        assert!(admit(&face(2, observed(2), 0), &draw).is_ok());
    }

    #[test]
    fn a_converged_draw_admits_against_zero_free() {
        // Spec scenario "A converged intent re-admits" (ADR-0023 design D8): zero pending admits at zero free.
        let draw = GrossDraw::from_pending(&BTreeMap::new());
        assert!(draw.pool.is_empty() && draw.fdb == 0);
        assert!(admit(&face(0, observed(2), 2), &draw).is_ok());
    }

    #[test]
    fn dpio_draw_takes_the_refusal_free_path() {
        // A pending dpio seat is a PoolDraw attributed to dpio, but its face row is Spent
        // (non-reclaimable; ADR-0003 §7), so it carries no free count and never refuses.
        let draw = GrossDraw::from_pending(&BTreeMap::from([(Family::Dpio, 1)]));
        assert_eq!(draw.pool.get(&Family::Dpio), Some(&1));
        assert!(admit(&face(0, Ceiling::Unknown, 0), &draw).is_ok());
    }

    #[test]
    fn exhausted_global_row_refuses_though_census_has_headroom() {
        // 9.3 verify: census bp free 4 admits, the MC-global bp row at 0 refuses the same draw
        // (the second ledger a hardware-side drain emptied; V-ROLLBACK-1 rev 3).
        let err = admit(&face_g(4, 0), &draw(2, 0)).unwrap_err();
        assert_eq!(
            err,
            vec![AdmissionRefusal::GlobalPool {
                family: Family::Dpbp,
                draw: 2,
                headroom: 0,
            }]
        );
    }

    // A face carrying a census dpcon free count and an MC-global dpcon `swpch.2wq` free row
    // (V-DPCON-2; bead dpaa2-controlplane-qry).
    fn face_dpcon(dpcon_free: i64, global_dpcon_free: i64) -> CapacityFace {
        let mut f = face(0, Ceiling::Unknown, 0);
        f.pools.push(PoolBudget {
            family: Family::Dpcon,
            headroom: PoolHeadroom::Free(dpcon_free),
        });
        f.globals = vec![GlobalBudget {
            family: Family::Dpcon,
            free: global_dpcon_free,
        }];
        f
    }

    fn dpcon_draw(n: i64) -> GrossDraw {
        GrossDraw::from_pending(&BTreeMap::from([(Family::Dpcon, n)]))
    }

    #[test]
    fn exhausted_dpcon_global_row_refuses_though_census_has_headroom() {
        // Census dpcon free 4 admits, the MC-global `swpch.2wq` row at 0 refuses the same
        // draw (V-DPCON-2: one unit per dpcon create at the fixed two-priority operand).
        let err = admit(&face_dpcon(4, 0), &dpcon_draw(2)).unwrap_err();
        assert_eq!(
            err,
            vec![AdmissionRefusal::GlobalPool {
                family: Family::Dpcon,
                draw: 2,
                headroom: 0,
            }]
        );
    }

    #[test]
    fn an_aged_board_prices_the_dpcon_global_live_free_alone() {
        // Aged board (bd aged-board-fixture-rule): the listing reads `swpch.2wq` 48 with 64
        // dpcon already standing, so free != total - population (112 - 64). The row prices
        // the live free alone: 48 creates admit, the 49th refuses at headroom 48.
        assert!(admit(&face_dpcon(64, 48), &dpcon_draw(48)).is_ok());
        assert_eq!(
            admit(&face_dpcon(64, 48), &dpcon_draw(49)).unwrap_err(),
            vec![AdmissionRefusal::GlobalPool {
                family: Family::Dpcon,
                draw: 49,
                headroom: 48,
            }]
        );
    }

    #[test]
    fn an_aged_board_prices_the_dpmcp_live_free_alone() {
        // Aged board (bd aged-board-fixture-rule; capacity-census delta, DPDMUX-I5): ceiling 64,
        // 40 standing, live free 2, not 24 — destroyed dpmcps never return portals (ADR-0011 decision 3).
        let mut f = face(0, Ceiling::Unknown, 0);
        f.pools.push(PoolBudget {
            family: Family::Dpmcp,
            headroom: PoolHeadroom::Free(2),
        });
        let dpmcp = |n| GrossDraw::from_pending(&BTreeMap::from([(Family::Dpmcp, n)]));
        assert!(admit(&f, &dpmcp(2)).is_ok());
        assert_eq!(
            admit(&f, &dpmcp(3)).unwrap_err(),
            vec![AdmissionRefusal::Pool {
                family: Family::Dpmcp,
                draw: 3,
                headroom: 2,
            }]
        );
    }

    #[test]
    fn both_ledgers_exhausted_refuse_in_one_sorted_verdict() {
        // Both the census row and the global row overdrawn ⇒ both refusals, Pool before
        // GlobalPool by the derive sort (plan-rollback design D2).
        let err = admit(&face_g(1, 0), &draw(2, 0)).unwrap_err();
        assert_eq!(
            err,
            vec![
                AdmissionRefusal::Pool {
                    family: Family::Dpbp,
                    draw: 2,
                    headroom: 1,
                },
                AdmissionRefusal::GlobalPool {
                    family: Family::Dpbp,
                    draw: 2,
                    headroom: 0,
                },
            ]
        );
    }

    #[test]
    fn a_family_with_no_global_row_never_yields_global_pool() {
        // dpio draws against a face with no global row for it: the global ledger takes the
        // refusal-free path (a budget row joins only with its proving observation).
        let draw = GrossDraw::from_pending(&BTreeMap::from([(Family::Dpio, 1)]));
        assert!(admit(&face(0, Ceiling::Unknown, 0), &draw).is_ok());
    }

    fn demux_draw(dpbp: i64, dpdmux: i64) -> GrossDraw {
        GrossDraw::from_pending(&BTreeMap::from([
            (Family::Dpbp, dpbp),
            (Family::Dpdmux, dpdmux),
        ]))
    }

    #[test]
    fn a_demux_only_plan_refuses_on_an_exhausted_bp_row_naming_the_bp_row() {
        // A dpdmux create draws the MC-global bp row (V-DPDMUX-3 rev 1), not the census pool.
        let draw = demux_draw(0, 1);
        assert!(draw.pool.is_empty());
        assert_eq!(
            admit(&face_g(4, 0), &draw).unwrap_err(),
            vec![AdmissionRefusal::GlobalPool {
                family: Family::Dpbp,
                draw: 1,
                headroom: 0,
            }]
        );
    }

    #[test]
    fn a_mixed_plan_sums_dpbp_and_dpdmux_on_the_bp_row() {
        let draw = demux_draw(1, 1);
        assert_eq!(draw.global.get(&Family::Dpbp), Some(&2));
        assert!(admit(&face_g(4, 2), &draw).is_ok());
        assert_eq!(
            admit(&face_g(4, 1), &draw).unwrap_err(),
            vec![AdmissionRefusal::GlobalPool {
                family: Family::Dpbp,
                draw: 2,
                headroom: 1,
            }]
        );
    }

    #[test]
    fn an_aged_board_prices_the_bp_global_live_free_alone() {
        // Aged board (bd aged-board-fixture-rule; ADR-0011 rev-3 law): foreign-container draws
        // drained the board-wide bp row to 1, so live free != ceiling − home population. The
        // row prices the live free alone: one demux create admits, a second refuses at 1.
        assert!(admit(&face_g(4, 1), &demux_draw(0, 1)).is_ok());
        assert_eq!(
            admit(&face_g(4, 1), &demux_draw(0, 2)).unwrap_err(),
            vec![AdmissionRefusal::GlobalPool {
                family: Family::Dpbp,
                draw: 2,
                headroom: 1,
            }]
        );
    }

    #[test]
    fn child_creates_draw_the_global_row_but_not_the_root_census() {
        // V-ROLLBACK-1 rev 6: root grow 2 + child dpbp 2 draw 4 bp units; the census sees 2.
        let draw =
            draw(2, 0).with_child_creates(&BTreeMap::from([(Family::Dpbp, 2), (Family::Dpmcp, 3)]));
        assert_eq!(draw.pool.get(&Family::Dpbp), Some(&2));
        assert_eq!(draw.global.get(&Family::Dpbp), Some(&4));
        assert!(!draw.global.contains_key(&Family::Dpmcp));
        assert!(admit(&face_g(2, 4), &draw).is_ok());
        assert_eq!(
            admit(&face_g(2, 3), &draw).unwrap_err(),
            vec![AdmissionRefusal::GlobalPool {
                family: Family::Dpbp,
                draw: 4,
                headroom: 3,
            }]
        );
    }

    #[test]
    fn a_fitting_draw_within_both_ledgers_admits() {
        assert!(admit(&face_g(2, 2), &draw(1, 0)).is_ok());
    }

    #[test]
    fn the_verdict_is_identical_across_repeated_calls() {
        let draw = draw(2, 2);
        let f = face(1, observed(2), 1);
        assert_eq!(admit(&f, &draw), admit(&f, &draw));
    }
}
