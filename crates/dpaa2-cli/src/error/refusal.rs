//! A refusal in plain words: its catalogue detail with the `{field}` slots filled from the
//! refusal's own values (nested-cli task 3.1.2; nested-cli task 3.3).

use std::collections::BTreeSet;
use std::path::PathBuf;

use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, Endpoint, MacAddr, ObjectRef};
use dpaa2_api::core::types::{ConstructName, TenantName};
use dpaa2_api::families::dpdmux::{IllegalEdge, InterfaceOverflow};
use dpaa2_api::families::dpio::{SeatCeilingExceeded, SeatRegime};
use dpaa2_api::families::dpni::{DeadOptionRefusal, ObservationDiff};
use dpaa2_api::families::pool_lifecycle::{PoolFamily, RawDriver, RawLabel, ShrinkBelowDraw};
use dpaa2_api::intent::compiled::BindingRegime;
use dpaa2_api::intent::refuse::{Referrer, Refusal};
use dpaa2_api::intent::{Dataplane, Member};
use dpaa2_api::plan::Class;
use dpaa2_api::plan::RebuildRefusal;
use dpaa2_api::plan::admission::AdmissionRefusal;
use dpaa2_api::plan::connect::{ChildDeferredVisibility, WireEnd, WireHeldRefusal};
use dpaa2_api::plan::dpdmux::MuxRefusal;
use dpaa2_api::plan::dprc::{Attribution, OptionBit};
use dpaa2_api::plan::dpsw::PortOverflow;
use dpaa2_tools::orchestration::passes::{
    ContainerOutcome, DemuxOutcome, FamilyPruneOutcome, LinkOutcome, Outcome, PoolOutcome,
    PopulationOutcome, PruneOutcome, ReifyRefusal, RootDpniPruneOutcome, SwitchOutcome,
};

use super::mapping::{Code, Coded};

/// What one refusal variant offers its detail: the slots, the fields it leaves unused with
/// the reason, and the object template.
#[derive(Debug)]
pub struct Row {
    /// The variant's name, as the library lists it.
    pub variant: &'static str,
    /// The slot names: its fields, then the derived slot, if any.
    pub slots: &'static [&'static str],
    /// The fields no detail may name, each with its reason.
    pub unused: &'static [(&'static str, &'static str)],
    /// The object, as a template over the same slots; none when the refusal has no object.
    pub object: Option<&'static str>,
}

/// A value as a detail slot shows it.
trait Slot {
    fn slot(&self) -> String;
}

macro_rules! displayed {
    ($($type:ty),*) => {
        $(impl Slot for $type {
            fn slot(&self) -> String {
                self.to_string()
            }
        })*
    };
}

displayed!(
    ConstructName,
    TenantName,
    String,
    DpmacId,
    DpniId,
    DprcId,
    MacAddr,
    ObjectRef,
    Endpoint,
    Class,
    Family,
    i64,
    u32,
    u16,
    u8
);

/// A label the board reads is its text, or the word `empty` when it has none.
impl Slot for RawLabel {
    fn slot(&self) -> String {
        if self.is_empty() {
            "empty".to_owned()
        } else {
            self.as_str().to_owned()
        }
    }
}

/// A driver is its name.
impl Slot for RawDriver {
    fn slot(&self) -> String {
        self.as_str().to_owned()
    }
}

/// A yes-or-no fact is its report cell.
impl Slot for bool {
    fn slot(&self) -> String {
        crate::report::Value::cell(self)
    }
}

/// A binding regime is the driver it binds to.
impl Slot for BindingRegime {
    fn slot(&self) -> String {
        self.driver().to_owned()
    }
}

/// A path is its text.
impl Slot for PathBuf {
    fn slot(&self) -> String {
        self.display().to_string()
    }
}

/// An io error is the system's words.
impl Slot for std::io::Error {
    fn slot(&self) -> String {
        system_reason(self)
    }
}

/// The system's words for `error`, without the errno suffix a detail cannot carry.
#[must_use]
pub fn system_reason(error: &std::io::Error) -> String {
    let reason = error.to_string();
    reason
        .split(" (os error")
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// A link end is its dpni.
impl Slot for WireEnd {
    fn slot(&self) -> String {
        self.dpni.to_string()
    }
}

/// The peer the intent wires an end to, when that peer exists yet.
impl Slot for Option<ObjectRef> {
    fn slot(&self) -> String {
        self.map_or_else(
            || "a peer not yet created".to_owned(),
            |peer| peer.to_string(),
        )
    }
}

/// A container a rebind would make visible is its board id; the residue's own text carries an
/// internal reference.
impl Slot for ChildDeferredVisibility {
    fn slot(&self) -> String {
        self.child().to_string()
    }
}

/// Read-back differences are each field with its planned and read value, joined with `; `.
impl Slot for Vec<ObservationDiff> {
    fn slot(&self) -> String {
        self.iter()
            .map(|diff| {
                format!(
                    "{}: planned {}, read {}",
                    diff.field, diff.desired, diff.observed
                )
            })
            .collect::<Vec<_>>()
            .join("; ")
    }
}

/// A list joins its items with `, `.
impl<T: Slot> Slot for Vec<T> {
    fn slot(&self) -> String {
        self.iter().map(Slot::slot).collect::<Vec<_>>().join(", ")
    }
}

/// A set joins its items with `, `, in order.
impl<T: Slot> Slot for BTreeSet<T> {
    fn slot(&self) -> String {
        self.iter().map(Slot::slot).collect::<Vec<_>>().join(", ")
    }
}

/// A seat regime is the kind of consumer the seats serve.
impl Slot for SeatRegime {
    fn slot(&self) -> String {
        match self {
            Self::KernelSeat => "kernel",
            Self::DpdkSeat => "userspace-poll",
        }
        .to_owned()
    }
}

/// A container permission is its plain name.
impl Slot for OptionBit {
    fn slot(&self) -> String {
        match self {
            Self::Spawn => "spawn",
            Self::Alloc => "allocation",
            Self::TopologyChanges => "topology-changes",
        }
        .to_owned()
    }
}

/// A pool family is its object family's name.
impl Slot for PoolFamily {
    fn slot(&self) -> String {
        self.name().to_ascii_lowercase()
    }
}

impl Slot for Referrer {
    fn slot(&self) -> String {
        match self {
            Self::Port(name) => format!("port '{name}'"),
            Self::LinkEnd(name) => format!("link '{name}'"),
            Self::Fabric(name) => format!("fabric '{name}'"),
            Self::Crypto(tenant) => format!("crypto block of tenant '{tenant}'"),
            Self::Extra(tenant) => format!("extra of tenant '{tenant}'"),
            Self::Pool(tenant) => format!("pool of tenant '{tenant}'"),
        }
    }
}

impl Slot for Member {
    fn slot(&self) -> String {
        match self {
            Self::Port(name) => format!("port '{name}'"),
            Self::Tenant(name) => format!("tenant '{name}'"),
            Self::Fabric(name) => format!("fabric '{name}'"),
        }
    }
}

/// The spelling the intent file uses for the dataplane.
impl Slot for Dataplane {
    fn slot(&self) -> String {
        match self {
            Self::KernelNetlink => "kernel-netlink",
            Self::UserspacePoll => "userspace-poll",
            Self::UserspaceEvent => "userspace-event",
            _ => "unknown",
        }
        .to_owned()
    }
}

/// A port whose interface still carries another name after the host step asked udev to give it
/// the declared one (nested-cli task 4.2).
#[derive(Debug)]
pub struct NameKept {
    /// The declared port, whose name the interface should carry.
    pub port: ConstructName,
    /// The name the kernel gives the interface after the host step.
    pub interface: String,
}

/// An object a read named that the container it was looked up in does not hold
/// (nested-cli task 5.1).
#[derive(Debug)]
pub struct ObjectNotFound {
    /// The object asked for.
    pub object: ObjectRef,
    /// The container it was looked up in.
    pub container: String,
}

/// A read of a family's attributes that the backend in use does not support yet
/// (nested-cli task 6.1).
#[derive(Debug)]
pub struct ReadNotSupported {
    /// The family whose attributes were read.
    pub family: Family,
}

/// An object whose facts the board would not give through its container's device, or the
/// root container's device that would not open (nested-cli task 5.5; nested-cli task 5.5.1).
#[derive(Debug)]
pub struct BoardNotAccessible {
    /// The object read, or the device opened.
    pub object: String,
    /// Why the read did not happen, in the library's words.
    pub reason: String,
}

/// A library error raised while one step of a run acted (nested-cli task 6.3.4).
#[derive(Debug)]
pub struct Halted {
    /// What the run was doing, in the catalogue's words.
    pub step: String,
    /// The error's own sentence.
    pub reason: String,
}

/// A failure whose detail fills its code's catalogue sentence from the failure's own values.
pub trait Detailed {
    /// The row of the failure and its slot values, or none for a variant the table lacks.
    fn parts(&self) -> Option<(&'static Row, Vec<(&'static str, String)>)>;
}

/// `details!` states each failure's facts once, one row per variant of an `enum`, or one row
/// for a `struct`:
///
/// `Variant { field, field as slot } unused { field: "reason" } derived { slot = value }
/// object "template";`
///
/// A field fills the slot of its own name, or the slot named after `as`; a tuple field is
/// named by its index and always takes `as`. The `unused`, `derived` and `object` parts are
/// optional. The fields are matched without `..`, so a field
/// the library adds fails the build until its row offers or leaves it.
macro_rules! details {
    () => {};
    (enum $type:ident { $(
        $variant:ident { $($field:tt $(as $slot:ident)?),* }
        $(unused { $($unused:ident: $reason:literal),* })?
        $(derived { $($derived:ident = $value:expr),* })?
        $(object $object:literal)?;
    )* } $($rest:tt)*) => {
        impl Detailed for $type {
            #[allow(unreachable_patterns)] // a table may cover every variant
            fn parts(&self) -> Option<(&'static Row, Vec<(&'static str, String)>)> {
                match self {
                    $(Self::$variant {
                        $($field: details!(@bind $field $($slot)?),)* $($($unused: _,)*)?
                    } => details!(@row
                        stringify!($variant),
                        [$($field $(as $slot)?),*],
                        [$($($unused: $reason),*)?],
                        [$($($derived = $value),*)?],
                        [$($object)?]
                    ),)*
                    _ => None,
                }
            }
        }
        details!($($rest)*);
    };
    (struct $type:ident { $($field:ident $(as $slot:ident)?),* }
        $(unused { $($unused:ident: $reason:literal),* })?
        $(derived { $($derived:ident = $value:expr),* })?
        $(object $object:literal)?;
        $($rest:tt)*
    ) => {
        impl Detailed for $type {
            fn parts(&self) -> Option<(&'static Row, Vec<(&'static str, String)>)> {
                let Self { $($field: details!(@bind $field $($slot)?),)* $($($unused: _,)*)? } =
                    self;
                details!(@row
                    stringify!($type),
                    [$($field $(as $slot)?),*],
                    [$($($unused: $reason),*)?],
                    [$($($derived = $value),*)?],
                    [$($object)?]
                )
            }
        }
        details!($($rest)*);
    };
    (@row $variant:expr,
        [$($field:tt $(as $slot:ident)?),*],
        [$($unused:ident: $reason:literal),*],
        [$($derived:ident = $value:expr),*],
        [$($object:literal)?]
    ) => {{
        const ROW: Row = Row {
            variant: $variant,
            slots: &[$(details!(@slot $field $($slot)?),)* $(stringify!($derived),)*],
            unused: &[$((stringify!($unused), $reason),)*],
            object: details!(@object $($object)?),
        };
        let slots = vec![
            $((details!(@slot $field $($slot)?), Slot::slot(details!(@bind $field $($slot)?))),)*
            $((stringify!($derived), ($value).to_string()),)*
        ];
        Some((&ROW, slots))
    }};
    (@slot $field:tt) => { stringify!($field) };
    (@slot $field:tt $slot:ident) => { stringify!($slot) };
    (@bind $field:ident) => { $field };
    (@bind $field:tt $slot:ident) => { $slot };
    (@object) => { None };
    (@object $object:literal) => { Some($object) };
}

details! {
enum Refusal {
    TenantAbsent { referrer, tenant } object "{referrer}";
    MemberUnresolved { fabric, member } object "fabric '{fabric}'";
    SelfMember { fabric, member } object "fabric '{fabric}'";
    CoLocatedConstruct { construct, tenants } object "'{construct}'";
    Unanchored { port, dpmac } object "port '{port}'";
    Reserved { port, dpmac, why as reason } object "port '{port}'";
    Foreign { port, dpmac, owner } object "port '{port}'";
    DoubleClaimed { dpmac, constructs } object "{dpmac}";
    OverRate { port, rate, max_rate } object "port '{port}'";
    FabricNotKernelForwarded { fabric, forwarded_by } object "fabric '{fabric}'";
    PortTenantMismatch { fabric, port, tenant } object "fabric '{fabric}'";
    UnsupportedEdge { fabric, member } object "fabric '{fabric}'";
    MacTableOverflow { fabric, num_ifs, mac_table_size, bound }
        derived { total = u64::from(*mac_table_size) * u64::from(*num_ifs) }
        object "fabric '{fabric}'";
    FabricMemberOverflow { fabric, num_ifs, bound } object "fabric '{fabric}'";
    MacTableOnSoftwareFabric { fabric } object "fabric '{fabric}'";
    EmptyFabric { fabric } object "fabric '{fabric}'";
    UnknownRateClass { tenant, rates } object "tenant '{tenant}'";
    CoreBudgetExceeded { tenant, t, max_cores } object "tenant '{tenant}'";
    QueueEnvelopeExceeded { tenant, num_queues, hi } object "tenant '{tenant}'";
    ExtraNotCompanion { tenant, family } object "tenant '{tenant}'";
    ExtraNotPositive { tenant, family, count } object "tenant '{tenant}'";
    CryptoFlowsNotPositive { tenant, ordinal, flows } object "tenant '{tenant}'";
    CryptoFlowsOverDevice { tenant, ordinal, flows, max_flows } object "tenant '{tenant}'";
    Infeasible { family, needed, available } object "{family}";
    UnpricedDataplane { tenant, dataplane } object "tenant '{tenant}'";
    HolderNotPublic { tenant, holder } object "tenant '{tenant}'";
    PoolChain { tenant, holder } object "tenant '{tenant}'";
    PoolDataplaneMismatch { tenant, drawer, holder } object "tenant '{tenant}'";
    LinkSelfLoop { link } object "link '{link}'";
    RenameDoubleClaim { construct, from } object "'{construct}'";
    KernelDeclared {};
    SteeringTenantUnresolved { shared_uplink, tenant } object "shared uplink '{shared_uplink}'";
    UplinkUnresolved { shared_uplink, port } object "shared uplink '{shared_uplink}'";
    ConsumerUnresolved { shared_uplink, tenant } object "shared uplink '{shared_uplink}'";
    EmptySharedUplink { shared_uplink } object "shared uplink '{shared_uplink}'";
    DuplicateConsumer { shared_uplink, tenant } object "shared uplink '{shared_uplink}'";
    ConsumerOverflow { shared_uplink, num_ifs, bound } object "shared uplink '{shared_uplink}'";
    UplinkTenantMismatch { shared_uplink, port, tenant, steered_by }
        object "shared uplink '{shared_uplink}'";
}
enum Error {
    Backend { 0 as output };
    Config { 0 as reason };
    RestoolGuard { detail as reason };
    PortalBusy { attempts } unused { detail: "it is the system's raw text, not a sentence" };
    Io { 0 as reason };
    KernelBind { source as reason }
        unused {
            dprc: "the report's object names the container",
            path: "the code is shared with every host read or write, which has no path"
        };
    InterfaceNotBound { dpni };
    InterfaceBindDeferred { dpni, missing };
    StillBound { object, driver };
    MacNotTaken { dpni, asked, read };
    LabelNotTaken { object, asked, read };
    PlacementNotTaken { object, container, plugged };
    ConnectionNotTaken { object, asked };
    StillConnected { object, peer };
    EdgeDestroyOnly { object, peer };
    DriverNotTaken { dprc, asked };
    DriverOverrideNotTaken { dprc, asked };
    SingleObjectExists { object } derived { family = object.family().as_str() };
    DriverTakesNoNewObject { served } derived { family = served.family().as_str() };
    PriorityCountsDiffer { object, priorities, peer, peer_priorities };
    ConnectedToItself { object };
}
enum Attribution {
    PermissionGap { bit as permission };
    RestoolClientGuard { detail as reason };
}
enum AdmissionRefusal {
    Pool { family, draw as needed, headroom as free };
    GlobalPool { family, draw as needed, headroom as free };
    Fdb { draw as needed, headroom as free };
}
enum PopulationOutcome {
    DisruptionRefused { headline as needed, allowed };
    DriftRefused { residue as container }
        unused {
            label: "the report's object names the container's tenant",
            cause: "the code tells the cause"
        };
}
enum DemuxOutcome {
    DisruptionRefused { headline as needed, allowed };
    Unobservable { labels as uplink } object "{uplink}";
}
enum PoolOutcome {
    DisruptionRefused { headline as needed, allowed };
}
enum Outcome {
    DisruptionRefused { headline as needed, allowed };
    DeadlineExceeded { unconverged as dpmac } object "{dpmac}";
}
enum ContainerOutcome {
    DisruptionRefused { headline as needed, allowed };
}
enum LinkOutcome {
    DisruptionRefused { headline as needed, allowed };
}
enum SwitchOutcome {
    DisruptionRefused { headline as needed, allowed };
}
enum PruneOutcome {
    DisruptionRefused { headline as needed, allowed }
        unused { items: "the report's object names the containers" };
}
enum FamilyPruneOutcome {
    DisruptionRefused { headline as needed, allowed }
        unused {
            family: "the report's object names the objects",
            candidates: "the report's object names the objects"
        };
}
enum RootDpniPruneOutcome {
    DisruptionRefused { headline as needed, allowed }
        unused { candidates: "the report's object names the dpnis" };
}
struct WireHeldRefusal { end as object, observed_peer as peer, planned_peer as wanted }
    object "{object}";
struct RebuildRefusal { port, dpni as object, diff as fields } object "{object}";
struct NameKept { port, interface } object "port '{port}'";
struct ObjectNotFound { object, container } object "{object}";
struct BoardNotAccessible { object, reason } object "{object}";
struct ReadNotSupported { family };
struct Halted { step, reason };
struct ReifyRefusal { label, family }
    unused { trigger: "it names a later change of the tool, not a fact of the board" }
    object "'{label}'";
struct PortOverflow { num_ifs, offending };
struct IllegalEdge { interface as ifx, peer };
struct InterfaceOverflow { num_ifs, interface };
struct SeatCeilingExceeded { regime, count, ceiling };
struct ShrinkBelowDraw { family, requirement, drawn };
}

/// An illegal demux edge reads as its own row; a drifted demux has no detail.
impl Detailed for MuxRefusal {
    fn parts(&self) -> Option<(&'static Row, Vec<(&'static str, String)>)> {
        match self {
            Self::IllegalEdge(edge) => edge.parts(),
            Self::UplinkHeld { observed } => details!(@row "UplinkHeld", [observed], [], [], []),
            Self::Drift(_) => None,
        }
    }
}

/// A dead option is its name in lower snake case.
impl Detailed for DeadOptionRefusal {
    fn parts(&self) -> Option<(&'static Row, Vec<(&'static str, String)>)> {
        let option = &crate::report::cell::snake_case(self.option().name());
        details!(@row "DeadOptionRefusal", [option], [], [], [])
    }
}

/// The row of `failure`, or none for a variant the table lacks.
#[must_use]
pub fn row(failure: &impl Detailed) -> Option<&'static Row> {
    failure.parts().map(|(row, _)| row)
}

/// The filled detail and object of `refusal`, or none for a variant the table lacks or a
/// code with no detail.
#[must_use]
pub fn filled(refusal: &Refusal) -> Option<(String, Option<String>)> {
    detailed(refusal.code(), refusal)
}

/// The filled detail of `code` and the object, from `failure`'s values; none for a variant
/// the table lacks or a code with no detail.
#[must_use]
pub fn detailed(code: Code, failure: &impl Detailed) -> Option<(String, Option<String>)> {
    let (row, slots) = failure.parts()?;
    let detail = code.entry().detail.as_deref()?;
    Some((
        fill(detail, &slots),
        row.object.map(|object| fill(object, &slots)),
    ))
}

/// `template` with each `{name}` replaced by its value in `slots`; an unknown slot stays as
/// written.
pub(crate) fn fill(template: &str, slots: &[(&str, String)]) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}').map(|close| open + close) else {
            break;
        };
        out.push_str(&rest[..open]);
        match slots
            .iter()
            .find(|(name, _)| *name == &rest[open + 1..close])
        {
            Some((_, value)) => out.push_str(value),
            None => out.push_str(&rest[open..=close]),
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::fill;

    #[test]
    fn fill_replaces_known_slots_and_keeps_the_rest() {
        let slots = [("port", "wan0".to_owned()), ("rate", "10000".to_owned())];
        assert_eq!(
            fill("port '{port}': rate {rate}, {other} {", &slots),
            "port 'wan0': rate 10000, {other} {"
        );
    }
}
