//! TOML parsing, validation, and conversion into the neutral [`Intent`].
//!
//! Parses `topology.toml`, validates it, and converts it into the backend-neutral
//! [`dpaa2_api::intent::Intent`] — the vocabulary an operator states, never a count (design
//! D1/D10; restool-baseline). The frontend validates *intent* only; turning intent plus an inventory
//! into the object plan is [`dpaa2_api::intent::refuse::compile`]'s, not the frontend's. Ports are
//! keyed by stable DPMAC anchors and a DPNI index is refused, its identity being
//! derived from the DPMAC edge.
//!
//! Validation runs before conversion and each failure is a named, actionable
//! [`Error::Config`]. The reserved `kernel` tenant (design D6a) resolves as a tenant
//! reference — a port owner, a link end, a fabric forwarder, a shared uplink's steering
//! owner or consumer — without being declared, and declaring it as a `[tenant.kernel]`
//! table is refused.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use dpaa2_api::contract::ConfigSource;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::{ALL_FAMILIES, Family};
use dpaa2_api::core::model::{DpmacId, MacAddr, MacMode};
use dpaa2_api::core::types::{ConstructName, NameError, TenantName};
use dpaa2_api::intent::{
    Crypto, Dataplane, DpconPriority, Extra, Fabric, Intent, Isolation, KERNEL, Link, Member, Port,
    SharedUplink, Switching, Tenant, TenantRef,
};

use crate::schema::{
    RawCrypto, RawDataplane, RawFabric, RawIntent, RawIsolation, RawLink, RawMacMode, RawPort,
    RawSharedUplink, RawSwitching, RawTenant,
};

/// The one schema version this build accepts (design D1; restool-baseline: the `apiVersion` hook).
const ACCEPTED_SCHEMA: i64 = 1;

/// A [`ConfigSource`] backed by a `topology.toml` file on disk.
pub struct TomlConfig {
    path: PathBuf,
}

impl TomlConfig {
    /// Points at a TOML file. The file is not read until [`ConfigSource::load`].
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

impl ConfigSource for TomlConfig {
    fn load(&self) -> Result<Intent, Error> {
        let text = std::fs::read_to_string(&self.path)?;
        parse_str(&text)
    }
}

/// The site whose tenant reference names no declared tenant, as a [`ParseRefusal::TenantAbsent`]
/// names it. A crypto block has no name, so its 1-based declaration position stands in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TenantReferrer {
    /// A port's owning tenant (the port's name).
    Port(ConstructName),
    /// A link end (the link's name).
    Link(ConstructName),
    /// A fabric's forwarder (the fabric's name).
    Fabric(ConstructName),
    /// A `[[crypto]]` block's tenant (the block's 1-based position).
    Crypto(usize),
    /// An `[extra.<tenant>]` table's tenant.
    Extra,
}

/// One refusal the parser gives, with the names it refuses. Its [`Display`](std::fmt::Display)
/// is the operator-facing sentence that [`parse_str`] carries in [`Error::Config`]
/// (bead dpaa2-controlplane-t799.10).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParseRefusal {
    /// The TOML does not deserialize into the schema; carries the upstream message.
    Malformed(String),
    /// The document has no `[intent]` table.
    MissingIntentTable,
    /// The `[intent]` table has no `schema` key.
    MissingSchemaKey,
    /// The `[intent]` schema version is not the accepted one.
    UnknownSchemaVersion {
        /// The stated version.
        version: i64,
    },
    /// A declared table name is not a valid interface name.
    InvalidName {
        /// The table family (`tenant`, `port`, ...).
        kind: &'static str,
        /// The declared name; a tenant name crosses as a construct name.
        name: ConstructName,
        /// Why the name is invalid.
        reason: NameError,
    },
    /// `[tenant.kernel]` declares the reserved tenant name.
    ReservedKernel {
        /// The reserved name.
        name: TenantName,
    },
    /// Two construct families declare the same name.
    DuplicateName {
        /// The duplicated name.
        name: ConstructName,
    },
    /// A `renamed = { from }` value is not a valid interface name.
    InvalidRenameSource {
        /// The table family (`tenant`, `port`, ...).
        kind: &'static str,
        /// The renaming table's name; a tenant name crosses as a construct name.
        name: ConstructName,
        /// Why the source is invalid.
        reason: NameError,
    },
    /// A `renamed = { from }` names a declared construct that is not itself renamed away.
    RenamedFromDeclared {
        /// The table family (`tenant`, `port`, ...).
        kind: &'static str,
        /// The renaming construct; a tenant name crosses as a construct name.
        construct: ConstructName,
        /// The source that would be claimed twice.
        from: ConstructName,
    },
    /// A restricted tenant names no pool holder.
    RestrictedWithoutPool {
        /// The tenant.
        tenant: TenantName,
    },
    /// A tenant that is not restricted names a pool holder.
    PoolWithoutRestricted {
        /// The tenant.
        tenant: TenantName,
        /// The named pool holder.
        pool: TenantName,
    },
    /// A tenant's `dpcon_priority` is outside the addressable range.
    DpconPriorityOutOfRange {
        /// The tenant.
        tenant: TenantName,
        /// The stated priority.
        value: i64,
    },
    /// A fabric's `mac_table_size` is outside the accepted range.
    MacTableSizeOutOfRange {
        /// The fabric.
        fabric: ConstructName,
        /// The stated size.
        value: i64,
    },
    /// A construct sets a count that is derived from the intent.
    CountDeclared {
        /// The construct, as the sentence names it (e.g. ``tenant `router` ``).
        subject: String,
        /// The count key.
        field: &'static str,
    },
    /// A port pins a DPNI index.
    DpniPinned {
        /// The port.
        port: ConstructName,
        /// The pinned value.
        dpni: String,
    },
    /// A port's `dpmac` is not a `dpmac.N` reference.
    MalformedDpmac {
        /// The port.
        port: ConstructName,
    },
    /// A port's `mac` is not a MAC address.
    MalformedMac {
        /// The port.
        port: ConstructName,
        /// The stated value.
        mac: String,
    },
    /// A tenant reference names no declared tenant.
    TenantAbsent {
        /// The referencing site.
        referrer: TenantReferrer,
        /// The absent tenant.
        tenant: TenantName,
    },
    /// A link names a `rate`.
    LinkWithRate {
        /// The link.
        link: ConstructName,
    },
    /// A link names one tenant at both ends.
    LinkSelfLoop {
        /// The link.
        link: ConstructName,
        /// The tenant named twice.
        tenant: TenantName,
    },
    /// A fabric sets a key that is derived from the intent.
    DerivedFabricKey {
        /// The fabric.
        fabric: ConstructName,
        /// The key.
        field: &'static str,
    },
    /// A fabric member is no declared port, tenant, or fabric.
    MemberUnresolved {
        /// The fabric.
        fabric: ConstructName,
        /// The member.
        member: ConstructName,
    },
    /// A shared uplink's `steered_by` names no tenant.
    SteeringTenantUnresolved {
        /// The shared uplink.
        shared_uplink: ConstructName,
        /// The steering tenant.
        tenant: TenantName,
        /// The accepted values, sorted.
        accepted: Vec<String>,
    },
    /// A shared uplink's `uplink` names no declared port.
    UplinkUnresolved {
        /// The shared uplink.
        shared_uplink: ConstructName,
        /// The named port.
        port: ConstructName,
        /// The accepted values, in name order.
        accepted: Vec<String>,
    },
    /// A shared uplink's port declares a MAC that would never actuate.
    UplinkPortDeclaresMac {
        /// The uplink port.
        port: ConstructName,
        /// The shared uplink.
        shared_uplink: ConstructName,
    },
    /// A shared uplink consumer names no tenant.
    ConsumerUnresolved {
        /// The shared uplink.
        shared_uplink: ConstructName,
        /// The consumer.
        tenant: TenantName,
        /// The accepted values, sorted.
        accepted: Vec<String>,
    },
    /// An `[extra.<tenant>]` family is not a known family.
    UnknownExtraFamily {
        /// The tenant.
        tenant: TenantName,
        /// The family token.
        family: String,
    },
}

impl ParseRefusal {
    /// Every variant's name, in declaration order.
    pub const VARIANTS: [&'static str; 27] = [
        "Malformed",
        "MissingIntentTable",
        "MissingSchemaKey",
        "UnknownSchemaVersion",
        "InvalidName",
        "ReservedKernel",
        "DuplicateName",
        "InvalidRenameSource",
        "RenamedFromDeclared",
        "RestrictedWithoutPool",
        "PoolWithoutRestricted",
        "DpconPriorityOutOfRange",
        "MacTableSizeOutOfRange",
        "CountDeclared",
        "DpniPinned",
        "MalformedDpmac",
        "MalformedMac",
        "TenantAbsent",
        "LinkWithRate",
        "LinkSelfLoop",
        "DerivedFabricKey",
        "MemberUnresolved",
        "SteeringTenantUnresolved",
        "UplinkUnresolved",
        "UplinkPortDeclaresMac",
        "ConsumerUnresolved",
        "UnknownExtraFamily",
    ];

    /// This variant's name, the token [`ParseRefusal::VARIANTS`] lists.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Malformed(_) => "Malformed",
            Self::MissingIntentTable => "MissingIntentTable",
            Self::MissingSchemaKey => "MissingSchemaKey",
            Self::UnknownSchemaVersion { .. } => "UnknownSchemaVersion",
            Self::InvalidName { .. } => "InvalidName",
            Self::ReservedKernel { .. } => "ReservedKernel",
            Self::DuplicateName { .. } => "DuplicateName",
            Self::InvalidRenameSource { .. } => "InvalidRenameSource",
            Self::RenamedFromDeclared { .. } => "RenamedFromDeclared",
            Self::RestrictedWithoutPool { .. } => "RestrictedWithoutPool",
            Self::PoolWithoutRestricted { .. } => "PoolWithoutRestricted",
            Self::DpconPriorityOutOfRange { .. } => "DpconPriorityOutOfRange",
            Self::MacTableSizeOutOfRange { .. } => "MacTableSizeOutOfRange",
            Self::CountDeclared { .. } => "CountDeclared",
            Self::DpniPinned { .. } => "DpniPinned",
            Self::MalformedDpmac { .. } => "MalformedDpmac",
            Self::MalformedMac { .. } => "MalformedMac",
            Self::TenantAbsent { .. } => "TenantAbsent",
            Self::LinkWithRate { .. } => "LinkWithRate",
            Self::LinkSelfLoop { .. } => "LinkSelfLoop",
            Self::DerivedFabricKey { .. } => "DerivedFabricKey",
            Self::MemberUnresolved { .. } => "MemberUnresolved",
            Self::SteeringTenantUnresolved { .. } => "SteeringTenantUnresolved",
            Self::UplinkUnresolved { .. } => "UplinkUnresolved",
            Self::UplinkPortDeclaresMac { .. } => "UplinkPortDeclaresMac",
            Self::ConsumerUnresolved { .. } => "ConsumerUnresolved",
            Self::UnknownExtraFamily { .. } => "UnknownExtraFamily",
        }
    }
}

impl std::fmt::Display for ParseRefusal {
    #[allow(clippy::too_many_lines)] // one sentence per variant
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Malformed(message) => f.write_str(message),
            Self::MissingIntentTable => write!(
                f,
                "the file has no `[intent]` table; this build accepts schema versions: {ACCEPTED_SCHEMA}"
            ),
            Self::MissingSchemaKey => write!(
                f,
                "the `[intent]` table has no `schema` key; this build accepts schema versions: {ACCEPTED_SCHEMA}"
            ),
            Self::UnknownSchemaVersion { version } => write!(
                f,
                "unknown schema version {version}; this build accepts schema versions: {ACCEPTED_SCHEMA}"
            ),
            Self::InvalidName { kind, name, reason } => {
                write!(
                    f,
                    "`[{kind}.{name}]` is not a valid interface name: {reason}"
                )
            }
            Self::ReservedKernel { name } => write!(
                f,
                "`[tenant.{name}]` declares the reserved tenant name `{name}`, which is \
                 reserved for the root dataplane and never declared"
            ),
            Self::DuplicateName { name } => write!(f, "duplicate construct name `{name}`"),
            Self::InvalidRenameSource { kind, name, reason } => write!(
                f,
                "`[{kind}.{name}]` declares an invalid rename source: {reason}"
            ),
            Self::RenamedFromDeclared {
                kind,
                construct,
                from,
            } => write!(
                f,
                "`[{kind}.{construct}]` declares `renamed = {{ from = \"{from}\" }}` but `{from}` is \
                 currently declared and not itself renamed; a construct cannot be claimed twice"
            ),
            Self::RestrictedWithoutPool { tenant } => write!(
                f,
                "tenant `{tenant}` is `restricted` but names no `pool` holder"
            ),
            Self::PoolWithoutRestricted { tenant, pool } => write!(
                f,
                "tenant `{tenant}` names a `pool` (`{pool}`) but is not `restricted`; a pool is legal \
                 only on a restricted tenant"
            ),
            Self::DpconPriorityOutOfRange { tenant, value } => write!(
                f,
                "tenant `{tenant}` `dpcon_priority` {value} is outside the addressable range 0..={}",
                DpconPriority::HI
            ),
            Self::MacTableSizeOutOfRange { fabric, value } => write!(
                f,
                "fabric `{fabric}` `mac_table_size` {value} is outside the accepted range 1..=65535"
            ),
            Self::CountDeclared { subject, field } => write!(
                f,
                "{subject} sets `{field}`, but that count is derived from the intent, not declared"
            ),
            Self::DpniPinned { port, dpni } => write!(
                f,
                "port `{port}` pins a DPNI index (`dpni = \"{dpni}\"`); DPNI identity is derived from \
                 the DPMAC edge and must not be set"
            ),
            Self::MalformedDpmac { port } => write!(f, "port `{port}` has malformed `dpmac`"),
            Self::MalformedMac { port, mac } => {
                write!(f, "port `{port}` has malformed MAC `{mac}`")
            }
            Self::TenantAbsent { referrer, tenant } => match referrer {
                TenantReferrer::Port(port) => write!(
                    f,
                    "port `{port}` names tenant `{tenant}`, which is not declared"
                ),
                TenantReferrer::Link(link) => write!(
                    f,
                    "link `{link}` names tenant `{tenant}`, which is not declared"
                ),
                TenantReferrer::Fabric(fabric) => write!(
                    f,
                    "fabric `{fabric}` is forwarded by tenant `{tenant}`, which is not declared"
                ),
                TenantReferrer::Crypto(index) => write!(
                    f,
                    "`[[crypto]]` #{index} names tenant `{tenant}`, which is not declared"
                ),
                TenantReferrer::Extra => write!(
                    f,
                    "`[extra.{tenant}]` names tenant `{tenant}`, which is not declared"
                ),
            },
            Self::LinkWithRate { link } => write!(
                f,
                "link `{link}` names a `rate`; a link carries no rate, only its two tenant ends"
            ),
            Self::LinkSelfLoop { link, tenant } => write!(
                f,
                "link `{link}` names the same tenant `{tenant}` at both ends; a link joins two \
                 distinct tenants"
            ),
            Self::DerivedFabricKey { fabric, field } => write!(
                f,
                "fabric `{fabric}` sets `{field}`, but that is derived from the intent, never declared"
            ),
            Self::MemberUnresolved { fabric, member } => write!(
                f,
                "fabric `{fabric}` names member `{member}`, which is not a declared port, tenant, \
                 or fabric"
            ),
            Self::SteeringTenantUnresolved {
                shared_uplink,
                tenant,
                accepted,
            } => write!(
                f,
                "shared uplink `{shared_uplink}` sets `steered_by` to `{tenant}`, which is neither a \
                 declared tenant nor `{KERNEL}`; accepted values: {}",
                accepted.join(", ")
            ),
            Self::UplinkUnresolved {
                shared_uplink,
                port,
                accepted,
            } => write!(
                f,
                "shared uplink `{shared_uplink}` sets `uplink` to `{port}`, which is not a declared \
                 port; accepted values: {}",
                accepted.join(", ")
            ),
            Self::UplinkPortDeclaresMac {
                port,
                shared_uplink,
            } => write!(
                f,
                "port `{port}` is the uplink of shared uplink `{shared_uplink}` and declares a MAC; \
                 the uplink port's MAC has no actuation (the demux feeds it, no dpni inherits it): \
                 remove `mac`/`mac_mode` from the port"
            ),
            Self::ConsumerUnresolved {
                shared_uplink,
                tenant,
                accepted,
            } => write!(
                f,
                "shared uplink `{shared_uplink}` lists `{tenant}` in `consumers`, which is neither a \
                 declared tenant nor `{KERNEL}`; accepted values: {}",
                accepted.join(", ")
            ),
            Self::UnknownExtraFamily { tenant, family } => {
                write!(f, "`[extra.{tenant}]` names unknown family `{family}`")
            }
        }
    }
}

/// Expands to the `(field-name, value)` slice of the six rejected count keys every
/// construct table carries (schema.rs `construct_table!`), for [`reject_counts`]. The
/// key list lives once here rather than being repeated at each construct's call site.
macro_rules! counts_of {
    ($c:expr) => {
        &[
            ("dpio", $c.dpio),
            ("dpbp", $c.dpbp),
            ("dpcon", $c.dpcon),
            ("dpmcp", $c.dpmcp),
            ("queues", $c.queues),
            ("workers", $c.workers),
        ]
    };
}

/// Deserializes the document into the raw schema (design D10; restool-baseline: serde stays here).
fn deserialize(text: &str) -> Result<RawIntent, ParseRefusal> {
    toml::from_str(text).map_err(|e| ParseRefusal::Malformed(e.message().to_owned()))
}

/// Checks the mandatory `[intent]` table and its `schema` key (topology-config spec:
/// missing table, missing key, or an unknown version all name the accepted versions).
fn require_schema(raw: &RawIntent) -> Result<(), ParseRefusal> {
    let table = raw
        .intent
        .as_ref()
        .ok_or(ParseRefusal::MissingIntentTable)?;
    let schema = table.schema.ok_or(ParseRefusal::MissingSchemaKey)?;
    if schema != ACCEPTED_SCHEMA {
        return Err(ParseRefusal::UnknownSchemaVersion { version: schema });
    }
    Ok(())
}

/// Parses and validates TOML text into the neutral [`Intent`].
///
/// # Errors
/// Returns [`Error::Config`] on malformed TOML, a missing or unknown `[intent]`
/// schema, DPNI-index pinning, a derived count field, a declared name that is not a
/// valid interface name (ADR-0015 decision 13), malformed DPMAC or MAC references,
/// duplicate names, an unresolved tenant/member reference, a link naming one tenant
/// twice, a `pool`/`restricted` contradiction, an unknown extra family, or a
/// `renamed = { from }` whose source is an invalid interface name or names a
/// currently-declared construct that is not itself renamed away (ADR-0015 decision 10).
pub fn parse_str(text: &str) -> Result<Intent, Error> {
    parse_str_typed(text).map_err(|refusal| Error::Config(refusal.to_string()))
}

/// Parses and validates TOML text like [`parse_str`], returning the typed refusal
/// whose [`Display`](std::fmt::Display) is the text [`parse_str`] reports.
///
/// # Errors
/// Returns the [`ParseRefusal`] for every refusal [`parse_str`] gives.
pub fn parse_str_typed(text: &str) -> Result<Intent, ParseRefusal> {
    let raw = deserialize(text)?;
    require_schema(&raw)?;
    convert(&raw)
}

/// Deserializes and structurally checks a document without resolving cross-construct
/// references — the layer the doc-example harness runs over every published TOML
/// fence, and the structural gate a future frontend can share (topology-config spec).
///
/// It verifies the document deserializes under the `deny_unknown_fields` schema and
/// carries a known `[intent]` schema version; it does *not* resolve tenant, member,
/// or pool references, which are [`parse_str`]'s.
///
/// # Errors
/// Returns [`Error::Config`] on malformed TOML, an unknown field, or a missing/unknown
/// `[intent]` schema version.
pub fn parse_schema(text: &str) -> Result<(), Error> {
    deserialize(text)
        .and_then(|raw| require_schema(&raw))
        .map_err(|refusal| Error::Config(refusal.to_string()))
}

/// Validates the raw document and converts it into the neutral [`Intent`]. Tenants,
/// ports, links, and fabrics take name (key) order — since task 3.3d keys ports and
/// links too (ADR-0015 decision 1), their order is canonical and cosmetic: the
/// derivation mints the name-ordered dpni ordinal, not the document position (decision
/// 5, the position-independence law). `crypto` keeps declaration order (its Nth block
/// numbers the Nth dpseci, decision 4); the extras fold into the plan's
/// [`std::collections::BTreeSet`].
///
/// Every semantic name crosses into a [`TenantName`] or [`ConstructName`] here, at the
/// deserialization boundary, so no bare `String` name flows through the validation or
/// the built [`Intent`] (types.rs: names cannot be confused among one another).
#[allow(clippy::too_many_lines)] // one linear pass per construct family, by design
fn convert(raw: &RawIntent) -> Result<Intent, ParseRefusal> {
    // ADR-0015 decision 13: a declared construct name serves verbatim as the netdev
    // name and its restool label, so it must be a valid Linux interface name and must
    // never match the reserved `family.N` handle pattern. Validate every DECLARED name
    // (the table keys) up front; references (a port's tenant, a link's ends, a fabric's
    // members) resolve against these declarations and are refused separately. The
    // reserved-`kernel` refusal below keeps precedence — `kernel` is a lexically valid
    // name, so the two checks never contend for the same document.
    let declared = raw
        .tenant
        .keys()
        .map(|n| ("tenant", n.as_str(), n.validate()))
        .chain(raw.port.keys().map(|n| ("port", n.as_str(), n.validate())))
        .chain(raw.link.keys().map(|n| ("link", n.as_str(), n.validate())))
        .chain(
            raw.fabric
                .keys()
                .map(|n| ("fabric", n.as_str(), n.validate())),
        )
        .chain(
            raw.shared_uplink
                .keys()
                .map(|n| ("shared_uplink", n.as_str(), n.validate())),
        );
    for (kind, name, result) in declared {
        result.map_err(|reason| ParseRefusal::InvalidName {
            kind,
            name: name.into(),
            reason,
        })?;
    }

    // Collected declaration namespaces, needed before members and references resolve.
    // The map keys are unique by construction (a duplicate name is a TOML key-redefinition
    // parse error), so only the reserved `kernel` refusal remains.
    let mut tenant_names: HashSet<TenantName> = HashSet::new();
    for name in raw.tenant.keys() {
        // `compile` also refuses this (`Refusal::KernelDeclared`, `dpaa2-api`
        // `refuse.rs` `kernel_declared_refusals`); the config duplicates the check
        // deliberately across the config→api seam (design D11; restool-baseline) — a dedup would leave a
        // programmatic Intent unguarded and break raw-conformance.
        if name.is_kernel() {
            return Err(ParseRefusal::ReservedKernel { name: name.clone() });
        }
        tenant_names.insert(name.clone());
    }
    let port_names: HashSet<ConstructName> = raw.port.keys().cloned().collect();
    let fabric_names: HashSet<ConstructName> = raw.fabric.keys().cloned().collect();

    // ADR-0015 decision 10 rule (i), as refined (task 6.3): a `renamed = { from }`
    // clause declares the construct's prior name — a temporary widening of the
    // matcher's acceptance set. Validate every `from` value as an interface name
    // (the task-6.2 rule), then refuse the genuine contradiction: `from` naming a
    // construct that is currently declared AND not itself renamed away, so no object
    // is claimed twice. A `from`-target that itself carries a `renamed` clause is
    // admitted (the swap `wan0`↔`eth0` and the chain `a→b→c` declare every target
    // renamed away), a self-rename is inert, and the reserved `kernel` is never
    // declared so `from = "kernel"` passes. Namespaces are separate: a tenant's
    // `from` resolves against declared tenants, a port/link/fabric's against the
    // shared construct namespace. Validation stays up front here; each converter
    // then carries the accepted clause into the neutral `Intent` as `renamed`
    // (ADR-0015 decision 10). An anchored port's rename is realized live by the
    // reconciler's anchor-matched `SetLabel` repair; the matcher's rename widening for
    // unanchored constructs engages when an unanchored-family executor lands (bead
    // gqf.57).
    check_renames(raw)?;

    let tenants = raw
        .tenant
        .iter()
        .map(|(name, t)| convert_tenant(name, t))
        .collect::<Result<Vec<_>, _>>()?;

    // Ports, links, and fabrics share one construct namespace so a fabric member
    // resolves to exactly one construct. Each family is keyed now, so a name is unique
    // within its family (a duplicate is a TOML key redefinition); the only collision
    // this set still catches is CROSS-family — a port and a link, or a fabric, of one
    // name (task 3.3d, ADR-0015 decision 1) — which TOML's separate tables cannot dedupe.
    let mut constructs: HashSet<ConstructName> = HashSet::new();
    let ports = raw
        .port
        .iter()
        .map(|(name, p)| {
            // Ports are processed first; a port name colliding with a later link or
            // fabric is refused when that family inserts the shared name below.
            constructs.insert(name.clone());
            convert_port(name, p, &tenant_names)
        })
        .collect::<Result<Vec<_>, _>>()?;

    let links = raw
        .link
        .iter()
        .map(|(name, l)| {
            if !constructs.insert(name.clone()) {
                return Err(ParseRefusal::DuplicateName { name: name.clone() });
            }
            convert_link(name, l, &tenant_names)
        })
        .collect::<Result<Vec<_>, _>>()?;

    let fabrics = raw
        .fabric
        .iter()
        .map(|(name, f)| {
            // Fabric-vs-fabric duplicates are now format-enforced (the map keys are unique),
            // but `constructs` spans ports, links, and fabrics, so this still catches the
            // cross-type collision — a fabric named like a port or link — that TOML does not.
            if !constructs.insert(name.clone()) {
                return Err(ParseRefusal::DuplicateName { name: name.clone() });
            }
            convert_fabric(name, f, &tenant_names, &port_names, &fabric_names)
        })
        .collect::<Result<Vec<_>, _>>()?;

    let shared_uplinks = raw
        .shared_uplink
        .iter()
        .map(|(name, u)| {
            if !constructs.insert(name.clone()) {
                return Err(ParseRefusal::DuplicateName { name: name.clone() });
            }
            convert_shared_uplink(name, u, &tenant_names, &raw.port)
        })
        .collect::<Result<Vec<_>, _>>()?;

    let crypto = raw
        .crypto
        .iter()
        .enumerate()
        .map(|(i, k)| convert_crypto(i + 1, k, &tenant_names))
        .collect::<Result<Vec<_>, _>>()?;

    let names = &tenant_names;
    let extras = raw
        .extra
        .iter()
        .flat_map(|(tenant, families)| {
            families
                .iter()
                .map(move |(family, count)| convert_extra(tenant, family, *count, names))
        })
        .collect::<Result<_, _>>()?;

    Ok(Intent {
        tenants,
        ports,
        links,
        fabrics,
        crypto,
        extras,
        shared_uplinks,
    })
}

/// Whether `name` resolves as a tenant reference: a declared tenant, or the reserved
/// `kernel`, which is never declared yet is nameable as a port owner, a link end, a
/// fabric forwarder, or a shared uplink's steering owner or consumer (design D6a).
fn resolves(name: &TenantName, tenants: &HashSet<TenantName>) -> bool {
    name.is_kernel() || tenants.contains(name)
}

/// Whether `target` is a currently-declared construct (port, link, or fabric) that
/// carries no `renamed` clause of its own — the shape ADR-0015 decision 10 rule (i)
/// refuses (task 6.3). A target that is itself renamed away is admitted (the swap
/// and the chain), and a name in no construct family is not declared, so inert.
fn construct_is_declared_unrenamed(raw: &RawIntent, target: &ConstructName) -> bool {
    if let Some(p) = raw.port.get(target) {
        return p.renamed.is_none();
    }
    if let Some(l) = raw.link.get(target) {
        return l.renamed.is_none();
    }
    if let Some(f) = raw.fabric.get(target) {
        return f.renamed.is_none();
    }
    if let Some(u) = raw.shared_uplink.get(target) {
        return u.renamed.is_none();
    }
    false
}

/// Validates every `renamed = { from }` clause and applies ADR-0015 decision 10 rule
/// (i) as refined (task 6.3). The `from` value SHALL be a valid interface name (the
/// task-6.2 rule); a `from` naming a currently-declared construct that is not itself
/// renamed away is refused, since the target would be claimed twice. Tenants resolve
/// against declared tenants, and ports/links/fabrics against their shared namespace;
/// a `from` that itself carries a `renamed` clause (the swap, the chain) or names an
/// undeclared construct (the plain rename) is admitted. This gate only validates and
/// refuses; the accepted clause is carried into the neutral `Intent` by each converter
/// (ADR-0015 decision 10). An anchored port's rename is realized live by the
/// reconciler's anchor-matched `SetLabel` repair; the matcher's rename widening for
/// unanchored constructs engages when an unanchored-family executor lands (bead gqf.57).
///
/// `compile` also refuses this (`Refusal::RenameDoubleClaim`, `dpaa2-api` `refuse.rs`
/// `rename_double_claim_refusals`, both namespaces); the config duplicates the check
/// deliberately across the config→api seam (design D11; restool-baseline) — a dedup would leave a
/// programmatic Intent unguarded and break raw-conformance.
fn check_renames(raw: &RawIntent) -> Result<(), ParseRefusal> {
    for (name, t) in &raw.tenant {
        let Some(r) = &t.renamed else { continue };
        r.from
            .validate()
            .map_err(|reason| ParseRefusal::InvalidRenameSource {
                kind: "tenant",
                name: name.into(),
                reason,
            })?;
        // Tenant namespace: a `from` naming another declared tenant that carries no
        // clause of its own is the genuine contradiction (the target stays itself).
        if raw
            .tenant
            .get(&r.from)
            .is_some_and(|target| target.renamed.is_none())
        {
            return Err(ParseRefusal::RenamedFromDeclared {
                kind: "tenant",
                construct: name.into(),
                from: (&r.from).into(),
            });
        }
    }

    let constructs = raw
        .port
        .iter()
        .map(|(n, p)| ("port", n, &p.renamed))
        .chain(raw.link.iter().map(|(n, l)| ("link", n, &l.renamed)))
        .chain(raw.fabric.iter().map(|(n, f)| ("fabric", n, &f.renamed)))
        .chain(
            raw.shared_uplink
                .iter()
                .map(|(n, u)| ("shared_uplink", n, &u.renamed)),
        );
    for (kind, name, renamed) in constructs {
        let Some(r) = renamed else { continue };
        r.from
            .validate()
            .map_err(|reason| ParseRefusal::InvalidRenameSource {
                kind,
                name: name.clone(),
                reason,
            })?;
        if construct_is_declared_unrenamed(raw, &r.from) {
            return Err(ParseRefusal::RenamedFromDeclared {
                kind,
                construct: name.clone(),
                from: r.from.clone(),
            });
        }
    }
    Ok(())
}

fn convert_tenant(name: &TenantName, t: &RawTenant) -> Result<Tenant, ParseRefusal> {
    let name = name.clone();
    reject_counts(&format!("tenant `{name}`"), counts_of!(t))?;

    // The TOML surface keeps `isolation` and `pool` as two independent keys, so
    // the contradictions are checkable here; the neutral `Isolation` folds the
    // pool into its `Restricted` payload (vocabulary-v2 D1). These two named errors
    // are the deliberate config→api-seam twins of the model's raw-native
    // `RestrictedWithoutPool` / `PoolWithoutRestricted` refusals
    // (`intent_raw.qnt`); their text is pinned by review and `raw_conformance`, so
    // a dedup would silently break the conformance suite.
    let restricted = matches!(t.isolation, RawIsolation::Restricted);
    // Read the optional holder as an `Option`, treating an empty string as absent (the
    // raw "" = absent convention, `intent_raw.qnt`) — never manufacture a `""` from the
    // `Option`, so parse's two named errors stay byte-identical (pinned by
    // `raw_conformance`, and the config→api-seam twins of the model's raw-native
    // `RestrictedWithoutPool` / `PoolWithoutRestricted`).
    let pool = t.pool.clone().filter(|p| !p.as_str().is_empty());
    match (restricted, &pool) {
        (true, None) => {
            return Err(ParseRefusal::RestrictedWithoutPool { tenant: name });
        }
        (false, Some(pool)) => {
            return Err(ParseRefusal::PoolWithoutRestricted {
                tenant: name,
                pool: pool.clone(),
            });
        }
        _ => {}
    }
    let isolation = match t.isolation {
        RawIsolation::Public => Isolation::Public,
        // `restricted` with a present pool holds here by the match above, so the
        // payload carries the accepted holder name.
        RawIsolation::Restricted => Isolation::Restricted {
            pool: pool.expect("a restricted tenant carries a pool by the match above"),
        },
        RawIsolation::Isolated => Isolation::Isolated,
    };
    let dataplane = match t.dataplane {
        RawDataplane::KernelNetlink => Dataplane::KernelNetlink,
        RawDataplane::UserspacePoll => Dataplane::UserspacePoll,
        RawDataplane::UserspaceEvent => Dataplane::UserspaceEvent,
    };
    let priority = t
        .dpcon_priority
        .map(|p| convert_priority(&name, p))
        .transpose()?;
    Ok(Tenant {
        name,
        dataplane,
        max_cores: t.max_cores,
        isolation,
        renamed: t.renamed.as_ref().map(|r| r.from.clone()),
        priority,
    })
}

/// Converts the optional `dpcon_priority` knob through [`DpconPriority::new`] — the range
/// authority stays in dpaa2-api (cross-dprc-links design D9) — mapping any refusal (out of the
/// `u8` range or above the addressable ceiling) into the config idiom naming the tenant and key.
fn convert_priority(tenant: &TenantName, raw: i64) -> Result<DpconPriority, ParseRefusal> {
    u8::try_from(raw)
        .ok()
        .and_then(|v| DpconPriority::new(v).ok())
        .ok_or_else(|| ParseRefusal::DpconPriorityOutOfRange {
            tenant: tenant.clone(),
            value: raw,
        })
}

/// Converts the optional `mac_table_size` knob into the neutral `u16`. The northbound
/// schema bound owns the `NonZero` law (dpsw-typestate design D3), so zero is refused here;
/// `u16::MAX` caps it because the neutral field is `u16`. Any refusal names the fabric, the
/// key, the raw value, and the accepted range — the [`convert_priority`] idiom.
fn convert_mac_table_size(fabric: &ConstructName, raw: i64) -> Result<u16, ParseRefusal> {
    u16::try_from(raw).ok().filter(|&v| v >= 1).ok_or_else(|| {
        ParseRefusal::MacTableSizeOutOfRange {
            fabric: fabric.clone(),
            value: raw,
        }
    })
}

/// Rejects any derived count field named on a construct with a targeted message
/// (topology-config spec: "A count field is rejected" — every construct table, not just
/// the tenant). `subject` names the offending construct (e.g. ``tenant `router` ``);
/// each `field` is a literal key name, not a semantic name slot, so it stays a `&str`.
fn reject_counts(
    subject: &str,
    counts: &[(&'static str, Option<i64>)],
) -> Result<(), ParseRefusal> {
    for (field, value) in counts {
        if value.is_some() {
            return Err(ParseRefusal::CountDeclared {
                subject: subject.to_owned(),
                field,
            });
        }
    }
    Ok(())
}

fn convert_port(
    name: &ConstructName,
    p: &RawPort,
    tenants: &HashSet<TenantName>,
) -> Result<Port, ParseRefusal> {
    if let Some(dpni) = &p.dpni {
        return Err(ParseRefusal::DpniPinned {
            port: name.clone(),
            dpni: dpni.clone(),
        });
    }
    // The name's interface-name validity is checked once, up front, over every declared
    // family (see `convert`; ADR-0015 decision 13), so the port path only clones it here.
    let name = name.clone();
    reject_counts(&format!("port `{name}`"), counts_of!(p))?;
    let dpmac =
        parse_dpmac(&p.dpmac).ok_or_else(|| ParseRefusal::MalformedDpmac { port: name.clone() })?;
    let mac = match &p.mac {
        Some(s) => Some(
            s.parse::<MacAddr>()
                .map_err(|_| ParseRefusal::MalformedMac {
                    port: name.clone(),
                    mac: s.clone(),
                })?,
        ),
        None => None,
    };
    let mac_mode = match p.mac_mode {
        RawMacMode::Assert => MacMode::Assert,
        RawMacMode::Actuate => MacMode::Actuate,
    };
    // A port with no tenant belongs to the reserved kernel (topology-config spec).
    // The default and the explicit `kernel` both normalise to `TenantRef::Kernel`
    // (vocabulary-v2 D2) — this is the one place "omitted means kernel" is applied,
    // never a type default. The resolve check runs on the resolved name first so the
    // named error stays byte-identical (raw-conformance pins it).
    let tenant = p.tenant.clone().unwrap_or_else(|| TenantName::from(KERNEL));
    // `compile` also refuses this (`TenantAbsent`); the config duplicates the check
    // deliberately — a dedup would silently break raw-conformance.
    if !resolves(&tenant, tenants) {
        return Err(ParseRefusal::TenantAbsent {
            referrer: TenantReferrer::Port(name),
            tenant,
        });
    }
    Ok(Port {
        name,
        dpmac,
        rate: p.rate,
        tenant: TenantRef::from_name(tenant),
        mac,
        mac_mode,
        renamed: p.renamed.as_ref().map(|r| r.from.clone()),
    })
}

fn convert_link(
    name: &ConstructName,
    l: &RawLink,
    tenants: &HashSet<TenantName>,
) -> Result<Link, ParseRefusal> {
    let name = name.clone();
    reject_counts(&format!("link `{name}`"), counts_of!(l))?;
    if l.rate.is_some() {
        return Err(ParseRefusal::LinkWithRate { link: name });
    }
    let interface_a = l.interface_a.clone();
    let interface_b = l.interface_b.clone();
    // `compile` also refuses this (`TenantAbsent`); the config duplicates the check
    // deliberately — a dedup would silently break raw-conformance.
    for end in [&interface_a, &interface_b] {
        if !resolves(end, tenants) {
            return Err(ParseRefusal::TenantAbsent {
                referrer: TenantReferrer::Link(name),
                tenant: end.clone(),
            });
        }
    }
    // `compile` also refuses this (`Refusal::LinkSelfLoop`, `dpaa2-api` `refuse.rs`
    // `link_self_loop_refusals`); the config duplicates the check deliberately across
    // the config→api seam (design D11; restool-baseline) — a dedup would leave a programmatic Intent
    // unguarded and break raw-conformance.
    if interface_a == interface_b {
        return Err(ParseRefusal::LinkSelfLoop {
            link: name,
            tenant: interface_a,
        });
    }
    // Normalise each end into the `TenantRef` sum (vocabulary-v2 D2): an explicit
    // `kernel` end becomes `TenantRef::Kernel`. The resolve and self-loop checks
    // above run on the raw names so their errors stay byte-identical.
    Ok(Link {
        name,
        interface_a: TenantRef::from_name(interface_a),
        interface_b: TenantRef::from_name(interface_b),
        renamed: l.renamed.as_ref().map(|r| r.from.clone()),
    })
}

fn convert_fabric(
    name: &ConstructName,
    f: &RawFabric,
    tenants: &HashSet<TenantName>,
    ports: &HashSet<ConstructName>,
    fabrics: &HashSet<ConstructName>,
) -> Result<Fabric, ParseRefusal> {
    let name = name.clone();
    reject_counts(&format!("fabric `{name}`"), counts_of!(f))?;
    // The flooding/broadcast configs and the control-interface flag are bindability-law
    // derivation outputs (dpsw-typestate design D3), never intent; refuse any that is set,
    // naming the fabric and the key (mirrors `reject_counts`).
    for (field, set) in [
        ("flooding_cfg", f.flooding_cfg.is_some()),
        ("broadcast_cfg", f.broadcast_cfg.is_some()),
        ("ctrl_if", f.ctrl_if.is_some()),
    ] {
        if set {
            return Err(ParseRefusal::DerivedFabricKey {
                fabric: name,
                field,
            });
        }
    }
    let forwarded_by = f.forwarded_by.clone();
    // `compile` also refuses this (`TenantAbsent`); the config duplicates the check
    // deliberately — a dedup would silently break raw-conformance.
    if !resolves(&forwarded_by, tenants) {
        return Err(ParseRefusal::TenantAbsent {
            referrer: TenantReferrer::Fabric(name),
            tenant: forwarded_by,
        });
    }
    let switching = match f.switching {
        RawSwitching::Hardware => Switching::Hardware,
        RawSwitching::Software => Switching::Software,
    };
    let members = f
        .members
        .iter()
        .map(|m| classify_member(&name, m, tenants, ports, fabrics))
        .collect::<Result<Vec<_>, _>>()?;
    // The range authority stays in the schema bound (dpsw-typestate design D3); `None`
    // takes the family default at cooking (intent_raw.qnt).
    let mac_table_size = f
        .mac_table_size
        .map(|v| convert_mac_table_size(&name, v))
        .transpose()?;
    Ok(Fabric {
        name,
        switching,
        forwarded_by,
        members,
        mac_table_size,
        renamed: f.renamed.as_ref().map(|r| r.from.clone()),
    })
}

/// Resolves a fabric member name to a declared port, tenant, or fabric (design D1 (restool-baseline);
/// the [`Member`] enum). A name matching none is refused. Ports are checked first, so
/// a member is a port where one exists. `compile` also refuses an unresolved member
/// (`MemberUnresolved`); this config check duplicates it deliberately — a dedup would
/// silently break raw-conformance.
fn classify_member(
    fabric: &ConstructName,
    raw_member: &ConstructName,
    tenants: &HashSet<TenantName>,
    ports: &HashSet<ConstructName>,
    fabrics: &HashSet<ConstructName>,
) -> Result<Member, ParseRefusal> {
    let as_construct = raw_member.clone();
    let as_tenant = TenantName::from(raw_member.as_str());
    if ports.contains(&as_construct) {
        Ok(Member::Port(as_construct))
    } else if resolves(&as_tenant, tenants) {
        Ok(Member::Tenant(as_tenant))
    } else if fabrics.contains(&as_construct) {
        Ok(Member::Fabric(as_construct))
    } else {
        Err(ParseRefusal::MemberUnresolved {
            fabric: fabric.clone(),
            member: raw_member.clone(),
        })
    }
}

/// Converts one `[shared_uplink.<name>]` table into a neutral [`SharedUplink`]. The
/// steering owner and each consumer must resolve as a tenant (declared, or the reserved
/// `kernel`) and the uplink must name a declared port; each refusal names the field and
/// the accepted values (topology-config delta, dpdmux-typestate). `compile` also refuses
/// these (`SteeringTenantUnresolved`, `UplinkUnresolved`, `ConsumerUnresolved`); the
/// config duplicates them deliberately, as for the fabric references. The consumer list
/// shape (empty, repeated) is `compile`'s alone.
///
/// A `mac` or `mac_mode = "actuate"` on the uplink port is refused here too: the port is
/// dropped from the desired topology, so the value would never actuate. Parse-only, with
/// no model twin: the `mac` slot sits on `intent_raw.qnt`'s DELIBERATELY NOT MODELLED list.
fn convert_shared_uplink(
    name: &ConstructName,
    u: &RawSharedUplink,
    tenants: &HashSet<TenantName>,
    ports: &BTreeMap<ConstructName, RawPort>,
) -> Result<SharedUplink, ParseRefusal> {
    let name = name.clone();
    reject_counts(&format!("shared uplink `{name}`"), counts_of!(u))?;
    let accepted_tenants = || {
        let mut v: Vec<String> = tenants.iter().map(TenantName::to_string).collect();
        v.push(KERNEL.to_owned());
        v.sort_unstable();
        v
    };
    if !resolves(&u.steered_by, tenants) {
        return Err(ParseRefusal::SteeringTenantUnresolved {
            shared_uplink: name,
            tenant: u.steered_by.clone(),
            accepted: accepted_tenants(),
        });
    }
    let Some(port) = ports.get(&u.uplink) else {
        return Err(ParseRefusal::UplinkUnresolved {
            shared_uplink: name,
            port: u.uplink.clone(),
            accepted: ports.keys().map(ConstructName::to_string).collect(),
        });
    };
    if port.mac.is_some() || port.mac_mode == RawMacMode::Actuate {
        return Err(ParseRefusal::UplinkPortDeclaresMac {
            port: u.uplink.clone(),
            shared_uplink: name,
        });
    }
    if let Some(c) = u.consumers.iter().find(|c| !resolves(c, tenants)) {
        return Err(ParseRefusal::ConsumerUnresolved {
            shared_uplink: name,
            tenant: c.clone(),
            accepted: accepted_tenants(),
        });
    }
    Ok(SharedUplink {
        name,
        steered_by: u.steered_by.clone(),
        uplink: u.uplink.clone(),
        consumers: u.consumers.clone(),
        renamed: u.renamed.as_ref().map(|r| r.from.clone()),
    })
}

/// Converts one `[[crypto]]` block into a neutral [`Crypto`]. A crypto block has no
/// name, so `index` — its 1-based declaration position, which is the dpseci ordinal it
/// mints (intent-layer design d4, task 2.6e) — names the offending block in an error
/// the array cannot otherwise point at.
fn convert_crypto(
    index: usize,
    k: &RawCrypto,
    tenants: &HashSet<TenantName>,
) -> Result<Crypto, ParseRefusal> {
    let tenant = k.tenant.clone();
    reject_counts(&format!("`[[crypto]]` #{index}"), counts_of!(k))?;
    if !resolves(&tenant, tenants) {
        return Err(ParseRefusal::TenantAbsent {
            referrer: TenantReferrer::Crypto(index),
            tenant,
        });
    }
    Ok(Crypto {
        tenant,
        flows: k.flows,
    })
}

/// Converts one `family = count` pair under an `[extra.<tenant>]` table into a neutral
/// [`Extra`]. The tenant must resolve (declared, or the reserved `kernel`) and the
/// family must be known; a duplicate (tenant, family) never reaches here, the TOML
/// format having refused it as a key redefinition (schema.rs).
fn convert_extra(
    tenant: &TenantName,
    family: &str,
    count: i64,
    tenants: &HashSet<TenantName>,
) -> Result<Extra, ParseRefusal> {
    if !resolves(tenant, tenants) {
        return Err(ParseRefusal::TenantAbsent {
            referrer: TenantReferrer::Extra,
            tenant: tenant.clone(),
        });
    }
    let family = parse_family(tenant, family)?;
    Ok(Extra {
        tenant: tenant.clone(),
        family,
        count,
    })
}

/// Parses a lowercase restool family name (`"dpio"`, …) to a [`Family`]. `compile`
/// refuses a non-companion family or a count below 1 (`ExtraNotCompanion`,
/// `ExtraNotPositive`); the config only parses the name. `tenant` names the owning
/// `[extra.<tenant>]` table in the error subject.
fn parse_family(tenant: &TenantName, name: &str) -> Result<Family, ParseRefusal> {
    ALL_FAMILIES
        .iter()
        .copied()
        .find(|f| f.as_str() == name)
        .ok_or_else(|| ParseRefusal::UnknownExtraFamily {
            tenant: tenant.clone(),
            family: name.to_owned(),
        })
}

/// Parses a `dpmac.N` reference into a [`DpmacId`].
fn parse_dpmac(s: &str) -> Option<DpmacId> {
    let n = s.strip_prefix("dpmac.")?;
    n.parse::<u32>().ok().map(DpmacId::new)
}

/// Convenience: load and validate a topology file at `path`.
///
/// # Errors
/// See [`parse_str`]; also returns [`Error::Io`] if the file cannot be read.
pub fn load(path: impl AsRef<Path>) -> Result<Intent, Error> {
    TomlConfig::new(path.as_ref().to_path_buf()).load()
}

#[cfg(test)]
mod tests {
    //! Parsing, validation, and conversion tests, one per spec scenario plus the
    //! per-field rejections (topology-config spec).

    use super::{parse_schema, parse_str};
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::{DpmacId, MacAddr, MacMode};
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::intent::{Dataplane, Extra, Isolation, Member, SharedUplink, Switching};

    /// The mandatory `[intent]` header, prepended to the construct-only fixtures.
    const HEADER: &str = "[intent]\nschema = 1\n";

    fn parse(body: &str) -> dpaa2_api::intent::Intent {
        parse_str(&format!("{HEADER}{body}")).expect("intent parses")
    }
    fn parse_err(body: &str) -> String {
        parse_str(&format!("{HEADER}{body}"))
            .unwrap_err()
            .to_string()
    }

    // ---- Requirement: keyed by DPMAC anchors ----

    #[test]
    fn scenario_port_defined_by_dpmac() {
        let intent = parse(
            r#"
            [tenant.router]
            dataplane = "userspace-poll"
            max_cores = 16

            [port.wan0]
            dpmac = "dpmac.7"
            rate = 10000
            tenant = "router"
            "#,
        );
        assert_eq!(intent.ports.len(), 1);
        assert_eq!(intent.ports[0].dpmac, DpmacId::new(7));
        assert_eq!(intent.ports[0].tenant.resolved().as_str(), "router");
    }

    #[test]
    fn scenario_dpni_index_is_rejected() {
        let err = parse_err(
            r#"
            [port.wan0]
            dpmac = "dpmac.3"
            rate = 10000
            dpni = "dpni.3"
            "#,
        );
        assert!(err.contains("dpni"), "names the offending key: {err}");
        assert!(err.contains("DPMAC edge"), "explains why: {err}");
    }

    #[test]
    fn scenario_count_field_is_rejected() {
        let err = parse_err(
            r#"
            [tenant.router]
            dataplane = "userspace-poll"
            max_cores = 16
            dpio = 10
            "#,
        );
        assert!(err.contains("dpio"), "names the field: {err}");
        assert!(
            err.contains("derived"),
            "states the count is derived: {err}"
        );

        let workers = parse_err(
            r#"
            [tenant.router]
            dataplane = "userspace-poll"
            max_cores = 16
            workers = 4
            "#,
        );
        assert!(workers.contains("workers"), "names the field: {workers}");
    }

    #[test]
    fn scenario_count_field_on_a_port_is_rejected() {
        // The rejection is not the tenant's alone: any construct naming a derived count
        // is refused with the same "derived" wording (topology-config spec).
        let err = parse_err(
            r#"
            [port.wan0]
            dpmac = "dpmac.7"
            rate = 10000
            workers = 4
            "#,
        );
        assert!(err.contains("workers"), "names the field: {err}");
        assert!(
            err.contains("derived"),
            "states the count is derived: {err}"
        );
    }

    #[test]
    fn scenario_port_without_tenant_belongs_to_kernel() {
        let intent = parse(
            r#"
            [port.mgmt]
            dpmac = "dpmac.7"
            rate = 10000
            "#,
        );
        assert!(intent.ports[0].tenant.is_kernel());
    }

    #[test]
    fn scenario_missing_or_unknown_schema_version() {
        // No [intent] table.
        let no_table = parse_str(
            r#"
            [port.wan0]
            dpmac = "dpmac.7"
            rate = 10000
            "#,
        )
        .unwrap_err()
        .to_string();
        assert!(no_table.contains("[intent]"), "{no_table}");
        assert!(
            no_table.contains('1'),
            "names accepted versions: {no_table}"
        );

        // Table without a schema key.
        let no_key = parse_str("[intent]\n").unwrap_err().to_string();
        assert!(no_key.contains("schema"), "{no_key}");

        // Unknown version.
        let unknown = parse_str("[intent]\nschema = 2\n").unwrap_err().to_string();
        assert!(unknown.contains('1'), "names accepted versions: {unknown}");
    }

    // ---- Requirement: config parses into the neutral model ----

    #[test]
    fn toml_converts_to_neutral_intent_preserving_order() {
        let intent = parse(
            r#"
            [tenant.router]
            dataplane = "userspace-poll"
            max_cores = 16

            [port.wan0]
            dpmac = "dpmac.9"
            rate = 10000
            tenant = "router"

            [port.wan1]
            dpmac = "dpmac.10"
            rate = 10000
            tenant = "router"

            [[crypto]]
            tenant = "router"
            flows = 4

            [[crypto]]
            tenant = "router"
            flows = 8

            [extra.router]
            dpio = 2
            "#,
        );
        assert_eq!(intent.tenants[0].dataplane, Dataplane::UserspacePoll);
        assert_eq!(intent.tenants[0].isolation, Isolation::Isolated, "default");
        // Ports take canonical name order (here wan0 < wan1, so also declaration order).
        assert_eq!(intent.ports[0].name.as_str(), "wan0");
        assert_eq!(intent.ports[1].name.as_str(), "wan1");
        // Crypto blocks keep declaration order (ordinal source).
        assert_eq!(intent.crypto[0].flows, 4);
        assert_eq!(intent.crypto[1].flows, 8);
        // Extras fold into the BTreeSet, parsed to a Family.
        let extra = intent.extras.iter().next().expect("one extra");
        assert_eq!(extra.family, Family::Dpio);
        assert_eq!(extra.count, 2);
    }

    #[test]
    fn keyed_ports_take_canonical_name_order_regardless_of_declaration() {
        // The port name lives in the table key (ADR-0015 decision 1), so the built Intent
        // carries ports in canonical NAME order, never document order — declaring wan0
        // before up0 still yields up0, wan0. The order is cosmetic: the derivation mints
        // the name-ordered dpni ordinal (decision 5, the position-independence law), so
        // whichever order the constructs appear in is inert. (The compiled plan is
        // order-independent; the `dpaa2-verify` pairing/conformance rungs compare up to
        // this name order.)
        let intent = parse(
            r#"
            [tenant.router]
            dataplane = "userspace-poll"
            max_cores = 16

            [port.wan0]
            dpmac = "dpmac.9"
            rate = 10000
            tenant = "router"

            [port.up0]
            dpmac = "dpmac.4"
            rate = 25000
            tenant = "router"
            "#,
        );
        let names: Vec<&str> = intent.ports.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["up0", "wan0"], "ports take canonical name order");
    }

    #[test]
    fn mac_and_mode_survive_conversion() {
        let intent = parse(
            r#"
            [port.wan0]
            dpmac = "dpmac.7"
            rate = 10000
            mac = "02-00-00-00-00-07"
            mac_mode = "actuate"
            "#,
        );
        assert_eq!(
            intent.ports[0].mac,
            Some(MacAddr::new([0x02, 0, 0, 0, 0, 0x07]))
        );
        assert_eq!(intent.ports[0].mac_mode, MacMode::Actuate);
    }

    // ---- link, fabric, isolation/pool ----

    #[test]
    fn link_names_two_tenants_and_the_kernel_end_needs_no_declaration() {
        let intent = parse(
            r#"
            [tenant.ns1]
            dataplane = "kernel-netlink"
            max_cores = 2

            [link.uplink]
            interface_a = "ns1"
            interface_b = "kernel"
            "#,
        );
        assert_eq!(intent.links[0].interface_a.resolved().as_str(), "ns1");
        assert!(intent.links[0].interface_b.is_kernel());
    }

    #[test]
    fn link_with_identical_ends_is_rejected() {
        let err = parse_err(
            r#"
            [tenant.ns1]
            dataplane = "kernel-netlink"
            max_cores = 2

            [link.loop]
            interface_a = "ns1"
            interface_b = "ns1"
            "#,
        );
        assert!(err.contains("both ends"), "{err}");
    }

    #[test]
    fn fabric_members_resolve_as_ports_tenants_or_fabrics() {
        let intent = parse(
            r#"
            [tenant.router]
            dataplane = "userspace-poll"
            max_cores = 16

            [port.lan0]
            dpmac = "dpmac.7"
            rate = 10000

            [fabric.lan]
            switching = "hardware"
            forwarded_by = "kernel"
            members = ["lan0", "router"]
            "#,
        );
        assert_eq!(intent.fabrics[0].switching, Switching::Hardware);
        assert!(intent.fabrics[0].forwarded_by.is_kernel());
        assert_eq!(intent.fabrics[0].members[0], Member::Port("lan0".into()));
        assert_eq!(
            intent.fabrics[0].members[1],
            Member::Tenant("router".into())
        );
    }

    #[test]
    fn unresolved_fabric_member_is_rejected() {
        let err = parse_err(
            r#"
            [fabric.lan]
            switching = "hardware"
            forwarded_by = "kernel"
            members = ["ghost"]
            "#,
        );
        assert!(err.contains("ghost"), "names the member: {err}");
    }

    #[test]
    fn restricted_tenant_needs_a_pool_and_a_pool_needs_restricted() {
        let no_pool = parse_err(
            r#"
            [tenant.sec]
            dataplane = "userspace-poll"
            max_cores = 16
            isolation = "restricted"
            "#,
        );
        assert!(no_pool.contains("restricted"), "{no_pool}");

        let stray_pool = parse_err(
            r#"
            [tenant.sec]
            dataplane = "userspace-poll"
            max_cores = 16
            pool = "prim"
            "#,
        );
        assert!(stray_pool.contains("pool"), "{stray_pool}");
    }

    #[test]
    fn restricted_tenant_with_pool_converts() {
        let intent = parse(
            r#"
            [tenant.prim]
            dataplane = "userspace-poll"
            max_cores = 16
            isolation = "public"

            [tenant.sec]
            dataplane = "userspace-poll"
            max_cores = 16
            isolation = "restricted"
            pool = "prim"
            "#,
        );
        assert_eq!(
            intent.tenants[1].isolation,
            Isolation::Restricted {
                pool: "prim".into()
            }
        );
    }

    // ---- Requirement: validated before use ----

    #[test]
    fn scenario_duplicate_interface_name_is_a_parse_error() {
        // Identity is structural (ADR-0015 decision 1): a second `[port.wan0]` table is a
        // TOML key redefinition, so a duplicate interface name is unrepresentable, not
        // validated — this is the law that replaces the old hand-written check.
        let err = parse_err(
            r#"
            [port.wan0]
            dpmac = "dpmac.7"
            rate = 10000

            [port.wan0]
            dpmac = "dpmac.8"
            rate = 10000
            "#,
        );
        assert!(
            err.contains("duplicate key"),
            "the format refuses the redefinition: {err}"
        );
    }

    #[test]
    fn port_named_like_a_link_is_a_cross_family_collision() {
        // Intra-family duplicates are TOML key redefinitions now, but a port and a link of
        // one name is a cross-family collision the shared construct namespace still
        // refuses (task 3.3d) — the only DuplicateName path left.
        let err = parse_err(
            r#"
            [tenant.ns1]
            dataplane = "kernel-netlink"
            max_cores = 2

            [port.x]
            dpmac = "dpmac.7"
            rate = 10000

            [link.x]
            interface_a = "ns1"
            interface_b = "kernel"
            "#,
        );
        assert!(err.contains("duplicate construct name"), "{err}");
        assert!(err.contains('x'), "names the colliding name: {err}");
    }

    #[test]
    fn scenario_malformed_mac() {
        let err = parse_err(
            r#"
            [port.wan0]
            dpmac = "dpmac.7"
            rate = 10000
            mac = "not-a-mac"
            "#,
        );
        assert!(err.contains("wan0"), "identifies the port: {err}");
        assert!(err.contains("malformed MAC"), "{err}");
    }

    #[test]
    fn scenario_unknown_tenant_reference() {
        let err = parse_err(
            r#"
            [port.wan0]
            dpmac = "dpmac.7"
            rate = 10000
            tenant = "router"
            "#,
        );
        assert!(err.contains("wan0"), "names the port: {err}");
        assert!(err.contains("router"), "names the missing tenant: {err}");
    }

    #[test]
    fn scenario_reserved_name_declared() {
        let err = parse_err(
            r#"
            [tenant.kernel]
            dataplane = "kernel-netlink"
            max_cores = 16
            "#,
        );
        assert!(err.contains("kernel"), "{err}");
        assert!(err.contains("reserved"), "{err}");
    }

    // ADR-0015 decision 13: a DECLARED construct name must be a valid interface name and
    // never match the reserved `family.N` pattern. Four families, four distinct reasons.

    #[test]
    fn tenant_named_like_a_reserved_handle_is_rejected() {
        let err = parse_err(
            r#"
            [tenant."dpni.4"]
            dataplane = "userspace-poll"
            max_cores = 16
            "#,
        );
        assert!(err.contains("tenant.dpni.4"), "names the construct: {err}");
        assert!(err.contains("reserved"), "states the rule: {err}");
    }

    #[test]
    fn port_name_over_ifnamsiz_is_rejected() {
        let err = parse_err(
            r#"
            [port.porttoolongname0]
            dpmac = "dpmac.7"
            rate = 10000
            "#,
        );
        assert!(
            err.contains("port.porttoolongname0"),
            "names the construct: {err}"
        );
        assert!(err.contains("15-character limit"), "states the rule: {err}");
    }

    #[test]
    fn link_name_with_a_slash_is_rejected() {
        let err = parse_err(
            r#"
            [tenant.ns1]
            dataplane = "kernel-netlink"
            max_cores = 2

            [link."a/b"]
            interface_a = "ns1"
            interface_b = "kernel"
            "#,
        );
        assert!(err.contains("link.a/b"), "names the construct: {err}");
        assert!(err.contains("not allowed"), "states the rule: {err}");
    }

    #[test]
    fn fabric_name_with_whitespace_is_rejected() {
        let err = parse_err(
            r#"
            [fabric."a b"]
            switching = "hardware"
            forwarded_by = "kernel"
            members = []
            "#,
        );
        assert!(err.contains("fabric.a b"), "names the construct: {err}");
        assert!(err.contains("not allowed"), "states the rule: {err}");
    }

    #[test]
    fn duplicate_tenant_name_is_a_parse_error() {
        // Identity is structural: a second `[tenant.router]` table is a TOML key
        // redefinition, so a duplicate tenant name is unrepresentable, not validated —
        // this is the law that replaces the old hand-written check.
        let err = parse_err(
            r#"
            [tenant.router]
            dataplane = "userspace-poll"
            max_cores = 16

            [tenant.router]
            dataplane = "kernel-netlink"
            max_cores = 16
            "#,
        );
        assert!(
            err.contains("duplicate key"),
            "the format refuses the redefinition: {err}"
        );
    }

    #[test]
    fn fabric_named_like_a_port_is_rejected() {
        // Fabric-vs-fabric duplicates are format-enforced now, but a fabric named like a
        // port is a cross-type collision TOML does not prevent — the `constructs`
        // namespace still refuses it.
        let err = parse_err(
            r#"
            [port.lan0]
            dpmac = "dpmac.7"
            rate = 10000

            [fabric.lan0]
            switching = "hardware"
            forwarded_by = "kernel"
            members = ["lan0"]
            "#,
        );
        assert!(err.contains("duplicate construct name"), "{err}");
    }

    #[test]
    fn unknown_extra_family_is_rejected() {
        let err = parse_err(
            r#"
            [tenant.router]
            dataplane = "userspace-poll"
            max_cores = 16

            [extra.router]
            dpwidget = 1
            "#,
        );
        assert!(err.contains("dpwidget"), "names the family: {err}");
    }

    #[test]
    fn duplicate_family_under_one_tenant_is_a_parse_error() {
        // Identity is structural: a second `dpio` under one `[extra.<tenant>]` table is a
        // TOML key redefinition, so a duplicate (tenant, family) is unrepresentable, not
        // validated — this is the law that replaces the old hand-written check.
        let err = parse_err(
            r#"
            [tenant.router]
            dataplane = "userspace-poll"
            max_cores = 16

            [extra.router]
            dpio = 1
            dpio = 2
            "#,
        );
        assert!(
            err.contains("duplicate key"),
            "the format refuses the redefinition: {err}"
        );
    }

    #[test]
    fn extras_across_families_and_tenants_all_convert() {
        // Two families under one tenant table and a second tenant table: every
        // (tenant, family) pair lands in the set.
        let intent = parse(
            r#"
            [tenant.router]
            dataplane = "userspace-poll"
            max_cores = 16

            [extra.router]
            dpio = 2
            dpbp = 3

            [extra.kernel]
            dpmcp = 1
            "#,
        );
        assert_eq!(intent.extras.len(), 3);
        assert!(intent.extras.contains(&Extra {
            tenant: "router".into(),
            family: Family::Dpio,
            count: 2,
        }));
        assert!(intent.extras.contains(&Extra {
            tenant: "router".into(),
            family: Family::Dpbp,
            count: 3,
        }));
        assert!(intent.extras.contains(&Extra {
            tenant: "kernel".into(),
            family: Family::Dpmcp,
            count: 1,
        }));
    }

    #[test]
    fn unknown_field_is_rejected() {
        let err = parse_err(
            r#"
            [port.wan0]
            dpmac = "dpmac.7"
            rate = 10000
            speed = "fast"
            "#,
        );
        assert!(err.contains("speed") || err.contains("unknown"), "{err}");
    }

    #[test]
    fn malformed_dpmac_is_rejected() {
        let err = parse_err(
            r#"
            [port.wan0]
            dpmac = "eth3"
            rate = 10000
            "#,
        );
        assert!(err.contains("malformed `dpmac`"), "{err}");
    }

    // ---- port-only and empty documents ----

    #[test]
    fn kernel_port_only_document_parses() {
        let intent = parse(
            r#"
            [port.lan0]
            dpmac = "dpmac.7"
            rate = 10000

            [port.lan1]
            dpmac = "dpmac.8"
            rate = 10000
            "#,
        );
        assert_eq!(intent.ports.len(), 2);
        assert_eq!(intent.tenants, [] as [dpaa2_api::intent::Tenant; 0]);
        assert!(intent.ports.iter().all(|p| p.tenant.is_kernel()));
    }

    #[test]
    fn header_only_document_is_valid_and_empty() {
        let intent = parse_str(HEADER).expect("just the header parses");
        assert_eq!(intent, dpaa2_api::intent::Intent::empty());
    }

    #[test]
    fn parse_schema_accepts_a_fragment_without_resolving_references() {
        // A lone crypto fragment names an undeclared tenant; the structural gate
        // deserializes it, while full parse_str would reject the dangling reference.
        let fragment = "[[crypto]]\ntenant = \"router\"\nflows = 2\n";
        parse_schema(&format!("{HEADER}{fragment}")).expect("structural parse");
        assert!(parse_str(&format!("{HEADER}{fragment}")).is_err());
    }

    #[test]
    fn load_reads_and_parses_a_file_from_disk() {
        // Every other test drives parse_str; this one exercises the on-disk path
        // `dpaa2_config::load` takes (read the file, then parse). std only — a unique
        // name under the temp dir, removed on the way out.
        use std::io::Write;

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "dpaa2-config-load-{}-{nanos}.toml",
            std::process::id()
        ));
        let body = format!(
            "{HEADER}\
             [port.lan0]\n\
             dpmac = \"dpmac.7\"\n\
             rate = 10000\n"
        );
        std::fs::File::create(&path)
            .and_then(|mut f| f.write_all(body.as_bytes()))
            .expect("write temp topology");

        let loaded = super::load(&path);
        std::fs::remove_file(&path).expect("remove temp topology");

        let intent = loaded.expect("file loads and parses");
        assert_eq!(intent.ports.len(), 1);
        assert_eq!(intent.ports[0].name.as_str(), "lan0");
        assert!(intent.ports[0].tenant.is_kernel());
    }

    // ---- Requirement: `renamed = { from }` (ADR-0015 decision 10; task 6.3) ----

    #[test]
    fn rename_from_a_declared_construct_not_itself_renamed_is_rejected() {
        // The genuine contradiction: `eth0` claims to have been `wan0`, but `wan0` is
        // still declared and stays itself — the object would be claimed twice.
        let err = parse_err(
            r#"
            [port.eth0]
            dpmac = "dpmac.7"
            rate = 10000
            renamed = { from = "wan0" }

            [port.wan0]
            dpmac = "dpmac.8"
            rate = 10000
            "#,
        );
        assert!(err.contains("not itself renamed"), "states the rule: {err}");
        assert!(err.contains("wan0"), "names the from-target: {err}");
    }

    #[test]
    fn rename_swap_is_accepted() {
        // Both ends rename to each other in one edit: each target is itself renamed
        // away, so the refined rule (i) admits the swap.
        let intent = parse(
            r#"
            [port.wan0]
            dpmac = "dpmac.7"
            rate = 10000
            renamed = { from = "eth0" }

            [port.eth0]
            dpmac = "dpmac.8"
            rate = 10000
            renamed = { from = "wan0" }
            "#,
        );
        assert_eq!(intent.ports.len(), 2, "the swap parses to both ports");
    }

    #[test]
    fn rename_in_the_tenant_namespace_from_a_declared_tenant_is_rejected() {
        let err = parse_err(
            r#"
            [tenant.edge]
            dataplane = "userspace-poll"
            max_cores = 16
            renamed = { from = "c1" }

            [tenant.c1]
            dataplane = "userspace-poll"
            max_cores = 16
            "#,
        );
        assert!(err.contains("not itself renamed"), "states the rule: {err}");
        assert!(err.contains("c1"), "names the from-target: {err}");
    }

    #[test]
    fn plain_rename_from_an_undeclared_construct_is_accepted() {
        // The common after-a-rename case: the old name is gone, so the clause is inert.
        let intent = parse(
            r#"
            [port.eth0]
            dpmac = "dpmac.7"
            rate = 10000
            renamed = { from = "wan0" }
            "#,
        );
        assert_eq!(intent.ports[0].name.as_str(), "eth0");
    }

    #[test]
    fn accepted_rename_lands_as_renamed_and_a_sibling_is_none() {
        // An accepted `renamed = { from }` (the source undeclared, so inert) is carried
        // onto its construct as `Some`, and a sibling with no clause carries `None`
        // (task 6.5, ADR-0015 decision 10) — the matcher now sees the clause.
        let intent = parse(
            r#"
            [port.eth0]
            dpmac = "dpmac.7"
            rate = 10000
            renamed = { from = "old0" }

            [port.wan1]
            dpmac = "dpmac.8"
            rate = 10000
            "#,
        );
        let eth0 = intent
            .ports
            .iter()
            .find(|p| p.name.as_str() == "eth0")
            .expect("eth0 present");
        let wan1 = intent
            .ports
            .iter()
            .find(|p| p.name.as_str() == "wan1")
            .expect("wan1 present");
        assert_eq!(
            eth0.renamed.as_ref().map(ConstructName::as_str),
            Some("old0")
        );
        assert!(
            wan1.renamed.is_none(),
            "a construct without a clause is None"
        );
    }

    #[test]
    fn rename_from_an_invalid_interface_name_is_rejected() {
        // The `from` value must satisfy the task-6.2 interface-name rule: `dpni.4`
        // trips the reserved `family.N` pattern.
        let err = parse_err(
            r#"
            [port.eth0]
            dpmac = "dpmac.7"
            rate = 10000
            renamed = { from = "dpni.4" }
            "#,
        );
        assert!(
            err.contains("invalid rename source"),
            "names the slot: {err}"
        );
        assert!(err.contains("reserved"), "cites the 6.2 rule: {err}");
    }

    #[test]
    fn rename_across_namespaces_is_inert() {
        // A port's `from` naming a declared TENANT is not the port namespace's target,
        // so rule (i) does not fire — it is a plain, inert rename (namespaces are
        // separate).
        let intent = parse(
            r#"
            [tenant.c1]
            dataplane = "userspace-poll"
            max_cores = 16

            [port.eth0]
            dpmac = "dpmac.7"
            rate = 10000
            renamed = { from = "c1" }
            "#,
        );
        assert_eq!(intent.ports[0].name.as_str(), "eth0");
    }

    #[test]
    fn shipped_example_topology_is_valid() {
        // The example installed to /etc/dpaa2/topology.toml must always parse.
        let example = include_str!("../../../packaging/dpaa2/topology.toml");
        let intent = parse_str(example).expect("shipped example topology parses");
        assert_ne!(intent.ports, [] as [dpaa2_api::intent::Port; 0]);
    }

    // ---- Requirement: the dpcon priority knob (cross-dprc-links task 5.4) ----

    const PRIORITY_TENANT: &str = r#"
        [tenant.router]
        dataplane = "userspace-poll"
        max_cores = 16
    "#;

    #[test]
    fn scenario_dpcon_priority_parses_and_converts() {
        let intent = parse(&format!("{PRIORITY_TENANT}dpcon_priority = 3\n"));
        let priority = intent.tenants[0].priority.expect("the knob converts");
        assert_eq!(
            priority.get(),
            3,
            "the stated priority rides the neutral intent"
        );
    }

    #[test]
    fn scenario_out_of_range_dpcon_priority_is_refused() {
        for value in ["8", "-1", "999"] {
            let err = parse_err(&format!("{PRIORITY_TENANT}dpcon_priority = {value}\n"));
            assert!(err.contains("router"), "names the tenant: {err}");
            assert!(err.contains("dpcon_priority"), "names the key: {err}");
            assert!(err.contains("0..=7"), "names the range: {err}");
        }
    }

    #[test]
    fn scenario_omitted_dpcon_priority_preserves_the_intent() {
        // An omitted knob parses to today's behavior exactly: no priority on the tenant.
        let intent = parse(PRIORITY_TENANT);
        assert_eq!(intent.tenants[0].priority, None);
    }

    // ---- Requirement: the switched-domain MAC-table sizing knob (dpsw-typestate task 2.3) ----

    const SIZED_FABRIC: &str = r#"
        [tenant.router]
        dataplane = "userspace-poll"
        max_cores = 16

        [port.lan0]
        dpmac = "dpmac.7"
        rate = 10000

        [fabric.lan]
        switching = "hardware"
        forwarded_by = "router"
        members = ["lan0", "router"]
    "#;

    #[test]
    fn scenario_mac_table_size_parses_and_rides_the_neutral_fabric() {
        let intent = parse(&format!("{SIZED_FABRIC}mac_table_size = 64\n"));
        let fabric = &intent.fabrics[0];
        assert_eq!(fabric.name.as_str(), "lan");
        assert_eq!(fabric.forwarded_by, "router".into());
        assert_eq!(
            fabric.members,
            [Member::Port("lan0".into()), Member::Tenant("router".into())]
        );
        assert_eq!(fabric.mac_table_size, Some(64));
    }

    #[test]
    fn scenario_omitted_mac_table_size_is_none() {
        // An omitted knob parses to today's behavior exactly: no sizing on the fabric.
        let intent = parse(SIZED_FABRIC);
        assert_eq!(intent.fabrics[0].mac_table_size, None);
    }

    #[test]
    fn scenario_out_of_range_mac_table_size_is_refused() {
        for value in ["0", "-1", "65536"] {
            let err = parse_err(&format!("{SIZED_FABRIC}mac_table_size = {value}\n"));
            assert!(err.contains("lan"), "names the fabric: {err}");
            assert!(err.contains("mac_table_size"), "names the key: {err}");
        }
    }

    #[test]
    fn scenario_derived_fabric_fields_are_refused() {
        for (toml, key) in [
            (r#"flooding_cfg = "per_fdb""#, "flooding_cfg"),
            (r#"broadcast_cfg = "per_fdb""#, "broadcast_cfg"),
            ("ctrl_if = false", "ctrl_if"),
        ] {
            let err = parse_err(&format!("{SIZED_FABRIC}{toml}\n"));
            assert!(err.contains("lan"), "names the fabric: {err}");
            assert!(err.contains(key), "names the field: {err}");
        }
    }

    // ---- Requirement: the shared-uplink stanza (dpdmux-typestate task 3.3) ----

    const SHARED_UPLINK: &str = r#"
        [tenant.vpp]
        dataplane = "userspace-poll"
        max_cores = 8

        [tenant.app]
        dataplane = "userspace-poll"
        max_cores = 4

        [port.wan0]
        dpmac = "dpmac.7"
        rate = 10000
        tenant = "vpp"

        [shared_uplink.up0]
        steered_by = "vpp"
        uplink = "wan0"
        consumers = ["vpp", "app"]
        renamed = { from = "old0" }
    "#;

    #[test]
    fn scenario_shared_uplink_round_trips() {
        let intent = parse(SHARED_UPLINK);
        assert_eq!(
            intent.shared_uplinks,
            [SharedUplink {
                name: "up0".into(),
                steered_by: "vpp".into(),
                uplink: "wan0".into(),
                consumers: vec!["vpp".into(), "app".into()],
                renamed: Some("old0".into()),
            }]
        );
    }

    #[test]
    fn scenario_unknown_steering_owner_is_refused_at_parse() {
        let err =
            parse_err(&SHARED_UPLINK.replace(r#"steered_by = "vpp""#, r#"steered_by = "restool""#));
        assert!(err.contains("up0"), "names the construct: {err}");
        assert!(err.contains("steered_by"), "names the field: {err}");
        assert!(err.contains("restool"), "names the value: {err}");
        assert!(
            err.contains("accepted values: app, kernel, vpp"),
            "enumerates the accepted values: {err}"
        );
    }

    #[test]
    fn shared_uplink_unknown_uplink_and_consumer_are_refused_at_parse() {
        let uplink = parse_err(&SHARED_UPLINK.replace(r#"uplink = "wan0""#, r#"uplink = "ghost""#));
        assert!(uplink.contains("`uplink`"), "names the field: {uplink}");
        assert!(
            uplink.contains("accepted values: wan0"),
            "enumerates the ports: {uplink}"
        );
        let consumer = parse_err(&SHARED_UPLINK.replace(r#""app"]"#, r#""ghost"]"#));
        assert!(
            consumer.contains("`consumers`"),
            "names the field: {consumer}"
        );
        assert!(consumer.contains("ghost"), "names the value: {consumer}");
        assert!(
            consumer.contains("accepted values: app, kernel, vpp"),
            "enumerates the accepted values: {consumer}"
        );
    }

    #[test]
    fn shared_uplink_port_mac_is_refused_at_parse() {
        let mac = format!("mac = \"{}\"", MacAddr::new([2, 0, 0, 0, 0, 7]));
        for slot in [mac.as_str(), r#"mac_mode = "actuate""#] {
            let toml = SHARED_UPLINK.replace(
                r#"tenant = "vpp"

        [shared_uplink"#,
                &format!("tenant = \"vpp\"\n        {slot}\n\n        [shared_uplink"),
            );
            let err = parse_err(&toml);
            assert!(err.contains("port `wan0`"), "names the port: {err}");
            assert!(
                err.contains("shared uplink `up0`"),
                "names the construct: {err}"
            );
            assert!(err.contains("has no actuation"), "says why: {err}");
        }
    }

    #[test]
    fn shared_uplink_mac_free_port_and_other_port_mac_parse() {
        // A mac-free uplink port parses (round_trips covers it); a MAC on a port that is no
        // shared uplink's uplink still parses as before.
        let lan0_mac = MacAddr::new([2, 0, 0, 0, 0, 8]);
        let toml = format!(
            "{SHARED_UPLINK}\n[port.lan0]\ndpmac = \"dpmac.8\"\nrate = 10000\nmac = \"{lan0_mac}\"\nmac_mode = \"actuate\"\n"
        );
        let intent = parse(&toml);
        let lan0 = intent
            .ports
            .iter()
            .find(|p| p.name.as_str() == "lan0")
            .expect("lan0");
        assert_eq!(lan0.mac, Some(MacAddr::new([2, 0, 0, 0, 0, 8])));
        assert_eq!(lan0.mac_mode, MacMode::Actuate);
        let wan0 = intent
            .ports
            .iter()
            .find(|p| p.name.as_str() == "wan0")
            .expect("wan0");
        assert_eq!(wan0.mac, None);
    }

    #[test]
    fn shared_uplink_method_key_is_refused_by_name() {
        let err = parse_err(&format!("{SHARED_UPLINK}method = \"mac\"\n"));
        assert!(err.contains("method"), "names the unknown key: {err}");
    }

    #[test]
    fn shared_uplink_kernel_resolves_undeclared() {
        // The reserved kernel steers and consumes without a `[tenant.kernel]` table.
        let intent = parse(
            r#"
            [tenant.vpp]
            dataplane = "userspace-poll"
            max_cores = 8

            [port.wan0]
            dpmac = "dpmac.7"
            rate = 10000

            [shared_uplink.up0]
            steered_by = "kernel"
            uplink = "wan0"
            consumers = ["kernel", "vpp"]
            "#,
        );
        assert!(intent.shared_uplinks[0].steered_by.is_kernel());
        assert!(intent.shared_uplinks[0].consumers[0].is_kernel());
    }

    // ---- Requirement: link tables carry no attributes ----

    #[test]
    fn scenario_rate_on_a_link_is_refused() {
        let err = parse_err(
            r#"
            [tenant.a]
            dataplane = "userspace-poll"
            max_cores = 16
            [tenant.b]
            dataplane = "userspace-poll"
            max_cores = 16

            [link.wire]
            interface_a = "a"
            interface_b = "b"
            rate = 10000
            "#,
        );
        assert!(err.contains("rate"), "names the unexpected key: {err}");
        assert!(err.contains("wire"), "names the link: {err}");
    }
}
