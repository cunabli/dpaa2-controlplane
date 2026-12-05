//! The shared-uplink plan surface — the one place the dpdmux recipe order is stated
//! (dpdmux-typestate task 4.2; the dpsw-review M1 class).
//!
//! Filed under `plan/` as `plan/dpdmux.rs`, the family-planner pattern of
//! [`crate::plan::dpsw`] (ADR-0018). The plan is a pure function of the read-back: no exit
//! status enters it, so a destroy that exits 0 while the object survives re-plans on the next
//! pass (DPDMUX-I7). Edge legality reads the [`crate::plan::connect`] table; the drift and
//! census judgments are [`crate::families::dpdmux`]'s, consumed here, never restated.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::contract::{DpdmuxDetail, DpswIfFace};
use crate::core::family::Family;
use crate::core::model::{DprcId, ObjectRef};
use crate::core::types::ConstructName;
use crate::families::dpdmux::{DpdmuxCfg, ObservedSig, Refusal, census_converged};
use crate::plan::Class;
use crate::plan::connect::{
    EdgeCensus, LinkDryRunAction, ReificationPolicy, TeardownLaw, edge_census, legal_pair,
    legal_ports, reification_policy,
};

/// The uplink interface, `dpdmux.N.0` (DPDMUX-I8; ADR-0009).
pub const UPLINK_IF: u32 = 0;

/// One demux as a read-back reports it (`dpdmux_lifecycle.qnt` `BelievedPresent`; DPDMUX-I7).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ObservedDemux {
    /// The census face `info` prints; a version-gated field may be absent.
    pub sig: ObservedSig,
    /// The peer each connected interface faces; an interface absent here reads unconnected.
    pub interfaces: BTreeMap<u32, ObjectRef>,
    /// The plugged state `info` prints; `None` is no evidence and plans no plug.
    pub plugged: Option<bool>,
}

/// One demux's plan-consumable face (the dpsw `ObservedFace` shape): the read-back, or
/// typed unobservable. Absence of evidence is never drift and never a free interface.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DemuxFace {
    /// Every face member was read back.
    Observed(ObservedDemux),
    /// The read-back cannot be judged this run.
    Unobservable,
}

/// Projects one dpdmux's [`DpdmuxDetail`] to its plan face (dpdmux-typestate task 5.2), the
/// dpsw `observed_face_of` sibling. An absent method or interface count makes the face
/// [`DemuxFace::Unobservable`]. So does any interface `0..=num_ifs` whose block is missing
/// or whose connection is [`DpswIfFace::Unobservable`]: [`ObservedDemux::interfaces`] reads
/// a missing key as unconnected, so a blanked line must poison the face, never drop out
/// (the dpsw "a blanked connection line is not freedom" law). Gated table sizes and the
/// plugged state pass through as `Option`. Options join no judgment: the census signature
/// carries none, so an escape or a missing options line leaves the face judgeable.
#[must_use]
pub fn observed_face_of(detail: &DpdmuxDetail) -> DemuxFace {
    let (Some(method), Some(num_ifs)) = (detail.method, detail.num_ifs) else {
        return DemuxFace::Unobservable;
    };
    let mut interfaces = BTreeMap::new();
    for ifx in 0..=num_ifs {
        match detail.ifaces.get(&ifx).map(|i| &i.face) {
            Some(DpswIfFace::Connected(peer)) => {
                interfaces.insert(ifx, *peer);
            }
            Some(DpswIfFace::Disconnected) => {}
            Some(DpswIfFace::Unobservable) | None => return DemuxFace::Unobservable,
        }
    }
    DemuxFace::Observed(ObservedDemux {
        sig: ObservedSig {
            method,
            num_ifs,
            max_dmat_entries: detail.max_dmat_entries,
            max_mc_groups: detail.max_mc_groups,
        },
        interfaces,
        plugged: detail.plugged,
    })
}

/// One MC-granularity step of the shared-uplink recipe. There is no disconnect variant: the
/// downlink is destroy-only (`core/connect.qnt` `edgeDestroyOnly`; dpdmux-typestate design D3),
/// and a held uplink refuses `UplinkHeld` rather than being disconnected, though the uplink
/// edge itself disconnects cleanly (V-DPDMUX-3 rev 1).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum MuxStep {
    /// Create the companion dpmcp in the demux's own container (DPDMUX-I6).
    CreateCompanion {
        /// The demux's container.
        container: DprcId,
    },
    /// Create the demux with the compiled block, verbatim.
    CreateDemux {
        /// The demux's container, the steering tenant's own.
        container: DprcId,
        /// The MC label, the shared uplink's construct name (ADR-0015 decision 13).
        label: ConstructName,
        /// The derived create block (design D5 (dpdmux-typestate)).
        cfg: DpdmuxCfg,
    },
    /// Connect `dpdmux.N.0` to the uplink dpmac.
    ConnectUplink {
        /// The uplink dpmac.
        dpmac: ObjectRef,
    },
    /// Connect `dpdmux.N.ifx` to a consumer dpni.
    ConnectDownlink {
        /// The demux interface, 1 or above.
        ifx: u32,
        /// The consumer dpni.
        dpni: ObjectRef,
    },
    /// Tear a downlink down by destroying the consumer-facing dpni, the kind's only teardown.
    DestroyEndpoint {
        /// The dpni observed on the interface intent no longer wires to it.
        object: ObjectRef,
    },
    /// `dprc assign <container> --object=dpdmux.N --plugged=1`: plug the demux itself, emitted
    /// last, after every connect. A plugged object with a matching driver binds (DPRC-I2), and
    /// V-DPDMUX-1 saw `dpaa2_evb` bind only after this plug. The `PlugSwitch` sibling.
    PlugDemux {
        /// The demux's container.
        container: DprcId,
    },
}

impl MuxStep {
    /// The step's disruption class (ADR-0015 decision 12). A companion create changes no
    /// traffic path; the demux create, every connect, every destroy, and the plug (the driver
    /// bind trigger, classed like the dpsw create it completes) do.
    #[must_use]
    pub fn class(&self) -> Class {
        match self {
            Self::CreateCompanion { .. } => Class::Hitless,
            // A connect reads the one wire class the connect seam carries (bead dpaa2-controlplane-ckx).
            Self::ConnectUplink { .. } | Self::ConnectDownlink { .. } => {
                LinkDryRunAction::Connect.class()
            }
            Self::CreateDemux { .. } | Self::DestroyEndpoint { .. } | Self::PlugDemux { .. } => {
                Class::Disruptive
            }
        }
    }
}

/// Why a shared-uplink plan is refused before any step is rendered.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MuxRefusal {
    /// A planned edge breaks the connect table: a non-dpmac on interface 0, a dpmac off it, or
    /// a family the demux cannot face (`legalPair`/`legalPorts`; ADR-0009).
    IllegalEdge {
        /// The demux interface.
        ifx: u32,
        /// The peer offered to it.
        peer: ObjectRef,
    },
    /// The uplink faces another dpmac; with no disconnect, only a demux recreate moves it.
    UplinkHeld {
        /// The peer the uplink is observed connected to.
        observed: ObjectRef,
    },
    /// The observed demux drifted on an immutable field (DPDMUX-I4).
    Drift(Refusal),
}

impl fmt::Display for MuxRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IllegalEdge { ifx, peer } => write!(
                f,
                "a demux cannot face {peer} on interface {ifx}: interface 0 takes a dpmac only, \
                 the others a dpni only (ADR-0009)"
            ),
            Self::UplinkHeld { observed } => write!(
                f,
                "the demux uplink faces {observed}, not the planned dpmac; the uplink has no \
                 disconnect, so destroy and recreate the demux to move it"
            ),
            Self::Drift(r) => r.fmt(f),
        }
    }
}

/// The outcome of planning one shared uplink.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum MuxPlan {
    /// The ordered steps; empty when the read-back already matches intent.
    Steps(Vec<MuxStep>),
    /// Refused before any step.
    Refused(MuxRefusal),
}

impl MuxPlan {
    /// Whether the read-back matches intent: nothing to do and nothing refused.
    #[must_use]
    pub fn is_converged(&self) -> bool {
        matches!(self, Self::Steps(steps) if steps.is_empty())
    }
}

/// Plans one shared uplink from its compiled block, its planned `(ifx, peer)` edges, and the
/// read-back (`observed` is `None` when the read-back says the demux is absent).
///
/// Edge legality is judged first, so an illegal pairing is never issued. A fresh board plans
/// companion (if missing) → create → uplink → each downlink in interface order → plug. A present
/// demux is judged by its census signature: drift refuses (DPDMUX-I4); otherwise each
/// interface plans only what the read-back lacks. A downlink facing the wrong dpni plans that
/// dpni's destroy and no connect this pass — the next read-back decides (DPDMUX-I7). A present
/// demux read back unplugged plans the plug last; a converged one plans it alone (DPRC-I2).
#[must_use]
pub fn plan_shared_uplink(
    label: &ConstructName,
    container: DprcId,
    cfg: &DpdmuxCfg,
    edges: &[(u32, ObjectRef)],
    companion_present: bool,
    observed: Option<&ObservedDemux>,
) -> MuxPlan {
    if let Some(&(ifx, peer)) = edges.iter().find(|&&(ifx, peer)| {
        !legal_pair(Family::Dpdmux, peer.family())
            || !legal_ports(Family::Dpdmux, ifx, peer.family(), 0)
    }) {
        return MuxPlan::Refused(MuxRefusal::IllegalEdge { ifx, peer });
    }
    let planned: BTreeMap<u32, ObjectRef> = edges.iter().copied().collect();
    let connect = |ifx: u32, peer: ObjectRef| {
        if ifx == UPLINK_IF {
            MuxStep::ConnectUplink { dpmac: peer }
        } else {
            MuxStep::ConnectDownlink { ifx, dpni: peer }
        }
    };

    let mut steps = Vec::new();
    let fresh = BTreeMap::new();
    let unplugged = observed.is_none_or(|o| o.plugged == Some(false));
    let interfaces = match observed {
        // A fresh demux faces no peer, so every planned edge reads free below.
        None => {
            if !companion_present {
                steps.push(MuxStep::CreateCompanion { container });
            }
            steps.push(MuxStep::CreateDemux {
                container,
                label: label.clone(),
                cfg: *cfg,
            });
            &fresh
        }
        Some(observed) if !census_converged(cfg, &observed.sig) => {
            return MuxPlan::Refused(MuxRefusal::Drift(Refusal::ImmutableDrift));
        }
        Some(observed) => &observed.interfaces,
    };
    let ifxs: BTreeSet<u32> = planned.keys().chain(interfaces.keys()).copied().collect();
    for ifx in ifxs {
        let have = interfaces.get(&ifx).copied();
        let held = match planned.get(&ifx) {
            // Each edge reads the lifted end-census seam (reconciler spec; bead dpaa2-controlplane-ckx).
            Some(&want) => match edge_census(want, have, None) {
                EdgeCensus::Free => {
                    steps.push(connect(ifx, want));
                    continue;
                }
                EdgeCensus::Wired => continue,
                EdgeCensus::HeldA(peer) | EdgeCensus::HeldB(peer) => peer,
            },
            None => match have {
                Some(peer) => peer,
                None => continue,
            },
        };
        if ifx == UPLINK_IF {
            return MuxPlan::Refused(MuxRefusal::UplinkHeld { observed: held });
        }
        // The kind's teardown row is destroy-only, so a held downlink destroys its endpoint (dpdmux-typestate design D3).
        debug_assert!(matches!(
            reification_policy(Family::Dpdmux, held.family()),
            Some(ReificationPolicy::Defined {
                teardown: TeardownLaw::DestroyOnly,
                ..
            })
        ));
        steps.push(MuxStep::DestroyEndpoint { object: held });
    }
    if unplugged {
        steps.push(MuxStep::PlugDemux { container });
    }
    MuxPlan::Steps(steps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::DpdmuxIfDetail;
    use crate::core::model::DpniId;
    use crate::families::dpdmux::{KERNEL_CFG, Method, observable_sig_of};
    use crate::families::dpsw::CounterReadout;
    use crate::plan::connect::{LinkEndState, WireEnd, WirePlan, edge_destroy_only, plan_wire};

    const CONTAINER: DprcId = DprcId::ROOT;

    fn shared2() -> DpdmuxCfg {
        DpdmuxCfg {
            num_ifs: 2,
            ..KERNEL_CFG
        }
    }

    fn label() -> ConstructName {
        ConstructName::from("shared")
    }

    fn dpmac(n: u32) -> ObjectRef {
        ObjectRef::new(Family::Dpmac, n)
    }

    fn dpni(n: u32) -> ObjectRef {
        ObjectRef::new(Family::Dpni, n)
    }

    /// The witness shape: dpmac.7 on the uplink, two consumer dpnis below it.
    fn edges() -> Vec<(u32, ObjectRef)> {
        vec![(0, dpmac(7)), (1, dpni(3)), (2, dpni(4))]
    }

    /// A plugged demux's read-back; a converged board's demux is plugged (DPRC-I2).
    fn observed(cfg: &DpdmuxCfg, interfaces: &[(u32, ObjectRef)]) -> ObservedDemux {
        ObservedDemux {
            sig: observable_sig_of(cfg).into(),
            interfaces: interfaces.iter().copied().collect(),
            plugged: Some(true),
        }
    }

    fn plan(edges: &[(u32, ObjectRef)], observed: Option<&ObservedDemux>) -> MuxPlan {
        plan_shared_uplink(&label(), CONTAINER, &shared2(), edges, false, observed)
    }

    // Scenario: the illegal connect is refused before the firmware sees it.
    #[test]
    fn a_dpni_offered_to_the_uplink_is_refused_with_no_step() {
        let edges = [(0, dpni(3)), (1, dpni(4))];
        assert_eq!(
            plan(&edges, None),
            MuxPlan::Refused(MuxRefusal::IllegalEdge {
                ifx: 0,
                peer: dpni(3)
            })
        );
    }

    #[test]
    fn a_non_dpmac_at_interface_zero_or_a_dpmac_off_it_is_refused() {
        let dpsw = ObjectRef::new(Family::Dpsw, 1);
        for (ifx, peer) in [(0, dpsw), (1, dpmac(7)), (2, dpsw)] {
            let edges = [(ifx, peer)];
            assert_eq!(
                plan(&edges, None),
                MuxPlan::Refused(MuxRefusal::IllegalEdge { ifx, peer }),
                "{peer} on {ifx}"
            );
        }
    }

    #[test]
    fn a_fresh_board_plans_companion_create_uplink_downlinks_then_plug() {
        assert_eq!(
            plan(&edges(), None),
            MuxPlan::Steps(vec![
                MuxStep::CreateCompanion {
                    container: CONTAINER
                },
                MuxStep::CreateDemux {
                    container: CONTAINER,
                    label: label(),
                    cfg: shared2(),
                },
                MuxStep::ConnectUplink { dpmac: dpmac(7) },
                MuxStep::ConnectDownlink {
                    ifx: 1,
                    dpni: dpni(3)
                },
                MuxStep::ConnectDownlink {
                    ifx: 2,
                    dpni: dpni(4)
                },
                MuxStep::PlugDemux {
                    container: CONTAINER
                },
            ])
        );
    }

    // Level-triggered plug (DPRC-I2): a converged demux read back unplugged plans the plug alone.
    #[test]
    fn an_unplugged_converged_demux_plans_the_plug_alone() {
        let mut read_back = observed(&shared2(), &edges());
        read_back.plugged = Some(false);
        let MuxPlan::Steps(steps) = plan(&edges(), Some(&read_back)) else {
            panic!("an unplugged demux plans steps");
        };
        assert_eq!(
            steps,
            vec![MuxStep::PlugDemux {
                container: CONTAINER
            }]
        );
        assert_eq!(steps[0].class(), Class::Disruptive);
    }

    #[test]
    fn an_unplugged_demux_plugs_after_its_missing_connects() {
        let mut read_back = observed(&shared2(), &[(0, dpmac(7))]);
        read_back.plugged = Some(false);
        let MuxPlan::Steps(steps) = plan(&edges(), Some(&read_back)) else {
            panic!("an unplugged demux plans steps");
        };
        assert_eq!(steps.len(), 3, "{steps:?}");
        assert_eq!(
            steps.last(),
            Some(&MuxStep::PlugDemux {
                container: CONTAINER
            })
        );
    }

    // Absence of evidence is never drift: an unprinted plugged line plans no plug.
    #[test]
    fn an_unknown_plugged_state_plans_no_plug() {
        let mut read_back = observed(&shared2(), &edges());
        read_back.plugged = None;
        assert!(plan(&edges(), Some(&read_back)).is_converged());
    }

    #[test]
    fn a_present_companion_is_not_recreated() {
        let plan = plan_shared_uplink(&label(), CONTAINER, &shared2(), &edges(), true, None);
        let MuxPlan::Steps(steps) = plan else {
            panic!("a fresh board plans steps");
        };
        assert!(matches!(steps.first(), Some(MuxStep::CreateDemux { .. })));
    }

    // Scenario: idempotent re-run plans nothing.
    #[test]
    fn a_converged_shared_uplink_plans_nothing() {
        let read_back = observed(&shared2(), &edges());
        let plan = plan(&edges(), Some(&read_back));
        assert!(plan.is_converged(), "{plan:?}");
    }

    /// The pinned board's read-back (API 6.10): `info` omits the table sizes.
    fn gated(cfg: &DpdmuxCfg, interfaces: &[(u32, ObjectRef)]) -> ObservedDemux {
        let mut read_back = observed(cfg, interfaces);
        read_back.sig.max_dmat_entries = None;
        read_back.sig.max_mc_groups = None;
        read_back
    }

    // Scenario: idempotent re-run plans nothing, on the pinned board's gated face.
    #[test]
    fn a_converged_shared_uplink_with_gated_absence_plans_nothing() {
        let read_back = gated(&shared2(), &edges());
        let plan = plan(&edges(), Some(&read_back));
        assert!(plan.is_converged(), "{plan:?}");
    }

    #[test]
    fn gated_absence_never_masks_a_method_drift() {
        let drifted = gated(
            &DpdmuxCfg {
                method: Method::CVlan,
                ..shared2()
            },
            &edges(),
        );
        assert_eq!(
            plan(&edges(), Some(&drifted)),
            MuxPlan::Refused(MuxRefusal::Drift(Refusal::ImmutableDrift))
        );
    }

    #[test]
    fn a_present_demux_plans_only_the_missing_edges() {
        let read_back = observed(&shared2(), &[(0, dpmac(7)), (1, dpni(3))]);
        assert_eq!(
            plan(&edges(), Some(&read_back)),
            MuxPlan::Steps(vec![MuxStep::ConnectDownlink {
                ifx: 2,
                dpni: dpni(4)
            }])
        );
    }

    #[test]
    fn immutable_drift_is_the_family_refusal_with_no_repair_step() {
        let drifted = observed(&KERNEL_CFG, &edges());
        let plan = plan(&edges(), Some(&drifted));
        let refusal = MuxRefusal::Drift(Refusal::ImmutableDrift);
        assert_eq!(plan, MuxPlan::Refused(refusal));
        assert!(refusal.to_string().contains("destroy and recreate"));
    }

    #[test]
    fn an_uplink_held_by_another_dpmac_is_refused() {
        let read_back = observed(&shared2(), &[(0, dpmac(3)), (1, dpni(3)), (2, dpni(4))]);
        assert_eq!(
            plan(&edges(), Some(&read_back)),
            MuxPlan::Refused(MuxRefusal::UplinkHeld { observed: dpmac(3) })
        );
    }

    // Scenario: downlink teardown is the endpoint's destruction. No disconnect step kind
    // exists — `MuxStep` has no such variant, so a downlink disconnect cannot be spelled.
    #[test]
    fn a_removed_consumer_plans_its_dpni_destroy_classed_disruptive() {
        let read_back = observed(&shared2(), &[(0, dpmac(7)), (1, dpni(3)), (2, dpni(9))]);
        let MuxPlan::Steps(steps) = plan(&edges(), Some(&read_back)) else {
            panic!("a swapped consumer plans steps");
        };
        assert_eq!(steps, vec![MuxStep::DestroyEndpoint { object: dpni(9) }]);
        assert_eq!(steps[0].class(), Class::Disruptive);
        assert!(edge_destroy_only(Family::Dpdmux, Family::Dpni));
    }

    // DPDMUX-I7: the destroy exits 0 but the read-back still shows the dpni — not converged,
    // and the next pass re-plans the destroy. The plan takes no exit status at all.
    #[test]
    fn a_lying_exit_zero_destroy_is_re_planned_from_the_read_back() {
        let before = observed(&shared2(), &[(0, dpmac(7)), (1, dpni(3)), (2, dpni(9))]);
        let first = plan(&edges(), Some(&before));
        // The destroy "succeeded" (exit 0) yet the object survives: the read-back is unchanged.
        let after = before.clone();
        let second = plan(&edges(), Some(&after));
        assert!(!second.is_converged());
        assert_eq!(second, first);
        // Once the read-back shows the interface free, the planned consumer connects.
        let gone = observed(&shared2(), &[(0, dpmac(7)), (1, dpni(3))]);
        assert_eq!(
            plan(&edges(), Some(&gone)),
            MuxPlan::Steps(vec![MuxStep::ConnectDownlink {
                ifx: 2,
                dpni: dpni(4)
            }])
        );
    }

    // The downlink and the dpni link read one census (bead dpaa2-controlplane-ckx): for each
    // read-back of end `a`, the seam's verdict, the dpni wire plan, and the downlink plan agree.
    #[test]
    fn the_downlink_and_the_dpni_link_read_one_census() {
        let end = |n| {
            LinkEndState::Resolved(WireEnd {
                dpni: DpniId::new(n),
                container: CONTAINER,
            })
        };
        let base = [(0, dpmac(7)), (1, dpni(3))];
        for (a_observed, census) in [
            (None, EdgeCensus::Free),
            (Some(dpni(4)), EdgeCensus::Wired),
            (Some(dpni(9)), EdgeCensus::HeldA(dpni(9))),
        ] {
            assert_eq!(edge_census(dpni(4), a_observed, None), census);
            let wire = plan_wire(end(1), end(4), a_observed, None);
            let mut interfaces = base.to_vec();
            interfaces.extend(a_observed.map(|peer| (2, peer)));
            let downlink = plan(&edges(), Some(&observed(&shared2(), &interfaces)));
            let (want_wire, want_steps) = match census {
                EdgeCensus::Free => (
                    matches!(wire, WirePlan::Connect(_)),
                    vec![MuxStep::ConnectDownlink {
                        ifx: 2,
                        dpni: dpni(4),
                    }],
                ),
                EdgeCensus::Wired => (wire == WirePlan::Nothing, vec![]),
                EdgeCensus::HeldA(peer) | EdgeCensus::HeldB(peer) => (
                    matches!(wire, WirePlan::HeldByOtherPeer(r) if r.observed_peer == peer),
                    vec![MuxStep::DestroyEndpoint { object: peer }],
                ),
            };
            assert!(want_wire, "{census:?} vs {wire:?}");
            assert_eq!(downlink, MuxPlan::Steps(want_steps), "{census:?}");
        }
    }

    #[test]
    fn step_classes() {
        assert_eq!(
            MuxStep::CreateCompanion {
                container: CONTAINER
            }
            .class(),
            Class::Hitless
        );
        assert_eq!(
            MuxStep::ConnectUplink { dpmac: dpmac(7) }.class(),
            LinkDryRunAction::Connect.class()
        );
        assert_eq!(
            MuxStep::CreateDemux {
                container: CONTAINER,
                label: label(),
                cfg: shared2(),
            }
            .class(),
            Class::Disruptive
        );
        assert_eq!(
            MuxStep::PlugDemux {
                container: CONTAINER
            }
            .class(),
            Class::Disruptive
        );
    }

    // ---- the production face builder (dpdmux-typestate task 5.2) ----

    /// The pinned board's detail for `cfg` (gated lines absent), with interfaces
    /// `0..=num_ifs` connected per `peers` and the rest explicitly disconnected.
    fn detail_of(cfg: &DpdmuxCfg, peers: &[(u32, ObjectRef)]) -> DpdmuxDetail {
        let peers: BTreeMap<u32, ObjectRef> = peers.iter().copied().collect();
        DpdmuxDetail {
            id: Some(0),
            plugged: Some(true),
            options: None,
            method: Some(cfg.method),
            manip: None,
            num_ifs: Some(cfg.num_ifs),
            default_if: Some(cfg.default_if),
            mem_size: None,
            max_dmat_entries: None,
            max_mc_groups: None,
            max_vlan_ids: None,
            custom_key_size: None,
            ifaces: (0..=cfg.num_ifs)
                .map(|ifx| {
                    let face = peers
                        .get(&ifx)
                        .map_or(DpswIfFace::Disconnected, |&p| DpswIfFace::Connected(p));
                    let read = DpdmuxIfDetail {
                        face,
                        link: None,
                        max_frame_length: None,
                        counters: CounterReadout::new(vec![]),
                    };
                    (ifx, read)
                })
                .collect(),
        }
    }

    // Self-application fixpoint (house rule 6): a converged board's face plans nothing.
    #[test]
    fn a_converged_detail_faces_a_plan_of_nothing() {
        let DemuxFace::Observed(read_back) = observed_face_of(&detail_of(&shared2(), &edges()))
        else {
            panic!("a fully read detail is observable");
        };
        assert_eq!(read_back, gated(&shared2(), &edges()));
        assert!(plan(&edges(), Some(&read_back)).is_converged());
    }

    #[test]
    fn blanked_connection_line_is_not_freedom() {
        let mut detail = detail_of(&shared2(), &edges());
        detail.ifaces.get_mut(&2).unwrap().face = DpswIfFace::Unobservable;
        assert_eq!(observed_face_of(&detail), DemuxFace::Unobservable);
    }

    #[test]
    fn a_missing_interface_block_is_unobservable() {
        let mut detail = detail_of(&shared2(), &edges());
        detail.ifaces.remove(&1);
        assert_eq!(observed_face_of(&detail), DemuxFace::Unobservable);
    }

    #[test]
    fn absent_required_sig_line_is_unobservable() {
        let mut no_method = detail_of(&shared2(), &edges());
        no_method.method = None;
        let mut no_ifs = detail_of(&shared2(), &edges());
        no_ifs.num_ifs = None;
        for detail in [no_method, no_ifs] {
            assert_eq!(observed_face_of(&detail), DemuxFace::Unobservable);
        }
    }

    #[test]
    fn gated_lines_pass_through_when_printed() {
        let mut detail = detail_of(&shared2(), &edges());
        detail.max_dmat_entries = Some(1);
        let DemuxFace::Observed(read_back) = observed_face_of(&detail) else {
            panic!("a fully read detail is observable");
        };
        assert_eq!(read_back.sig.max_dmat_entries, Some(1));
        assert_eq!(read_back.sig.max_mc_groups, None);
    }
}
