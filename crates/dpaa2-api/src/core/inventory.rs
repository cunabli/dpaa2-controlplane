//! The observed hardware offer: `compile`'s second input, read never written
//! (design D2; ADR-0013 §3).
//!
//! Transcribed from `models/intent/types.qnt`. The inventory is what the hardware
//! offers — each dpmac with the attributes `dpmac info` reports and an
//! [`Availability`] from the ADR-0003 safety matrix, the DPL-owned objects a plan
//! must never claim (ADR-0001 §4), and one three-valued [`Ceiling`] per derived
//! family (ADR-0011). `intent apply` reads it from the board; tests and the model read it
//! from change #2's reference snapshot. It carries no `serde` (design D10; restool-baseline).

use std::collections::{BTreeMap, BTreeSet};

use crate::core::family::Family;
use crate::core::model::DpmacId;
use crate::core::types::ConstructName;

/// A dpmac's physical media type, immutable for the object's life (DPMAC-I3,
/// `dpmac.md`; `types.qnt` `EthInterface`). Only the reference board's values are
/// enumerated; a new value enters with a board that has one.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum EthInterface {
    /// 10G fibre (XFI).
    Xfi,
    /// 25G+ (CAUI).
    Caui,
    /// RGMII copper.
    Rgmii,
}

/// A dpmac's link type, as `dpmac info` reports it (DPMAC-I3; `types.qnt`
/// `LinkType`).
///
/// Distinct from [`crate::core::model::LinkType`], the reconciler's two-valued Phy/Fixed
/// abstraction (design E1): this is the four-valued *inventory attribute* the
/// board reports, kept separate so neither shadows the other.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum DpmacLinkType {
    /// No link configured.
    None,
    /// A fixed link (no PHY, no netdev).
    Fixed,
    /// A PHY-backed link.
    Phy,
    /// A backplane link.
    Backplane,
}

/// Whether a dpmac may anchor a port (design D2; ADR-0002; `types.qnt` `Availability`).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Availability {
    /// Free to anchor a port.
    Free,
    /// Reserved by the ADR-0003 §3 management-plane reservation (dpmac.17,
    /// which anchors dpni.0), with the reason.
    Reserved(String),
    /// Owned by a DPL object (ADR-0001 §4), with its owner label — the fit check
    /// classifies these as foreign rather than drift.
    Foreign(String),
}

/// One dpmac the board offers, by the attributes `dpmac info` reports (design D2 (ADR-0002);
/// `types.qnt` `DpmacOffer`).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct DpmacOffer {
    /// The stable dpmac id (DPMAC-I1).
    pub id: DpmacId,
    /// The maximum supported rate in Mbps (`dpmac info` "maximum supported rate").
    pub max_rate: i64,
    /// The media type.
    pub eth_if: EthInterface,
    /// The link type.
    pub link_type: DpmacLinkType,
    /// Whether the dpmac may anchor a port.
    pub avail: Availability,
}

/// ADR-0011's three-valued pool ceiling as a type (design D2; `types.qnt`
/// `Ceiling`).
///
/// Feasibility refuses against [`Ceiling::Counted`] and [`Ceiling::Observed`] and
/// warns on [`Ceiling::Unknown`]; nothing here invents a number.
///
/// [`Ceiling::Counted`] and [`Ceiling::Observed`] carry DIFFERENT semantics the admission
/// and grow paths must not conflate (bead dpaa2-controlplane-b4c): a `Counted` value is a
/// LIVE FREE COUNT (the remaining headroom, which shrinks as objects exist), a create admits
/// while it is above zero at any population; an `Observed` value is a STATIC BRACKET the
/// population grows into, a create admits while population is below it. See
/// [`PoolCensus::admits_create`](crate::families::pool_lifecycle::PoolCensus::admits_create).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Ceiling {
    /// The listed pool's live FREE count — the remaining headroom itself, not a cap the
    /// population counts up to (dpbp's `bp` pool row, ADR-0011 decision 1; the V-CEIL-1 law
    /// — a create refuses exactly at zero free, at any population).
    Counted(i64),
    /// An unlisted ceiling the board measured, with its provenance (dpni at 18,
    /// ADR-0011 decision 2). A static bracket the population grows into.
    Observed {
        /// The measured ceiling.
        n: i64,
        /// The ADR-0011 provenance of the measurement.
        provenance: String,
    },
    /// The cap ended without a refusal, or the family was never measured.
    Unknown,
}

/// The hardware offer as data (design D2; ADR-0002; `types.qnt` `Inventory`).
///
/// Observed, never operator-written — an operator-written inventory would be a
/// second source of truth the board contradicts (design D2; ADR-0002, alternative rejected).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Inventory {
    /// Online CPUs of the kernel container: the kernel dataplane draws one dpio
    /// per CPU (ADR-0012).
    pub cpus: u32,
    /// Every DPC-born dpmac, by id (DPMAC-I1).
    pub dpmacs: BTreeMap<DpmacId, DpmacOffer>,
    /// The raw MC label column, one entry per non-dpmac object the board reports,
    /// keyed by `(family, number)` (`""` for an empty label). The backend reports;
    /// it never judges. Ownership is decided against the declared-name set, not a
    /// fixed tag (ADR-0010 §4 as refined by ADR-0015): see [`Self::availability_of`].
    pub labels: BTreeMap<(Family, u32), String>,
    /// One ceiling per derived family ([`crate::core::family::DERIVED_FAMILIES`] is the domain).
    pub ceilings: BTreeMap<Family, Ceiling>,
}

impl Inventory {
    /// The availability of an object id against the inventory, judged relative to the
    /// declared-name recognition set (design D2; `edits.qnt` `intentNames`; ADR-0010 §4
    /// refined by ADR-0015). A dpmac reads its offer, with one refinement: a dpmac whose
    /// offer is [`Availability::Foreign`] but whose owner is a declared name is one of
    /// ours (the anchoring dpni wears a construct name), so it demotes to
    /// [`Availability::Free`] — without this an idempotent re-converge would self-refuse
    /// a port on the dpmac it already provisioned. For any other family the raw label
    /// decides: absent from the map ⇒ [`Availability::Free`]; an empty label ⇒
    /// `Foreign("dpl")`, the DPL resident; a label in `declared` ⇒ ours, so
    /// [`Availability::Free`]; anything else ⇒ [`Availability::Foreign`] wearing that label.
    #[must_use]
    pub fn availability_of(
        &self,
        family: Family,
        num: u32,
        declared: &BTreeSet<ConstructName>,
    ) -> Availability {
        if family == Family::Dpmac {
            let Some(offer) = self.dpmacs.get(&DpmacId::new(num)) else {
                return Availability::Free;
            };
            // The backend reports a dpmac's anchoring-dpni owner label verbatim
            // (dpaa2-mc; PASS5-F1: adapters report, never judge); the one judgment of
            // that label lives in `judge_label`.
            return match &offer.avail {
                Availability::Foreign(owner) => judge_label(owner, declared),
                other => other.clone(),
            };
        }
        match self.labels.get(&(family, num)) {
            None => Availability::Free,
            Some(label) => judge_label(label, declared),
        }
    }
}

/// Judges one raw owner label against the declared-name set — the single home of the
/// `"dpl"` sentinel (ADR-0010 §4 refined by ADR-0015): an empty label is the DPL
/// resident `"dpl"`; a declared label is ours ([`Availability::Free`]); any other label
/// is [`Availability::Foreign`] wearing that owner.
///
/// `pub(crate)` so the pool census reuses this one judgment rather than re-deriving the
/// empty-label⇒DPL idiom (pool-objects design D3;
/// [`census_of`](crate::families::pool_lifecycle::census_of)).
pub(crate) fn judge_label(label: &str, declared: &BTreeSet<ConstructName>) -> Availability {
    if label.is_empty() {
        Availability::Foreign("dpl".to_owned())
    } else if declared.contains(&ConstructName::from(label)) {
        Availability::Free
    } else {
        Availability::Foreign(label.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declared(names: &[&str]) -> BTreeSet<ConstructName> {
        names.iter().map(|n| ConstructName::from(*n)).collect()
    }

    #[test]
    fn label_judgment_is_declared_relative() {
        let inv = Inventory {
            labels: BTreeMap::from([
                ((Family::Dpni, 0), String::new()),     // empty ⇒ the DPL resident
                ((Family::Dpni, 5), "wan0".to_owned()), // ours (declared)
                ((Family::Dpni, 6), "vendor".to_owned()), // third party
            ]),
            ..Inventory::default()
        };
        let d = declared(&["wan0"]);
        // Absent from the map is free to derive.
        assert_eq!(inv.availability_of(Family::Dpni, 9, &d), Availability::Free);
        // Empty label reads as the DPL resident.
        assert_eq!(
            inv.availability_of(Family::Dpni, 0, &d),
            Availability::Foreign("dpl".to_owned())
        );
        // A declared label is ours, so free.
        assert_eq!(inv.availability_of(Family::Dpni, 5, &d), Availability::Free);
        // Any other label is its owner.
        assert_eq!(
            inv.availability_of(Family::Dpni, 6, &d),
            Availability::Foreign("vendor".to_owned())
        );
    }

    #[test]
    fn a_dpmac_owned_by_our_own_dpni_demotes_to_free() {
        // A dpmac whose offer is Foreign but whose owner is a declared name is ours —
        // the anchoring dpni wears the construct name — so an idempotent re-converge
        // must not self-refuse the port it already provisioned.
        let inv = Inventory {
            dpmacs: BTreeMap::from([(
                DpmacId::new(7),
                DpmacOffer {
                    id: DpmacId::new(7),
                    max_rate: 10_000,
                    eth_if: EthInterface::Xfi,
                    link_type: DpmacLinkType::Phy,
                    avail: Availability::Foreign("wan0".to_owned()),
                },
            )]),
            ..Inventory::default()
        };
        assert_eq!(
            inv.availability_of(Family::Dpmac, 7, &declared(&["wan0"])),
            Availability::Free
        );
        // A foreign owner that is not declared stays foreign.
        assert_eq!(
            inv.availability_of(Family::Dpmac, 7, &declared(&["lan0"])),
            Availability::Foreign("wan0".to_owned())
        );
    }
}
