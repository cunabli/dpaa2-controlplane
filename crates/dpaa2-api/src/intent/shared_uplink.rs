use crate::core::types::{ConstructName, TenantName};

/// A shared uplink: one dpmac feeding N consumer dpnis through a dpdmux
/// (design D5 (dpdmux-typestate); `types.qnt` `SharedUplink`). The operator states two knobs.
/// `steered_by` names the tenant that steers the demux at runtime; its dataplane picks
/// the method from the DPDMUX-I1 matrix (the `derive` module), so a restool-only owner
/// has no spelling. `consumers` lists the tenants that each derive one downlink dpni,
/// and `uplink` names the declared port whose dpmac the demux shares. Consumer order
/// numbers the downlink interfaces (a structural index, like fabric members); dpni
/// ordinals come from the construct NAME (ADR-0015 decision 5). VEB is pinned: VEPA
/// stays out until a consumer drives it, the design D5 (dpdmux-typestate) revisit trigger.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SharedUplink {
    /// The shared uplink's name (its construct identity, and the dpdmux provenance key).
    pub name: ConstructName,
    /// The tenant that steers the demux.
    pub steered_by: TenantName,
    /// The declared port whose dpmac is the demux's interface 0.
    pub uplink: ConstructName,
    /// The consumer tenants, in declaration order (downlink interfaces 1..N).
    pub consumers: Vec<TenantName>,
    /// An accepted `renamed = { from }` clause — the shared uplink's prior name, or
    /// `None` when absent (ADR-0015 decision 10). For the rename matcher only;
    /// [`compile`](crate::intent::refuse::compile) ignores it.
    pub renamed: Option<ConstructName>,
}
