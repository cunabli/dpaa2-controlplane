//! The edge-kind table — pair legality, the port restriction, the severed-witness
//! predicate, and the per-kind reification policy (ADR-0022; cross-dprc-links design D3).
//!
//! Structurally isomorphic to `models/core/connect.qnt`, sum-for-sum: [`legal_pair`]
//! mirrors `legalPair` (seven unordered pairs), [`legal_ports`] mirrors `legalPorts`
//! (dpdmux↔dpmac demands port 0, dpni↔dpdmux refuses port 0), [`edge_demands_severed_witness`]
//! mirrors `edgeDemandsSeveredWitness` (dpni↔dpmac and the dpdmux uplink dpdmux↔dpmac), and
//! [`edge_destroy_only`] mirrors `edgeDestroyOnly` (the dpdmux downlink). Identifiers use the
//! quint spelling.
//!
//! The teardown machinery for the one delivered kind is **claimed, not retyped**: the
//! dpni↔dpmac severed-witness law stays on
//! [`SeveredProof`](crate::plan::SeveredProof) / [`Transition::Unbind`](crate::plan::Transition),
//! and [`edge_demands_severed_witness`] is the shared predicate the parity test
//! (`the_policy_teardown_agrees_with_the_severed_predicate`) pins the teardown law against
//! (ADR-0022 decision 2). [`reification_policy`] has no production caller; it is pinned by the
//! parity tests (`policy_rows_match_the_adr_0022_table`,
//! `the_policy_teardown_agrees_with_the_severed_predicate`), not read by any transition executor.

use core::fmt;

use crate::core::error::Error;
use crate::core::family::Family;
use crate::core::model::{DpniId, DprcId, ObjectRef};
use crate::core::types::ConstructName;
use crate::families::dpdmux::IllegalEdge;
use crate::families::dpni::DpniCfg;
use crate::families::dprc::Refusal;
use crate::plan::Class;

/// The seven legal edge kinds (`core/connect.qnt` `legalPair`; object-model.md §2).
///
/// Unordered — both orders are read as the same edge.
const LEGAL_PAIRS: [(Family, Family); 7] = [
    (Family::Dpni, Family::Dpmac),
    (Family::Dpni, Family::Dpni),
    (Family::Dpni, Family::Dpsw),
    (Family::Dpni, Family::Dpdmux),
    (Family::Dpsw, Family::Dpmac),
    (Family::Dpdmux, Family::Dpmac),
    (Family::Dpci, Family::Dpci),
];

/// Whether two families may form an edge (`core/connect.qnt` `legalPair`).
///
/// Order-insensitive: an edge is unordered, so both orders of each of the seven
/// `LEGAL_PAIRS` accept.
#[must_use]
pub fn legal_pair(a: Family, b: Family) -> bool {
    LEGAL_PAIRS
        .iter()
        .any(|&(x, y)| (x == a && y == b) || (x == b && y == a))
}

/// Whether the ports satisfy the dpdmux port-kind law (`core/connect.qnt` `legalPorts`).
///
/// A dpdmux facing a dpmac demands port 0 — only `dpdmux.N.0` may be a dpmac uplink
/// since MC 10.37 (ADR-0009; dpdmux.md) — and a dpdmux facing a dpni demands port 1 or
/// above, the downlinks. Pinned 10.39 accepts a dpni on any interface and then cannot undo
/// it (V-DPDMUX-2), so this guard stays ahead of the firmware. Every other pairing is
/// unrestricted here; pair legality itself is [`legal_pair`].
#[must_use]
pub fn legal_ports(a: Family, a_port: u32, b: Family, b_port: u32) -> bool {
    (a != Family::Dpdmux || b != Family::Dpmac || a_port == 0)
        && (b != Family::Dpdmux || a != Family::Dpmac || b_port == 0)
        && (a != Family::Dpdmux || b != Family::Dpni || a_port >= 1)
        && (b != Family::Dpdmux || a != Family::Dpni || b_port >= 1)
}

/// Whether a switch-port endpoint is within the switch's created `num_ifs`
/// (`core/connect.qnt` `dpswPortBound`; DPSW-I10).
///
/// A connect to `dpsw.N.M` is refused for `M >= num_ifs` — the immutable create-time port
/// count bounds switch-port membership (dpsw-typestate design D5; the two ADR-0022 dpsw
/// edge-row laws). The model reads `num_ifs` at family scope (`core/connect.qnt`: "the seam
/// a per-instance `num_ifs` plugs into"); this Rust twin takes the created instance's
/// `num_ifs` as a parameter instead. Vacuously true for a non-dpsw endpoint, mirroring the
/// model's `e.obj.fam == Dpsw` guard.
#[must_use]
pub fn dpsw_port_bound(fam: Family, port: u32, num_ifs: u32) -> bool {
    fam != Family::Dpsw || port < num_ifs
}

/// Whether a demux interface exists: a demux has its uplink, interface 0, and `num_ifs`
/// downlinks, so `port` runs 0..=`num_ifs`. The model states this cap for every family in
/// `validEndpoint` of `core/connect.qnt` (`endpointPorts`, here the uplink plus `num_ifs`
/// downlinks); this function is that cap for a demux (object-mutations task 3.4).
#[must_use]
pub fn dpdmux_port_bound(port: u32, num_ifs: u32) -> bool {
    port <= num_ifs
}

/// Whether the two ends of a dpci pair carry the same priority count
/// (`families/dpci.qnt` `pairPrioritiesAgree`; DPCI-I1). The board accepts a pair whose counts
/// differ, and then each end reads its own count as the peer's, so the effective count cannot
/// be read back (`docs/baseline/dpci.md` unknown 5); a connect is refused ahead of the firmware
/// instead (object-mutations task 3.5.1).
#[must_use]
pub fn dpci_pair_priorities_agree(priorities: u8, peer_priorities: u8) -> bool {
    priorities == peer_priorities
}

/// Judges one demux edge against the connect table: the pair ([`legal_pair`]) and the port
/// law ([`legal_ports`]) (object-mutations task 3.4).
///
/// # Errors
/// The [`IllegalEdge`] of `peer` offered to demux `interface` when the table refuses it.
pub fn demux_edge(interface: u32, peer: ObjectRef) -> Result<(), IllegalEdge> {
    if legal_pair(Family::Dpdmux, peer.family())
        && legal_ports(Family::Dpdmux, interface, peer.family(), 0)
    {
        Ok(())
    } else {
        Err(IllegalEdge { interface, peer })
    }
}

/// Whether tearing this edge down demands a severed witness (`core/connect.qnt`
/// `edgeDemandsSeveredWitness`).
///
/// True for dpni↔dpmac: unbinding the dpni's kernel face while the edge stands strands the
/// port driverless (ADR-0008 §8). True for the dpdmux uplink dpdmux↔dpmac too: it
/// disconnects cleanly on the pinned firmware, both ends reading back free (V-DPDMUX-3 rev 1),
/// which is dpdmux-typestate design D3's upgrade condition. The delivered carrier of this law is
/// [`SeveredProof`](crate::plan::SeveredProof) /
/// [`Transition::Unbind`](crate::plan::Transition) — this predicate is the shared
/// decision the parity test (`the_policy_teardown_agrees_with_the_severed_predicate`) pins the
/// teardown law against, claimed by the table rather than restated (ADR-0022 decision 2).
/// Every other kind is vacuous: dpni↔dpni has no driver handback, the dpdmux downlink is
/// un-disconnectable on the pinned firmware (ADR-0009), and the rest carry no recorded
/// hazard.
#[must_use]
pub fn edge_demands_severed_witness(a: Family, b: Family) -> bool {
    (b == Family::Dpmac && matches!(a, Family::Dpni | Family::Dpdmux))
        || (a == Family::Dpmac && matches!(b, Family::Dpni | Family::Dpdmux))
}

/// Whether an edge kind has no disconnect, so its only teardown destroys an endpoint
/// (`core/connect.qnt` `edgeDestroyOnly`; dpdmux-typestate design D3).
///
/// True for the downlink dpni↔dpdmux only, destroy-only by type (V-DPDMUX-2, ADR-0009). The
/// uplink dpdmux↔dpmac disconnects cleanly (V-DPDMUX-3 rev 1), so it is
/// [`edge_demands_severed_witness`] instead.
#[must_use]
pub fn edge_destroy_only(a: Family, b: Family) -> bool {
    (a == Family::Dpdmux && b == Family::Dpni) || (b == Family::Dpdmux && a == Family::Dpni)
}

/// Where a kind's `dprc connect` is issued (ADR-0022 edge-kind table).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConnectAuthority {
    /// Connect at a common ancestor (the run's root), then the kernel binds the
    /// dpni face (dpni↔dpmac).
    AncestorConnectThenKernelBind,
    /// Connect at a common ancestor; no kernel face to bind.
    AncestorConnect,
}

/// What a kind's teardown demands (ADR-0022 edge-kind table).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TeardownLaw {
    /// The edge is severed — the dpmac handed back `KernelOwned`→`Offered`, minting
    /// `SeveredProof` — before the dpni's kernel face unbinds
    /// ([`edge_demands_severed_witness`]; ADR-0008 §8). The dpdmux uplink carries this row on
    /// its clean disconnect verdict (V-DPDMUX-3 rev 1); no dpdmux plan step disconnects it.
    SeveredWitness,
    /// Disconnect only: no driver handback exists by construction.
    DisconnectOnly,
    /// No disconnect exists for the kind; the only teardown destroys an endpoint
    /// ([`edge_destroy_only`]; ADR-0009).
    DestroyOnly,
}

/// A legal kind's reification policy — its connect authority and teardown law beyond the
/// shared connect/disconnect verbs (ADR-0022 edge-kind table; cross-dprc-links design D3).
///
/// Planner-facing: the later cross-dprc-links tasks read this to decide what a plan may
/// emit per kind. It does not drive the [`Transition`](crate::plan::Transition) executor;
/// the dpni↔dpmac machinery is claimed there, not here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReificationPolicy {
    /// A kind whose policy is defined on this surface.
    Defined {
        /// Where connect is issued.
        connect: ConnectAuthority,
        /// What teardown demands.
        teardown: TeardownLaw,
    },
    /// A legal edge whose reification awaits its own change — an explicit state,
    /// distinct from the `None` an illegal pair yields.
    AwaitsOwnChange,
}

/// The reification policy for an edge, or `None` when the pair is not legal
/// (ADR-0022 edge-kind table).
///
/// Order-insensitive. The delivered kinds carry a defined policy — dpni↔dpmac (connect +
/// kernel bind, severed-witness teardown), the two switch edges dpni↔dpsw and dpsw↔dpmac
/// (ancestor connect, disconnect-only; no teardown hazard recorded — dpsw-typestate D5),
/// dpni↔dpni (ancestor connect, disconnect-only), the dpdmux uplink (ancestor connect,
/// severed-witness, V-DPDMUX-3 rev 1) and the dpdmux downlink (ancestor connect, destroy-only,
/// V-DPDMUX-2; dpdmux-typestate design D3). The remaining legal kind, dpci↔dpci, is
/// [`ReificationPolicy::AwaitsOwnChange`].
#[must_use]
pub fn reification_policy(a: Family, b: Family) -> Option<ReificationPolicy> {
    let unordered = |x: Family, y: Family| (a == x && b == y) || (a == y && b == x);
    if unordered(Family::Dpni, Family::Dpmac) {
        Some(ReificationPolicy::Defined {
            connect: ConnectAuthority::AncestorConnectThenKernelBind,
            teardown: TeardownLaw::SeveredWitness,
        })
    } else if unordered(Family::Dpni, Family::Dpsw) || unordered(Family::Dpsw, Family::Dpmac) {
        // Both dpsw edge kinds: ancestor connect, disconnect-only teardown. The baseline
        // records no teardown hazard for either, so neither demands a severed witness
        // (dpsw-typestate design D5; ADR-0022; `core/connect.qnt` edge-row comment).
        Some(ReificationPolicy::Defined {
            connect: ConnectAuthority::AncestorConnect,
            teardown: TeardownLaw::DisconnectOnly,
        })
    } else if unordered(Family::Dpni, Family::Dpni) {
        Some(ReificationPolicy::Defined {
            connect: ConnectAuthority::AncestorConnect,
            teardown: TeardownLaw::DisconnectOnly,
        })
    } else if unordered(Family::Dpdmux, Family::Dpmac) {
        // The clean uplink disconnect verdict upgrades it (V-DPDMUX-3 rev 1; dpdmux-typestate design D3).
        Some(ReificationPolicy::Defined {
            connect: ConnectAuthority::AncestorConnect,
            teardown: TeardownLaw::SeveredWitness,
        })
    } else if unordered(Family::Dpni, Family::Dpdmux) {
        Some(ReificationPolicy::Defined {
            connect: ConnectAuthority::AncestorConnect,
            teardown: TeardownLaw::DestroyOnly,
        })
    } else if legal_pair(a, b) {
        Some(ReificationPolicy::AwaitsOwnChange)
    } else {
        None
    }
}

// ---- dpni↔dpni wire: ends-keyed transitions, ancestor, typed refusal (cross-dprc-links task 3.2) ----

/// One dpni end of a dpni↔dpni wire — its MC identity and the container it resides in
/// (cross-dprc-links design D2). Reuses the delivered handle types ([`DpniId`], [`DprcId`]),
/// no parallel identity scheme (ADR-0015: intent identity is a name, the runtime handle is
/// the MC-assigned index). A dpni faces its single endpoint port 0 (object-model.md §2), so
/// the handle alone keys the end and no port field is carried. The `container` is what makes
/// the end representable in any arrangement — root or child — and what [`connect_ancestor`]
/// resolves the issuing ancestor from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct WireEnd {
    /// The dpni at this end (the runtime handle, ADR-0015).
    pub dpni: DpniId,
    /// The container the dpni resides in — root or child, no arrangement privileged.
    pub container: DprcId,
}

/// Resolves the common ancestor a dpni↔dpni connect is issued at, from the two ends'
/// containers (cross-dprc-links design D2; ADR-0022). Returns `root`, the run's root: it is a
/// common ancestor of every container the run can see, so the resolution is
/// container-agnostic. The signature takes both containers so a later change can resolve a
/// nearer common ancestor without reshaping call sites.
#[must_use]
pub fn connect_ancestor(root: DprcId, _left: DprcId, _right: DprcId) -> DprcId {
    root
}

/// Which freed end of a disconnected wire a teardown or reconnect names
/// (cross-dprc-links design D5/D7). A [`WireDisconnected`] proof carries both ends the
/// disconnect freed; the side selects one, so a destroy names only an end the wire held.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WireSide {
    /// The `a` end of the disconnected wire.
    A,
    /// The `b` end of the disconnected wire.
    B,
}

/// Proof a dpni↔dpni wire was disconnected before one of its ends is destroyed or reconnected
/// (cross-dprc-links design D5/D7). The proof types the engine's disconnect-before-destroy POLICY
/// (stricter than hardware; `LINK_I1` is the STATE face the hardware answers — no edge outlives its
/// endpoints) and the `LINK_I3` cardinality-one / disconnect-before-reconnect order. The wire
/// twin of the dpmac [`SeveredProof`](crate::plan::SeveredProof) proof-carrying idiom (ADR-0022):
/// the fields are private, so the only mint is
/// [`WireTransition::disconnect_wire_proving`](WireTransition::disconnect_wire_proving) and neither
/// [`WireTransition::destroy_end`](WireTransition::destroy_end) nor
/// [`WireTransition::reconnect_wire`](WireTransition::reconnect_wire) — the two guarded
/// constructors that demand it — is reachable without a prior disconnect. Unlike `SeveredProof`
/// it is `Clone`: dpni↔dpni is disconnect-only with no driver handback
/// (cross-dprc-links design D3), so there is no once-only kernel-face hazard to fence and
/// both freed ends are legitimately destroyable.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WireDisconnected {
    a: WireEnd,
    b: WireEnd,
}

impl WireDisconnected {
    /// The two ends the disconnect freed (unordered, as the wire is).
    #[must_use]
    pub fn ends(&self) -> (WireEnd, WireEnd) {
        (self.a, self.b)
    }

    /// The freed end `side` names — read back from the proof, so a teardown or reconnect is pinned
    /// AFTER a disconnect step in the same plan (the plan order, not a held-ness check;
    /// cross-dprc-links design D5/D7).
    #[must_use]
    pub fn end(&self, side: WireSide) -> WireEnd {
        match side {
            WireSide::A => self.a,
            WireSide::B => self.b,
        }
    }
}

/// A dpni↔dpni wire transition keyed by its two ends — the Rust twin of the model's
/// endpoint-pair actions (`models/families/link_lifecycle.qnt` `connectWireAt` /
/// `disconnectWireAt`; cross-dprc-links design D2). Kept in its own vocabulary rather than a
/// [`Transition`](crate::plan::Transition) variant: a wire is keyed by container-resident
/// ends and an issuing ancestor — a different id domain from the port-anchored
/// [`Transition`](crate::plan::Transition) — so this follows the `plan/dprc.rs` "extend where they don't fit" idiom
/// (ADR-0018), leaving the delivered Plan pipeline untouched. dpni↔dpni is disconnect-only
/// teardown with no severed witness (cross-dprc-links design D3; [`edge_demands_severed_witness`]
/// is false for the kind).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum WireTransition {
    /// `dprc connect` of two dpni ends, issued at their resolved common ancestor.
    ConnectWire {
        /// One end (unordered — a wire has no direction).
        a: WireEnd,
        /// The other end.
        b: WireEnd,
        /// The container the connect is issued at ([`connect_ancestor`], the run's root today).
        ancestor: DprcId,
    },
    /// `dprc disconnect` of the wire between two dpni ends — the only teardown verb the kind
    /// carries (disconnect-only, cross-dprc-links design D3).
    DisconnectWire {
        /// One end.
        a: WireEnd,
        /// The other end.
        b: WireEnd,
    },
    /// Destroy one freed end of a disconnected wire — reachable only from a
    /// [`WireDisconnected`] proof, so disconnect-before-destroy (cross-dprc-links design D5) is a
    /// type law, not planner discipline — the engine's POLICY, stricter than hardware, not
    /// `LINK_I1` (the STATE face the hardware answers). The variant carries the proof
    /// (unforgeable, no public constructor) and the [`WireSide`] it names, so a struct literal
    /// naming a still-connected end is unrepresentable; build it through
    /// [`destroy_end`](WireTransition::destroy_end).
    DestroyEnd {
        /// Proof the wire was disconnected first — names the destroyed end.
        proof: WireDisconnected,
        /// Which freed end is destroyed.
        side: WireSide,
    },
}

impl WireTransition {
    /// Builds a [`WireTransition::ConnectWire`], resolving the issuing ancestor from the two
    /// ends' containers via [`connect_ancestor`] (cross-dprc-links design D2) rather than
    /// leaving it to a call site. Container-agnostic: root↔root, root↔child and child↔child
    /// all build the same shape, differing only in the ends' `container` fields. `root` is the
    /// run's root.
    #[must_use]
    pub fn connect_wire(root: DprcId, a: WireEnd, b: WireEnd) -> Self {
        Self::ConnectWire {
            a,
            b,
            ancestor: connect_ancestor(root, a.container, b.container),
        }
    }

    /// Builds a [`WireTransition::DisconnectWire`] for the wire between two dpni ends
    /// (cross-dprc-links design D3). The convenience over
    /// [`disconnect_wire_proving`](Self::disconnect_wire_proving) for callers that only tear the
    /// edge down and need no destroy/reconnect proof — it drops the minted witness.
    #[must_use]
    pub fn disconnect_wire(a: WireEnd, b: WireEnd) -> Self {
        Self::disconnect_wire_proving(a, b).0
    }

    /// Disconnects a dpni↔dpni wire and mints the [`WireDisconnected`] proof the teardown and
    /// reconnect laws demand (cross-dprc-links design D5/D7; `link_lifecycle.qnt`
    /// `disconnectWireAt`). Returns the [`WireTransition::DisconnectWire`] step and the proof
    /// together — the planner pushes the disconnect, then threads the proof into
    /// [`destroy_end`](Self::destroy_end) or [`reconnect_wire`](Self::reconnect_wire), each of
    /// which reads its target end back from it. Because the proof is the only key those two
    /// constructors accept and only this mints it, the disconnect-before-destroy and
    /// disconnect-before-reconnect orders are owned by the types, not by planner discipline.
    #[must_use]
    pub fn disconnect_wire_proving(a: WireEnd, b: WireEnd) -> (Self, WireDisconnected) {
        (Self::DisconnectWire { a, b }, WireDisconnected { a, b })
    }

    /// Destroys the freed end `side` of a disconnected wire, consuming the [`WireDisconnected`]
    /// proof [`disconnect_wire_proving`](Self::disconnect_wire_proving) minted and reading the
    /// end back from it (cross-dprc-links design D5; `link_lifecycle.qnt` `destroyEndAt`, which the
    /// MC enables connected-or-not — V-LINK-6 rev 1: the edge dies atomically with the endpoint).
    /// This constructor types the engine's stricter disconnect-before-destroy POLICY on top of that
    /// hardware face. Because the proof has no public constructor, a destroy
    /// without a prior disconnect does not typecheck — the fields a forged literal would name are
    /// private:
    ///
    /// ```compile_fail,E0451
    /// use dpaa2_api::plan::connect::{WireDisconnected, WireEnd, WireSide, WireTransition};
    /// use dpaa2_api::contract::fake::FakeBackend;
    /// use dpaa2_api::core::model::DpniId;
    /// // `WireDisconnected`'s fields are private and its only mint is `disconnect_wire_proving`,
    /// // so a forged proof naming a never-disconnected end does not construct (disconnect-before-destroy POLICY).
    /// let forged = WireDisconnected {
    ///     a: WireEnd { dpni: DpniId::new(0), container: FakeBackend::DEFAULT_ROOT },
    ///     b: WireEnd { dpni: DpniId::new(1), container: FakeBackend::DEFAULT_ROOT },
    /// };
    /// let _ = WireTransition::destroy_end(forged, WireSide::A);
    /// ```
    #[must_use]
    pub fn destroy_end(proof: WireDisconnected, side: WireSide) -> Self {
        Self::DestroyEnd { proof, side }
    }

    /// Reconnects the freed end `side` of a disconnected wire to `new_peer`, consuming the
    /// [`WireDisconnected`] proof (cross-dprc-links design D7; DPRC-I5 promoted;
    /// `link_lifecycle.qnt` `reconnectAfterDisconnectTest`). Cardinality-one lives in the type:
    /// only a disconnect mints the proof this demands, so reconnecting an end a standing wire
    /// still holds is unrepresentable — a reconnect requires a prior disconnect
    /// (disconnect-before-reconnect). The fresh-connect path for never-connected ends stays
    /// [`connect_wire`](Self::connect_wire); this builds a [`WireTransition::ConnectWire`] through
    /// it, so the ancestor resolution and the executor are the delivered ones, unreshaped:
    ///
    /// ```compile_fail,E0451
    /// use dpaa2_api::plan::connect::{WireDisconnected, WireEnd, WireSide, WireTransition};
    /// use dpaa2_api::core::model::{DpniId, DprcId};
    /// // No disconnect proof, no reconnect: a held end cannot be rewired without one (DPRC-I5).
    /// let root = DprcId::new(1);
    /// let forged = WireDisconnected {
    ///     a: WireEnd { dpni: DpniId::new(0), container: root },
    ///     b: WireEnd { dpni: DpniId::new(1), container: root },
    /// };
    /// let peer = WireEnd { dpni: DpniId::new(2), container: root };
    /// let _ = WireTransition::reconnect_wire(root, forged, WireSide::A, peer);
    /// ```
    // Proof consumed on purpose — the law's demand, as `Link::wire` consumes its `Interface`.
    #[allow(clippy::needless_pass_by_value)]
    #[must_use]
    pub fn reconnect_wire(
        root: DprcId,
        proof: WireDisconnected,
        side: WireSide,
        new_peer: WireEnd,
    ) -> Self {
        Self::connect_wire(root, proof.end(side), new_peer)
    }
}

// ---- the root-reconcile link pass's pure planner (cross-dprc-links task 5.2 Half B) ----

/// One dpni↔dpni link end as the root link pass sees it before it plans (cross-dprc-links design D2):
/// either resolved to its MC [`WireEnd`] (created and observed), or still pending — its dpni not yet
/// on the board, so the edge plans nothing until a later level-triggered pass resolves it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LinkEndState {
    /// The end's dpni is created and observed; this is its MC identity and container.
    Resolved(WireEnd),
    /// The end's dpni is not yet resolvable this pass — plan nothing for the edge.
    Pending,
}

/// A link end already connected to a peer other than the one the plan names (cross-dprc-links design D7;
/// DPRC-I5 disconnect-before-reconnect). The root link pass REFUSES this rather than emit a silent
/// rewire: a disconnect must precede the new connect (reconciler delta scenario "Reconnect without
/// disconnect is refused"). A typed value, never a silent overwrite.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct WireHeldRefusal {
    /// The held end — the one whose observed endpoint disagrees with the plan.
    pub end: WireEnd,
    /// The peer the end is observed connected to.
    pub observed_peer: ObjectRef,
    /// The peer the plan names for it, or `None` when that peer is not yet created — a mixed
    /// edge whose other end is still to-create (link-hardening review PASS2-F1; DPRC-I5).
    pub planned_peer: Option<ObjectRef>,
}

impl fmt::Display for WireHeldRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.planned_peer {
            Some(planned) => write!(
                f,
                "{} is connected to {} but the plan wires it to {}: disconnect it first",
                self.end.dpni, self.observed_peer, planned
            ),
            None => write!(
                f,
                "{} is connected to {} but the plan wires it to a peer not yet created: disconnect it first",
                self.end.dpni, self.observed_peer
            ),
        }
    }
}

/// What the root link pass plans for one dpni↔dpni edge (cross-dprc-links design D2).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum WirePlan {
    /// Issue this fresh connect — end `a` is unconnected and both ends are resolved.
    Connect(WireTransition),
    /// Nothing to do: an end is pending this pass, or end `a` is already wired to the planned peer
    /// (idempotence).
    Nothing,
    /// End `a` is held by a different peer than planned — refuse, never a silent rewire.
    HeldByOtherPeer(WireHeldRefusal),
}

impl WirePlan {
    /// The edge's disruption class (cross-dprc-links design D2; ADR-0015 decision 12), read
    /// through the [`LinkDryRunAction`] it lifts to, so the classing is spelled once.
    #[must_use]
    pub fn class(&self) -> Class {
        LinkDryRunAction::from(self).class()
    }
}

/// What the link pass does for one edge (cross-dprc-links task 5.5), the [`WirePlan`] outcome
/// lifted to the edge: a fresh connect, nothing (already wired), a pending end a later pass
/// resolves, or the typed held-end refusal. The ADR-0022 edge table reads its class.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum LinkDryRunAction {
    /// A connect would issue (fresh).
    Connect,
    /// Already wired to the planned peer — nothing to do.
    Converged,
    /// An end is not yet resident (a child dpni uncreated, or its container unobserved).
    Pending,
    /// An end is held by a different peer than planned (DPRC-I5).
    Held(WireHeldRefusal),
    /// A root dpni a demux or dpsw faces is absent, so the link pass creates it; a fresh
    /// downlink or member connect follows it (dpdmux-typestate design D9; bead dpaa2-controlplane-eim).
    CreateRootFabricDpni,
}

impl LinkDryRunAction {
    /// The action's disruption class (ADR-0015 decision 12): a fresh connect, or a root fabric
    /// dpni whose connect follows, brings a traffic path up, so it is [`Class::Disruptive`];
    /// everything else changes nothing — a held refusal is refused before the gate (DPRC-I5) —
    /// so it is [`Class::Hitless`].
    #[must_use]
    pub fn class(&self) -> Class {
        match self {
            Self::Connect | Self::CreateRootFabricDpni => Class::Disruptive,
            Self::Converged | Self::Pending | Self::Held(_) => Class::Hitless,
        }
    }
}

impl From<&WirePlan> for LinkDryRunAction {
    fn from(wp: &WirePlan) -> Self {
        match wp {
            WirePlan::Connect(_) => Self::Connect,
            WirePlan::Nothing => Self::Converged,
            WirePlan::HeldByOtherPeer(r) => Self::Held(*r),
        }
    }
}

/// Plans one dpni↔dpni edge from its two resolved-or-pending ends and BOTH ends' observed
/// connections (cross-dprc-links design D2/D7; DPRC-I5). Pure and sans-io: the plan surface
/// (cross-dprc-links task 5.5) reuses it so `intent apply` executes exactly what the plan renders. A pending end plans
/// [`WirePlan::Nothing`] (level-triggered — a later pass resolves it); an end already wired to the
/// planned peer plans nothing (idempotence); an end wired to a DIFFERENT peer — on EITHER side — is
/// [`WirePlan::HeldByOtherPeer`] (refused, never a silent rewire). A foreign-held `b` with a free
/// `a` names end `b`; the mid-transition asymmetry where `a` is free and `b` already names `a`
/// plans nothing (a later pass re-reads); only two free ends plan a fresh
/// [`WireTransition::connect_wire`] at the resolved common ancestor. The planned peer is end `b`'s
/// dpni as an [`ObjectRef`], the identity the `dprc connect` names; `root` is the run's root.
///
/// A mixed edge — exactly one end resolved — whose resolved end is observed connected to ANY peer
/// while its planned peer is still to-create is held with [`WireHeldRefusal::planned_peer`] `None`:
/// the observed peer is foreign by construction, since the planned peer does not exist yet
/// (link-hardening review PASS2-F1; DPRC-I5).
#[must_use]
pub fn plan_wire(
    root: DprcId,
    a: LinkEndState,
    b: LinkEndState,
    a_observed: Option<ObjectRef>,
    b_observed: Option<ObjectRef>,
) -> WirePlan {
    let (LinkEndState::Resolved(a), LinkEndState::Resolved(b)) = (a, b) else {
        // Mixed or fully-pending: a lone resolved end observed connected is foreign-held (its
        // planned peer is not yet created); every other mixed/pending shape plans nothing.
        let lone = match (a, b) {
            (LinkEndState::Resolved(end), _) => Some((end, a_observed)),
            (_, LinkEndState::Resolved(end)) => Some((end, b_observed)),
            _ => None,
        };
        return match lone {
            Some((end, Some(peer))) => WirePlan::HeldByOtherPeer(WireHeldRefusal {
                end,
                observed_peer: peer,
                planned_peer: None,
            }),
            _ => WirePlan::Nothing,
        };
    };
    let planned_peer = ObjectRef::new(Family::Dpni, b.dpni.into_inner());
    let a_ref = ObjectRef::new(Family::Dpni, a.dpni.into_inner());
    match edge_census(
        planned_peer,
        a_observed,
        b_observed.map(|peer| (peer, a_ref)),
    ) {
        EdgeCensus::Wired => WirePlan::Nothing,
        EdgeCensus::HeldA(peer) => WirePlan::HeldByOtherPeer(WireHeldRefusal {
            end: a,
            observed_peer: peer,
            planned_peer: Some(planned_peer),
        }),
        EdgeCensus::HeldB(peer) => WirePlan::HeldByOtherPeer(WireHeldRefusal {
            end: b,
            observed_peer: peer,
            planned_peer: Some(a_ref),
        }),
        EdgeCensus::Free => WirePlan::Connect(WireTransition::connect_wire(root, a, b)),
    }
}

/// What one edge's peer read-backs say, judged by [`edge_census`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EdgeCensus {
    /// Both ends free: a fresh connect.
    Free,
    /// Nothing to do: end `a` faces the planned peer, or end `b` already names end `a`.
    Wired,
    /// End `a` faces this peer, not the planned one.
    HeldA(ObjectRef),
    /// End `a` is free but end `b` faces this peer, not end `a`.
    HeldB(ObjectRef),
}

/// The peer census of one edge, keyed on the identities the read-backs report — the one
/// definition site [`plan_wire`] and the shared-uplink downlinks both read (dpdmux-typestate task 4.2;
/// bead dpaa2-controlplane-ckx). `a_observed` is end `a`'s observed peer, judged against
/// `planned_peer`; `b_check` is end `b`'s observed peer paired with the identity it should name
/// (end `a`), or `None` when end `b` is free or not read.
#[must_use]
pub fn edge_census(
    planned_peer: ObjectRef,
    a_observed: Option<ObjectRef>,
    b_check: Option<(ObjectRef, ObjectRef)>,
) -> EdgeCensus {
    match (a_observed, b_check) {
        (Some(peer), _) if peer == planned_peer => EdgeCensus::Wired,
        (Some(peer), _) => EdgeCensus::HeldA(peer),
        (None, Some((peer, a_ref))) if peer != a_ref => EdgeCensus::HeldB(peer),
        (None, Some(_)) => EdgeCensus::Wired,
        (None, None) => EdgeCensus::Free,
    }
}

/// One resolved dpni↔dpni link end for the root link pass (cross-dprc-links design D2): already
/// on the board, or a root-resident end absent that this pass creates with the planned block.
#[derive(Debug, PartialEq, Eq)]
pub enum LinkSlot<'a> {
    /// The end's dpni is already observed in its container.
    Have(WireEnd),
    /// A root-resident end absent from the board — created this pass with the planned block; a
    /// child deficit is never here (that stays population's job, level-triggered).
    CreateRoot {
        /// The construct (link-name) label the create stamps.
        label: &'a ConstructName,
        /// The planned create block.
        cfg: &'a DpniCfg,
    },
}

/// What the root pass resolved for one dpni↔dpni edge (cross-dprc-links design D2): its two
/// end slots, or a skip when an end is pending this pass (a child dpni not yet created, or a
/// child container not yet observed — a later level-triggered pass resolves it).
#[derive(Debug, PartialEq, Eq)]
pub enum LinkEdgePlan<'a> {
    /// An end is pending; the edge plans nothing this pass.
    Skip,
    /// Both ends are resolvable (present or a root create).
    Wire {
        /// One end (unordered — a wire has no direction).
        a: LinkSlot<'a>,
        /// The other end.
        b: LinkSlot<'a>,
    },
}

/// The end census of one dpni↔dpni edge (cross-dprc-links design D2; dpdmux-typestate task 1.2,
/// bead dpaa2-controlplane-ckx). Each end is its container id, planned block, and the observed row
/// [`pair_link_ends`](crate::plan::matcher::pair_link_ends) resolved for it — the one seam that pairs ends to
/// rows, wired peer first and each row claimed once (design D5; matcher-unification). Pure and
/// sans-io.
///
/// A resolved end is present; an absent end in `root`, the run's root, is created with the
/// planned block; an absent child end is pending, so the edge skips (population's job,
/// level-triggered). Ends sharing one container arrive as two distinct rows of the link-name multiset, so the same rule covers them.
#[must_use]
pub fn link_edge_plan<'a>(
    root: DprcId,
    label: &'a ConstructName,
    a: (DprcId, &'a DpniCfg, Option<ObjectRef>),
    b: (DprcId, &'a DpniCfg, Option<ObjectRef>),
) -> LinkEdgePlan<'a> {
    let end = |(id, cfg, row): (DprcId, &'a DpniCfg, Option<ObjectRef>)| match row {
        Some(r) => Some(LinkSlot::Have(WireEnd {
            dpni: DpniId::new(r.ordinal()),
            container: id,
        })),
        None => (id == root).then_some(LinkSlot::CreateRoot { label, cfg }),
    };
    match (end(a), end(b)) {
        (Some(a), Some(b)) => LinkEdgePlan::Wire { a, b },
        _ => LinkEdgePlan::Skip,
    }
}

/// A dpni↔dpni link pattern the MC refuses at actuation, surfaced as a typed value
/// (cross-dprc-links design D2; ADR-0013 §link) — never a silent drop, never a stringly
/// backend error. The plan surface pre-forbids no arrangement (the `LINK_I4` posture of
/// `models/families/link_lifecycle.qnt`: refusable moves are admitted and the MC refuses
/// them); a refusable connect is issued and its refusal is classified here, following the
/// `plan/dprc.rs` [`attribute_refusal`](crate::plan::dprc::attribute_refusal) idiom.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WireRefusal {
    /// A connect issued below the common ancestor (child-issued) refused No privilege
    /// (`0x4`) because the issuing child lacks `TOPOLOGY_CHANGES_ALLOWED`, while the same
    /// connect at the root ancestor is accepted (V-DPCI-1; docs/baseline/dprc.md connect
    /// rows). Issuing at the run's root is the resolution that avoids this pattern.
    ChildIssuedConnectUnprivileged,
}

/// Classifies an MC [`Error`] from a dpni↔dpni connect into a typed [`WireRefusal`], or
/// `None` when the error is not a wire-connect refusal (cross-dprc-links design D2; the
/// `plan/dprc.rs` [`attribute_refusal`](crate::plan::dprc::attribute_refusal) idiom). The
/// No-privilege (`0x4`) decode routes through the single core-side sentinel mapping
/// [`Refusal::from_status`](crate::families::dprc::Refusal::from_status) rather than
/// re-spelling the status byte (the classification lives once, core-side). An unrelated
/// error passes through as `None` — never swallowed, never collapsed to a backend string.
///
/// No production caller BY DESIGN: root-issued connects (at the run's root) cannot hit the
/// child-privilege pattern, so this is the typed carrier of the banked V-DPCI-1 refusal, consumed
/// by the `LINK_I4` property twin (`wire_refusal_attribution_is_total`).
#[must_use]
pub fn attribute_wire_refusal(error: &Error) -> Option<WireRefusal> {
    match error {
        Error::McStatus { status }
            if Refusal::from_status(*status) == Some(Refusal::TopologyLockGate) =>
        {
            Some(WireRefusal::ChildIssuedConnectUnprivileged)
        }
        _ => None,
    }
}

// ---- post-bind healing-policy obligations (cross-dprc-links design D5; ADR-0022 healing row) ----

/// The consented `Disruptive` rebind cycle (unbind → bind → re-observe) that discharges a
/// standing [`DeferredVisibility`] — the sole modeled discharge (cross-dprc-links design D5;
/// `models/families/link_lifecycle.qnt` `rebindDischargeAt`). One value stands for the whole
/// cycle; its private field binds it to the endpoint whose visibility it restores, so it is
/// minted only alongside its obligation in the [`PostBindCreate`] bundle, never alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RebindCycle {
    endpoint: WireEnd,
}

impl RebindCycle {
    /// The rebind's disruption class — always [`Class::Disruptive`] (cross-dprc-links design D5;
    /// the ADR-0015 decision 12 classing the consent gate reads). The cycle flaps the kernel
    /// face, so it is never hitless.
    #[must_use]
    pub fn class(&self) -> Class {
        Class::Disruptive
    }

    /// The endpoint whose visibility this cycle restores.
    #[must_use]
    pub fn endpoint(&self) -> WireEnd {
        self.endpoint
    }
}

/// The eager drift obligation a post-bind create carries (cross-dprc-links design D5; ADR-0017
/// healing policy; `models/families/link_lifecycle.qnt` `DeferredVisibility`): the object is
/// MC-accepted but kernel-invisible, so convergence is judged by re-observation after a scan,
/// never by the create's acceptance. The private field has no public constructor — the obligation
/// is minted only inside its [`PostBindCreate`] bundle by
/// [`create_resident_deferred`](crate::families::dprc::Container::create_resident_deferred), so an
/// obligation-less post-bind create is unrepresentable, not merely refused.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DeferredVisibility {
    endpoint: WireEnd,
}

impl DeferredVisibility {
    /// The endpoint the obligation names — the end whose re-observation discharges it.
    #[must_use]
    pub fn endpoint(&self) -> WireEnd {
        self.endpoint
    }
}

/// A post-bind create as the healing policy reifies it (cross-dprc-links design D5; ADR-0022
/// healing row): the eager [`DeferredVisibility`] obligation and its planned [`RebindCycle`]
/// discharge, minted together. The bundle IS the mechanism — both halves are built only here, by
/// [`create_resident_deferred`](crate::families::dprc::Container::create_resident_deferred), so
/// neither the obligation nor its discharge exists alone. Both fields are private: the obligation
/// is read through [`obligation`](Self::obligation), and the [`RebindCycle`] leaves the bundle
/// SOLELY through the free fn [`discharge`] — yielding the cycle IS the [`Class::Disruptive`]
/// consent gate (ADR-0015 decision 12), so no accessor returns it and no silent rebind is
/// representable (link-hardening task 2.1).
///
/// ```compile_fail
/// use dpaa2_api::families::dprc::{Container, Options, ResidentId, ResidentStep};
/// use dpaa2_api::plan::connect::WireEnd;
/// use dpaa2_api::contract::fake::FakeBackend;
/// use dpaa2_api::core::model::DpniId;
/// let created = Container::declare().create(Options::DEFAULT);
/// let populated = match created.create_resident(ResidentId::new(1)) {
///     ResidentStep::Placed(c) => c,
///     _ => unreachable!(),
/// };
/// let plugged = populated.plug();
/// let end = WireEnd { dpni: DpniId::new(2), container: FakeBackend::DEFAULT_ROOT };
/// let plan = plugged.create_resident_deferred(end);
/// // The discharge field is private and no accessor yields it: reaching the RebindCycle
/// // outside the `discharge` consent gate does not type-check (link-hardening task 2.1).
/// let _ = plan.discharge;
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PostBindCreate {
    obligation: DeferredVisibility,
    discharge: RebindCycle,
}

impl PostBindCreate {
    /// Mints the obligation and its discharge together for `endpoint`, both bound to it — the
    /// crate-internal mechanism the Plugged create face drives
    /// ([`create_resident_deferred`](crate::families::dprc::Container::create_resident_deferred)).
    #[must_use]
    pub(crate) fn new(endpoint: WireEnd) -> Self {
        Self {
            obligation: DeferredVisibility { endpoint },
            discharge: RebindCycle { endpoint },
        }
    }

    /// The eager obligation this create carries — the sole public read of the bundle. The
    /// [`RebindCycle`] discharge has no accessor; it leaves only through [`discharge`], the
    /// consent gate (link-hardening task 2.1).
    #[must_use]
    pub fn obligation(&self) -> DeferredVisibility {
        self.obligation
    }
}

/// The typed standing residues this surface may carry (cross-dprc-links design D5; the
/// pool-objects honest-residue idiom). One enum mirrors the model sum sum-for-sum
/// (`models/families/link_lifecycle.qnt` `WireResidue`): a [`StaleNode`](Self::StaleNode) left by
/// a lazy post-bind destroy, and a [`DeclinedVisibility`](Self::DeclinedVisibility) left when a
/// rebind's consent is declined. Neither blocks a convergence verdict; both stand indefinitely.
/// No reboot residue lives here — reboot residue stays exclusive to ADR-0020 pool shrink.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WireResidue {
    /// The destroy side: a kernel node lingering after an MC destroy in a bound container
    /// (lazy mirror, cross-dprc-links design D5). Blocks nothing, demands no discharge.
    StaleNode(WireEnd),
    /// The create side: a [`DeferredVisibility`] whose rebind consent was declined
    /// (cross-dprc-links design D5). The node stays kernel-invisible; no silent rebind fires.
    DeclinedVisibility(WireEnd),
}

impl fmt::Display for WireResidue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StaleNode(end) => write!(
                f,
                "stale node {} in {}: a kernel node lingering after destroy — blocks nothing, demands no discharge",
                end.dpni, end.container
            ),
            Self::DeclinedVisibility(end) => write!(
                f,
                "declined visibility {} in {}: the rebind consent was declined — the node stays kernel-invisible, no silent rebind",
                end.dpni, end.container
            ),
        }
    }
}

/// Judges consent for a post-bind create's [`RebindCycle`] discharge (cross-dprc-links task 3.4;
/// ADR-0015 decision 12): granted when `allowed` covers the cycle's [`Class::Disruptive`] through
/// the derived [`Ord`] gate, yielding the cycle; otherwise the obligation stands as a typed
/// [`WireResidue::DeclinedVisibility`] residue and nothing rebinds.
///
/// The model's `Consent = Granted | Declined` (`models/families/link_lifecycle.qnt`) folds into
/// the [`Class`] allow here deliberately — the consent judgment IS the ADR-0015 class gate, so no
/// parallel Rust `Consent` enum exists for a model-twin lint to expect.
///
/// # Errors
/// Returns [`WireResidue::DeclinedVisibility`] when `allowed` does not cover
/// [`Class::Disruptive`] — consent is declined, so the obligation stands and nothing rebinds.
pub fn discharge(plan: PostBindCreate, allowed: Class) -> Result<RebindCycle, WireResidue> {
    if allowed >= plan.discharge.class() {
        Ok(plan.discharge)
    } else {
        Err(WireResidue::DeclinedVisibility(plan.obligation.endpoint()))
    }
}

// ---- the population pass's child-keyed post-bind obligation (cross-dprc-links task 5.3) ----

/// The eager obligation a bound child's post-bind-created residents carry (ADR-0017 decision 3;
/// ADR-0022 healing row): they are MC-accepted but kernel-invisible until a scan. Keyed on the
/// child — its label and [`DprcId`] — not a per-resident endpoint, because one rebind cycle heals
/// the whole child and convergence is judged per-child by re-observation, so the child is the
/// resident-agnostic honest key a trio object, a dpio seat, or a dpni all ride alike. The
/// dpni-shaped [`DeferredVisibility`] stays the dpni↔dpni link-face obligation; this is its
/// population twin. A declined consent leaves this value standing as the typed residue.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ChildDeferredVisibility {
    label: ConstructName,
    child: DprcId,
}

impl ChildDeferredVisibility {
    /// Mints the eager obligation for a bound child's post-bind creates (ADR-0017 decision 3).
    #[must_use]
    pub fn new(label: ConstructName, child: DprcId) -> Self {
        Self { label, child }
    }

    /// The child's MC label.
    #[must_use]
    pub fn label(&self) -> &ConstructName {
        &self.label
    }

    /// The child's re-observation handle.
    #[must_use]
    pub fn child(&self) -> DprcId {
        self.child
    }
}

impl fmt::Display for ChildDeferredVisibility {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "child `{}` ({}): objects added after the bind stay hidden from the kernel until a disruptive rebind is allowed",
            self.label, self.child
        )
    }
}

/// The consented rebind cycle (unbind → bind → re-observe) that heals one bound child (ADR-0017
/// decision 3; ADR-0022 healing row): a single [`Class::Disruptive`] cycle for the whole child,
/// the population twin of the dpni-shaped [`RebindCycle`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ChildRebindCycle {
    label: ConstructName,
    child: DprcId,
}

impl ChildRebindCycle {
    /// The cycle's disruption class — always [`Class::Disruptive`]; it flaps the child's bind.
    #[must_use]
    pub fn class(&self) -> Class {
        Class::Disruptive
    }

    /// The child's MC label.
    #[must_use]
    pub fn label(&self) -> &ConstructName {
        &self.label
    }

    /// The child this cycle rebinds.
    #[must_use]
    pub fn child(&self) -> DprcId {
        self.child
    }
}

/// Judges consent for a bound child's rebind discharge (cross-dprc-links task 5.3; ADR-0015
/// decision 12): granted when `allowed` covers the cycle's [`Class::Disruptive`] through the
/// derived [`Ord`] gate, yielding the [`ChildRebindCycle`]; otherwise the obligation stands as the
/// typed [`ChildDeferredVisibility`] residue and nothing rebinds. The child-keyed twin of
/// [`discharge`] — one consent law, routed through the cycle's `class()`, never an inline check.
///
/// # Errors
/// Returns the standing [`ChildDeferredVisibility`] when `allowed` does not cover
/// [`Class::Disruptive`] — consent declined, so the residents stay kernel-invisible.
pub fn discharge_child(
    obligation: ChildDeferredVisibility,
    allowed: Class,
) -> Result<ChildRebindCycle, ChildDeferredVisibility> {
    let cycle = ChildRebindCycle {
        label: obligation.label.clone(),
        child: obligation.child,
    };
    if allowed >= cycle.class() {
        Ok(cycle)
    } else {
        Err(obligation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::fake::FakeBackend;

    #[test]
    fn every_legal_pair_accepts_in_both_orders() {
        for &(a, b) in &LEGAL_PAIRS {
            assert!(legal_pair(a, b), "{a:?}-{b:?}");
            assert!(legal_pair(b, a), "{b:?}-{a:?}");
        }
    }

    #[test]
    fn an_illegal_pair_refuses() {
        assert!(!legal_pair(Family::Dpbp, Family::Dpni));
        assert!(!legal_pair(Family::Dpni, Family::Dpbp));
    }

    #[test]
    fn dpdmux_facing_a_dpmac_demands_port_zero_in_both_orders() {
        assert!(legal_ports(Family::Dpdmux, 0, Family::Dpmac, 3));
        assert!(!legal_ports(Family::Dpdmux, 1, Family::Dpmac, 3));
        assert!(legal_ports(Family::Dpmac, 3, Family::Dpdmux, 0));
        assert!(!legal_ports(Family::Dpmac, 3, Family::Dpdmux, 1));
        // An unrestricted pair never fails on its ports.
        assert!(legal_ports(Family::Dpni, 2, Family::Dpmac, 5));
    }

    #[test]
    fn dpdmux_facing_a_dpni_refuses_port_zero_in_both_orders() {
        // The downlink half of `legalPorts` (dpdmux-typestate design D3).
        assert!(legal_ports(Family::Dpdmux, 1, Family::Dpni, 0));
        assert!(!legal_ports(Family::Dpdmux, 0, Family::Dpni, 0));
        assert!(legal_ports(Family::Dpni, 0, Family::Dpdmux, 2));
        assert!(!legal_ports(Family::Dpni, 0, Family::Dpdmux, 0));
    }

    #[test]
    fn severed_witness_is_demanded_only_by_the_dpmac_facing_dpni_and_dpdmux() {
        assert!(edge_demands_severed_witness(Family::Dpni, Family::Dpmac));
        assert!(edge_demands_severed_witness(Family::Dpmac, Family::Dpni));
        assert!(!edge_demands_severed_witness(Family::Dpni, Family::Dpni));
        assert!(edge_demands_severed_witness(Family::Dpdmux, Family::Dpmac));
        assert!(edge_demands_severed_witness(Family::Dpmac, Family::Dpdmux));
        assert!(!edge_demands_severed_witness(Family::Dpni, Family::Dpdmux));
        assert!(!edge_demands_severed_witness(Family::Dpni, Family::Dpsw));
        assert!(!edge_demands_severed_witness(Family::Dpsw, Family::Dpmac));
    }

    #[test]
    fn dpci_pair_priorities_agree_only_on_one_count() {
        // DPCI-I1 priority half (`families/dpci.qnt` `pairPrioritiesAgree`).
        assert!(dpci_pair_priorities_agree(1, 1));
        assert!(dpci_pair_priorities_agree(2, 2));
        assert!(!dpci_pair_priorities_agree(1, 2));
        assert!(!dpci_pair_priorities_agree(2, 1));
    }

    #[test]
    fn dpsw_port_bound_refuses_beyond_num_ifs() {
        // DPSW-I10 (`core/connect.qnt` `dpswPortBound`): a connect to dpsw.N.M accepts for
        // M < num_ifs and refuses at M >= num_ifs, the created port count being the bound.
        assert!(dpsw_port_bound(Family::Dpsw, 0, 2));
        assert!(dpsw_port_bound(Family::Dpsw, 1, 2));
        assert!(!dpsw_port_bound(Family::Dpsw, 2, 2));
        assert!(!dpsw_port_bound(Family::Dpsw, 9, 2));
        // A non-dpsw endpoint is never bounded by this switch-port law.
        assert!(dpsw_port_bound(Family::Dpmac, 9, 2));
        assert!(dpsw_port_bound(Family::Dpni, 9, 2));
    }

    #[test]
    fn policy_rows_match_the_adr_0022_table() {
        assert_eq!(
            reification_policy(Family::Dpni, Family::Dpmac),
            Some(ReificationPolicy::Defined {
                connect: ConnectAuthority::AncestorConnectThenKernelBind,
                teardown: TeardownLaw::SeveredWitness,
            })
        );
        // dpni↔dpni never demands a severed witness: disconnect-only teardown.
        assert_eq!(
            reification_policy(Family::Dpni, Family::Dpni),
            Some(ReificationPolicy::Defined {
                connect: ConnectAuthority::AncestorConnect,
                teardown: TeardownLaw::DisconnectOnly,
            })
        );
        for (a, b, teardown) in [
            (Family::Dpdmux, Family::Dpmac, TeardownLaw::SeveredWitness),
            (Family::Dpni, Family::Dpdmux, TeardownLaw::DestroyOnly),
        ] {
            assert_eq!(
                reification_policy(a, b),
                Some(ReificationPolicy::Defined {
                    connect: ConnectAuthority::AncestorConnect,
                    teardown,
                }),
                "{a:?}-{b:?}"
            );
            assert_eq!(reification_policy(b, a), reification_policy(a, b));
        }
        // Both dpsw edge kinds: ancestor connect, disconnect-only, no severed witness
        // (dpsw-typestate D5; ADR-0022).
        for (a, b) in [(Family::Dpni, Family::Dpsw), (Family::Dpsw, Family::Dpmac)] {
            assert_eq!(
                reification_policy(a, b),
                Some(ReificationPolicy::Defined {
                    connect: ConnectAuthority::AncestorConnect,
                    teardown: TeardownLaw::DisconnectOnly,
                }),
                "{a:?}-{b:?}"
            );
            assert_eq!(reification_policy(b, a), reification_policy(a, b));
        }
        // A legal kind without delivered machinery is an explicit variant, not `None`.
        assert_eq!(
            reification_policy(Family::Dpci, Family::Dpci),
            Some(ReificationPolicy::AwaitsOwnChange)
        );
        assert_eq!(reification_policy(Family::Dpbp, Family::Dpni), None);
    }

    #[test]
    fn the_policy_teardown_agrees_with_the_severed_predicate() {
        for &(a, b) in &LEGAL_PAIRS {
            let severed = matches!(
                reification_policy(a, b),
                Some(ReificationPolicy::Defined {
                    teardown: TeardownLaw::SeveredWitness,
                    ..
                })
            );
            assert_eq!(severed, edge_demands_severed_witness(a, b), "{a:?}-{b:?}");
        }
    }

    #[test]
    fn the_policy_teardown_agrees_with_the_destroy_only_predicate() {
        for &(a, b) in &LEGAL_PAIRS {
            let destroy_only = matches!(
                reification_policy(a, b),
                Some(ReificationPolicy::Defined {
                    teardown: TeardownLaw::DestroyOnly,
                    ..
                })
            );
            assert_eq!(destroy_only, edge_destroy_only(a, b), "{a:?}-{b:?}");
        }
    }

    // ---- dpni↔dpni wire representability, ancestor, refusal (cross-dprc-links task 3.2) ----

    fn end(dpni: u32, container: DprcId) -> WireEnd {
        WireEnd {
            dpni: DpniId::new(dpni),
            container,
        }
    }

    #[test]
    fn every_arrangement_connects_at_the_root_ancestor() {
        // root↔root, root↔child and child↔child all build the same ConnectWire shape, the
        // ancestor resolved to the root (cross-dprc-links design D2).
        let root = FakeBackend::DEFAULT_ROOT;
        let child_a = DprcId::new(2);
        let child_b = DprcId::new(3);
        for (left, right) in [(root, root), (root, child_a), (child_a, child_b)] {
            assert_eq!(
                WireTransition::connect_wire(DprcId::new(1), end(0, left), end(1, right)),
                WireTransition::ConnectWire {
                    a: end(0, left),
                    b: end(1, right),
                    ancestor: FakeBackend::DEFAULT_ROOT,
                }
            );
        }
    }

    #[test]
    fn two_root_ends_key_identically_to_cross_container_ends() {
        // Container-agnostic representability: two root-resident ends build a ConnectWire no
        // different in shape from a cross-container one — same variant, same resolved
        // ancestor, differing only in an end's container field (cross-dprc-links design D2).
        let root_root = WireTransition::connect_wire(
            DprcId::new(1),
            end(0, FakeBackend::DEFAULT_ROOT),
            end(1, FakeBackend::DEFAULT_ROOT),
        );
        let cross = WireTransition::connect_wire(
            DprcId::new(1),
            end(0, FakeBackend::DEFAULT_ROOT),
            end(1, DprcId::new(2)),
        );
        assert!(matches!(
            root_root,
            WireTransition::ConnectWire { ancestor, .. } if ancestor == FakeBackend::DEFAULT_ROOT
        ));
        assert!(matches!(
            cross,
            WireTransition::ConnectWire { ancestor, .. } if ancestor == FakeBackend::DEFAULT_ROOT
        ));
    }

    #[test]
    fn disconnect_carries_the_ends() {
        assert_eq!(
            WireTransition::disconnect_wire(
                end(0, FakeBackend::DEFAULT_ROOT),
                end(1, DprcId::new(2))
            ),
            WireTransition::DisconnectWire {
                a: end(0, FakeBackend::DEFAULT_ROOT),
                b: end(1, DprcId::new(2)),
            }
        );
    }

    // ---- plan laws: disconnect-before-destroy, disconnect-before-reconnect (cross-dprc-links task 3.5) ----
    // Negative face (no destroy/reconnect without a proof): the two `compile_fail` doctests.

    #[test]
    fn disconnect_proving_mints_a_proof_naming_both_ends() {
        let a = end(0, FakeBackend::DEFAULT_ROOT);
        let b = end(1, DprcId::new(2));
        let (step, proof) = WireTransition::disconnect_wire_proving(a, b);
        // The plain disconnect is the same step with the witness dropped.
        assert_eq!(step, WireTransition::disconnect_wire(a, b));
        assert_eq!(proof.ends(), (a, b));
        assert_eq!(proof.end(WireSide::A), a);
        assert_eq!(proof.end(WireSide::B), b);
    }

    #[test]
    fn destroy_with_proof_builds_and_names_the_freed_end() {
        let a = end(0, FakeBackend::DEFAULT_ROOT);
        let b = end(1, DprcId::new(2));
        let (_step, proof) = WireTransition::disconnect_wire_proving(a, b);
        let destroy = WireTransition::destroy_end(proof, WireSide::B);
        assert!(matches!(
            &destroy,
            WireTransition::DestroyEnd { proof, side: WireSide::B } if proof.end(WireSide::B) == b
        ));
    }

    #[test]
    fn reconnect_with_proof_builds_a_connect_for_the_freed_end() {
        // DPRC-I5: reconnect rewires the freed end through the fresh-connect builder (cross-dprc-links design D7).
        let a = end(0, FakeBackend::DEFAULT_ROOT);
        let b = end(1, DprcId::new(2));
        let peer = end(5, DprcId::new(3));
        let (_step, proof) = WireTransition::disconnect_wire_proving(a, b);
        let reconnect = WireTransition::reconnect_wire(DprcId::new(1), proof, WireSide::A, peer);
        assert_eq!(
            reconnect,
            WireTransition::connect_wire(DprcId::new(1), a, peer)
        );
        assert!(matches!(
            reconnect,
            WireTransition::ConnectWire { ancestor, .. } if ancestor == FakeBackend::DEFAULT_ROOT
        ));
    }

    #[test]
    fn connect_ancestor_is_the_root_for_any_pair() {
        assert_eq!(
            connect_ancestor(
                DprcId::new(1),
                FakeBackend::DEFAULT_ROOT,
                FakeBackend::DEFAULT_ROOT
            ),
            FakeBackend::DEFAULT_ROOT
        );
        assert_eq!(
            connect_ancestor(DprcId::new(1), DprcId::new(2), DprcId::new(3)),
            FakeBackend::DEFAULT_ROOT
        );
        assert_eq!(
            connect_ancestor(DprcId::new(1), FakeBackend::DEFAULT_ROOT, DprcId::new(9)),
            FakeBackend::DEFAULT_ROOT
        );
    }

    // A run opened at another root connects there (object-mutations task 3.9.3).
    #[test]
    fn connect_ancestor_is_the_run_root_on_another_root() {
        let root = DprcId::new(5);
        for (left, right) in [
            (root, root),
            (root, DprcId::new(6)),
            (DprcId::new(6), DprcId::new(7)),
        ] {
            assert_eq!(connect_ancestor(root, left, right), root);
        }
        assert!(matches!(
            plan_wire(
                root,
                LinkEndState::Resolved(end(0, root)),
                LinkEndState::Resolved(end(1, DprcId::new(6))),
                None,
                None
            ),
            WirePlan::Connect(WireTransition::ConnectWire { ancestor, .. }) if ancestor == root
        ));
    }

    // Only an absent end in the run's root is created (object-mutations task 3.9.3); an absent
    // end in dprc.1 is a child end there, so it is pending.
    #[test]
    fn link_edge_plan_creates_absent_ends_in_the_run_root_only() {
        let (label, cfg) = (ConstructName::from("wire"), DpniCfg::defaults());
        let root = DprcId::new(5);
        let create = || LinkSlot::CreateRoot {
            label: &label,
            cfg: &cfg,
        };
        assert_eq!(
            link_edge_plan(
                root,
                &label,
                (root, &cfg, None),
                (root, &cfg, Some(dpni(4)))
            ),
            LinkEdgePlan::Wire {
                a: create(),
                b: have(4, root)
            }
        );
        assert_eq!(
            link_edge_plan(
                root,
                &label,
                (DprcId::new(1), &cfg, None),
                (root, &cfg, None)
            ),
            LinkEdgePlan::Skip
        );
    }

    #[test]
    fn child_issued_connect_no_privilege_is_a_typed_refusal() {
        // V-DPCI-1: child-issued connect refused No privilege (0x4) without
        // TOPOLOGY_CHANGES_ALLOWED surfaces as the typed pattern (cross-dprc-links design D2).
        assert_eq!(
            attribute_wire_refusal(&Error::McStatus { status: 0x4 }),
            Some(WireRefusal::ChildIssuedConnectUnprivileged)
        );
    }

    #[test]
    fn an_unrelated_error_passes_through_as_none() {
        // The plan/dprc.rs idiom: an error that is not a wire-connect refusal is not
        // classified — it passes through as None, never collapsed to a backend string.
        assert_eq!(
            attribute_wire_refusal(&Error::McStatus { status: 0x8 }),
            None
        );
        assert_eq!(attribute_wire_refusal(&Error::Backend("boom".into())), None);
    }

    // ---- the root link pass's pure planner (cross-dprc-links task 5.2 Half B) ----

    fn peer_ref(dpni: u32) -> ObjectRef {
        ObjectRef::new(Family::Dpni, dpni)
    }

    #[test]
    fn plan_wire_fresh_connect_when_unconnected_and_both_resolved() {
        // Both ends resolved, end a unconnected: a fresh connect at the ancestor (cross-dprc-links design D2).
        let a = end(0, FakeBackend::DEFAULT_ROOT);
        let b = end(1, FakeBackend::DEFAULT_ROOT);
        assert_eq!(
            plan_wire(
                DprcId::new(1),
                LinkEndState::Resolved(a),
                LinkEndState::Resolved(b),
                None,
                None
            ),
            WirePlan::Connect(WireTransition::connect_wire(DprcId::new(1), a, b))
        );
    }

    #[test]
    fn plan_wire_already_connected_to_the_planned_peer_plans_nothing() {
        // Idempotence: end a already wired to the planned peer, so the re-run issues nothing.
        let a = end(0, FakeBackend::DEFAULT_ROOT);
        let b = end(1, DprcId::new(2));
        assert_eq!(
            plan_wire(
                DprcId::new(1),
                LinkEndState::Resolved(a),
                LinkEndState::Resolved(b),
                Some(peer_ref(1)),
                Some(peer_ref(0))
            ),
            WirePlan::Nothing
        );
    }

    #[test]
    fn plan_wire_held_by_a_different_peer_is_refused() {
        // DPRC-I5: end a is wired to a different peer than planned, so the pass refuses — never a silent rewire.
        let a = end(0, FakeBackend::DEFAULT_ROOT);
        let b = end(1, FakeBackend::DEFAULT_ROOT);
        assert_eq!(
            plan_wire(
                DprcId::new(1),
                LinkEndState::Resolved(a),
                LinkEndState::Resolved(b),
                Some(peer_ref(9)),
                None
            ),
            WirePlan::HeldByOtherPeer(WireHeldRefusal {
                end: a,
                observed_peer: peer_ref(9),
                planned_peer: Some(peer_ref(1)),
            })
        );
    }

    #[test]
    fn plan_wire_foreign_held_b_names_end_b() {
        // DPRC-I5 on the b side: a free, b foreign-held → refuse naming end b (cross-dprc-links design D7).
        let a = end(0, FakeBackend::DEFAULT_ROOT);
        let b = end(1, FakeBackend::DEFAULT_ROOT);
        assert_eq!(
            plan_wire(
                DprcId::new(1),
                LinkEndState::Resolved(a),
                LinkEndState::Resolved(b),
                None,
                Some(peer_ref(9))
            ),
            WirePlan::HeldByOtherPeer(WireHeldRefusal {
                end: b,
                observed_peer: peer_ref(9),
                planned_peer: Some(peer_ref(0)),
            })
        );
    }

    #[test]
    fn plan_wire_asymmetric_b_already_names_a_plans_nothing() {
        // Mid-transition asymmetry (a free, b already names a): level-triggered, this pass plans nothing.
        let a = end(0, FakeBackend::DEFAULT_ROOT);
        let b = end(1, FakeBackend::DEFAULT_ROOT);
        assert_eq!(
            plan_wire(
                DprcId::new(1),
                LinkEndState::Resolved(a),
                LinkEndState::Resolved(b),
                None,
                Some(peer_ref(0))
            ),
            WirePlan::Nothing
        );
    }

    #[test]
    fn plan_wire_pending_end_plans_nothing() {
        // A pending end plans nothing this pass; the level-triggered re-run resolves it.
        let a = end(0, FakeBackend::DEFAULT_ROOT);
        assert_eq!(
            plan_wire(
                DprcId::new(1),
                LinkEndState::Resolved(a),
                LinkEndState::Pending,
                None,
                None
            ),
            WirePlan::Nothing
        );
        assert_eq!(
            plan_wire(
                DprcId::new(1),
                LinkEndState::Pending,
                LinkEndState::Pending,
                None,
                None
            ),
            WirePlan::Nothing
        );
    }

    // ---- the link end census (dpdmux-typestate task 1.2; design D5; matcher-unification) ----

    fn have(dpni: u32, container: DprcId) -> LinkSlot<'static> {
        LinkSlot::Have(end(dpni, container))
    }

    fn dpni(ordinal: u32) -> ObjectRef {
        ObjectRef::new(Family::Dpni, ordinal)
    }

    #[test]
    fn same_container_root_deficit_creates_and_two_rows_connect() {
        let (label, cfg) = (ConstructName::from("wire"), DpniCfg::defaults());
        let census = |a, b| {
            link_edge_plan(
                DprcId::new(1),
                &label,
                (FakeBackend::DEFAULT_ROOT, &cfg, a),
                (FakeBackend::DEFAULT_ROOT, &cfg, b),
            )
        };
        let create = || LinkSlot::CreateRoot {
            label: &label,
            cfg: &cfg,
        };
        assert_eq!(
            census(None, None),
            LinkEdgePlan::Wire {
                a: create(),
                b: create()
            }
        );
        assert_eq!(
            census(Some(dpni(4)), None),
            LinkEdgePlan::Wire {
                a: have(4, FakeBackend::DEFAULT_ROOT),
                b: create()
            }
        );
        assert_eq!(
            census(Some(dpni(4)), Some(dpni(7))),
            LinkEdgePlan::Wire {
                a: have(4, FakeBackend::DEFAULT_ROOT),
                b: have(7, FakeBackend::DEFAULT_ROOT)
            }
        );
    }

    #[test]
    fn same_child_container_connects_two_rows_and_skips_a_deficit() {
        let (label, cfg) = (ConstructName::from("wire"), DpniCfg::defaults());
        let child = DprcId::new(3);
        let census =
            |a, b| link_edge_plan(DprcId::new(1), &label, (child, &cfg, a), (child, &cfg, b));
        assert_eq!(census(None, None), LinkEdgePlan::Skip);
        assert_eq!(census(Some(dpni(4)), None), LinkEdgePlan::Skip);
        assert_eq!(
            census(Some(dpni(4)), Some(dpni(7))),
            LinkEdgePlan::Wire {
                a: have(4, child),
                b: have(7, child)
            }
        );
    }

    #[test]
    fn distinct_containers_resolve_per_end() {
        let (label, cfg) = (ConstructName::from("wire"), DpniCfg::defaults());
        let child = DprcId::new(3);
        // Observed child row → Have; absent root end → CreateRoot.
        assert_eq!(
            link_edge_plan(
                DprcId::new(1),
                &label,
                (child, &cfg, Some(dpni(5))),
                (FakeBackend::DEFAULT_ROOT, &cfg, None)
            ),
            LinkEdgePlan::Wire {
                a: have(5, child),
                b: LinkSlot::CreateRoot {
                    label: &label,
                    cfg: &cfg
                },
            }
        );
        // An absent child end is pending, whatever the root end resolves to.
        assert_eq!(
            link_edge_plan(
                DprcId::new(1),
                &label,
                (FakeBackend::DEFAULT_ROOT, &cfg, Some(dpni(4))),
                (child, &cfg, None)
            ),
            LinkEdgePlan::Skip
        );
    }

    #[test]
    fn wire_plan_class_and_lift_per_variant() {
        // Only a fresh connect is Disruptive; a held refusal changes nothing (ADR-0015 decision 12; DPRC-I5).
        let a = end(0, FakeBackend::DEFAULT_ROOT);
        let b = end(1, FakeBackend::DEFAULT_ROOT);
        let held = WireHeldRefusal {
            end: a,
            observed_peer: peer_ref(9),
            planned_peer: Some(peer_ref(1)),
        };
        for (wp, action, class) in [
            (
                WirePlan::Connect(WireTransition::connect_wire(DprcId::new(1), a, b)),
                LinkDryRunAction::Connect,
                Class::Disruptive,
            ),
            (
                WirePlan::Nothing,
                LinkDryRunAction::Converged,
                Class::Hitless,
            ),
            (
                WirePlan::HeldByOtherPeer(held),
                LinkDryRunAction::Held(held),
                Class::Hitless,
            ),
        ] {
            assert_eq!(LinkDryRunAction::from(&wp), action);
            assert_eq!(wp.class(), class);
        }
        assert_eq!(LinkDryRunAction::Pending.class(), Class::Hitless);
    }

    // ---- post-bind create discharge (cross-dprc-links task 3.4; reconciler reqs 4-5) ----

    #[test]
    fn consent_covering_disruptive_yields_the_rebind_cycle() {
        // Granted == an allow covering Disruptive via Class's derived Ord (cross-dprc-links design D5).
        let there = end(2, FakeBackend::DEFAULT_ROOT);
        let cycle = discharge(PostBindCreate::new(there), Class::Disruptive)
            .expect("a Disruptive allow discharges");
        assert_eq!(cycle.class(), Class::Disruptive);
        assert_eq!(cycle.endpoint(), there);
    }

    #[test]
    fn consent_below_disruptive_declines_to_typed_residue() {
        // A sub-Disruptive allow declines to a typed residue, never a silent rebind (cross-dprc-links design D5).
        let there = end(2, DprcId::new(2));
        for allowed in [Class::Hitless, Class::Boundary] {
            let residue = discharge(PostBindCreate::new(there), allowed)
                .expect_err("a sub-Disruptive allow declines");
            assert_eq!(residue, WireResidue::DeclinedVisibility(there));
            // The residue renders the declined end (the StaleNode mirror's Display twin).
            assert!(residue.to_string().contains("dpni.2"));
        }
    }

    #[test]
    fn child_consent_covering_disruptive_yields_the_rebind_cycle() {
        let obligation = ChildDeferredVisibility::new("router".into(), DprcId::new(3));
        let cycle = discharge_child(obligation, Class::Disruptive)
            .expect("a Disruptive allow discharges the child rebind");
        assert_eq!(cycle.class(), Class::Disruptive);
        assert_eq!(cycle.child(), DprcId::new(3));
        assert_eq!(cycle.label().as_str(), "router");
    }

    #[test]
    fn child_consent_below_disruptive_declines_to_the_standing_obligation() {
        for allowed in [Class::Hitless, Class::Boundary] {
            let obligation = ChildDeferredVisibility::new("router".into(), DprcId::new(3));
            let residue = discharge_child(obligation, allowed)
                .expect_err("a sub-Disruptive allow declines the child rebind");
            assert_eq!(residue.child(), DprcId::new(3));
            assert!(residue.to_string().contains("router"));
            assert!(residue.to_string().contains("hidden from the kernel"));
        }
    }
}
