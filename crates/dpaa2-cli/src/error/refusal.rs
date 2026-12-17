//! An intent refusal in plain words: its catalogue detail with the `{field}` slots filled
//! from the refusal's own values (nested-cli task 3.1.2).

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DpmacId;
use dpaa2_api::core::types::{ConstructName, TenantName};
use dpaa2_api::intent::refuse::{Referrer, Refusal};
use dpaa2_api::intent::{Dataplane, Member};

use super::mapping::Coded;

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
    Family,
    i64,
    u32,
    u16
);

/// A list joins its items with `, `.
impl<T: Slot> Slot for Vec<T> {
    fn slot(&self) -> String {
        self.iter().map(Slot::slot).collect::<Vec<_>>().join(", ")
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

/// `refusal_details!` states each variant's facts once, one row per variant:
///
/// `Variant { slot fields } unused { field: "reason" } derived { slot = value } object "template";`
///
/// The `unused`, `derived` and `object` parts are optional. The fields are matched without
/// `..`, so a field the library adds fails the build until its row offers or leaves it.
macro_rules! refusal_details {
    ($(
        $variant:ident { $($field:ident),* }
        $(unused { $($unused:ident: $reason:literal),* })?
        $(derived { $($derived:ident = $value:expr),* })?
        $(object $object:literal)?;
    )*) => {
        /// The row of `refusal` and its slot values, or none for a variant the table lacks.
        fn parts(refusal: &Refusal) -> Option<(&'static Row, Vec<(&'static str, String)>)> {
            match refusal {
                $(Refusal::$variant { $($field,)* $($($unused: _,)*)? } => {
                    const ROW: Row = Row {
                        variant: stringify!($variant),
                        slots: &[$(stringify!($field),)* $($(stringify!($derived),)*)?],
                        unused: &[$($((stringify!($unused), $reason),)*)?],
                        object: refusal_details!(@object $($object)?),
                    };
                    let slots = vec![
                        $((stringify!($field), Slot::slot($field)),)*
                        $($((stringify!($derived), ($value).to_string()),)*)?
                    ];
                    Some((&ROW, slots))
                })*
                _ => None,
            }
        }
    };
    (@object) => { None };
    (@object $object:literal) => { Some($object) };
}

refusal_details! {
    TenantAbsent { referrer, tenant } object "{referrer}";
    MemberUnresolved { fabric, member } object "fabric '{fabric}'";
    SelfMember { fabric, member } object "fabric '{fabric}'";
    CoLocatedConstruct { construct, tenants } object "'{construct}'";
    Unanchored { port, dpmac } object "port '{port}'";
    Reserved { port, dpmac }
        unused { why: "the reservation reason can carry an internal reference" }
        object "port '{port}'";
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

/// The row of `refusal`, or none for a variant the table lacks.
#[must_use]
pub fn row(refusal: &Refusal) -> Option<&'static Row> {
    parts(refusal).map(|(row, _)| row)
}

/// The filled detail and object of `refusal`, or none for a variant the table lacks or a
/// code with no detail.
#[must_use]
pub fn filled(refusal: &Refusal) -> Option<(String, Option<String>)> {
    let (row, slots) = parts(refusal)?;
    let detail = refusal.code().entry().detail.as_deref()?;
    Some((
        fill(detail, &slots),
        row.object.map(|object| fill(object, &slots)),
    ))
}

/// `template` with each `{name}` replaced by its value in `slots`; an unknown slot stays as
/// written.
fn fill(template: &str, slots: &[(&str, String)]) -> String {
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
