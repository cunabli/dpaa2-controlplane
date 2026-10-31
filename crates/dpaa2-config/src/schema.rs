//! The on-disk TOML schema (the intent construct vocabulary, ADR-0013 §2).
//!
//! These types exist only to deserialize `topology.toml`; [`crate::parse`] validates
//! them and converts them into the neutral [`dpaa2_api::intent::Intent`], so no `serde` derive
//! ever leaks into the core (topology-config spec; design D10; restool-baseline). Every table is
//! `deny_unknown_fields`, so a mistyped or retired key is rejected by name rather than
//! silently ignored. Ports are keyed by their stable DPMAC anchor and never by a DPNI
//! index, and no construct carries a dpio/dpbp/dpcon/dpmcp/queue/worker count — those
//! are the derivation's (design D1; restool-baseline). Every construct table carries those retired count
//! keys as explicit rejected `Option`s (minted by [`construct_table`]) so the parser
//! names them in the "count is derived" error instead of the generic unknown-field one.
//!
//! Name slots deserialize straight into the [`TenantName`]/[`ConstructName`] newtypes
//! the neutral model uses, so a name cannot be confused among slots even in the raw
//! layer (types.rs). `serde` stays out of `dpaa2-api` (design D10; restool-baseline): the [`name`] family
//! of `deserialize_with` helpers convert through the newtypes' infallible `From<String>`
//! rather than a foreign `Deserialize` impl. Slots whose value can be *malformed* —
//! `dpmac`, `mac`, `family` — stay `String` on purpose, so [`crate::parse`] can name the
//! offending construct in the error; a `deserialize_with` type error would lose it.

use std::collections::BTreeMap;

use dpaa2_api::core::types::{ConstructName, TenantName};
use serde::{Deserialize, Deserializer};

/// Deserializes a name slot straight into its dpaa2-api newtype (types.rs), through the
/// newtype's infallible `From<String>` so `serde` need never touch `dpaa2-api` (design D10; restool-baseline).
fn name<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: From<String>,
{
    Ok(T::from(String::deserialize(de)?))
}

/// The `Option<T>` sibling of [`name`], for the optional name slots (`pool`, `tenant`).
fn name_opt<'de, D, T>(de: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: From<String>,
{
    Ok(Option::<String>::deserialize(de)?.map(T::from))
}

/// The `Vec<T>` sibling of [`name`], for a fabric's member list and a shared uplink's consumers.
fn name_vec<'de, D, T>(de: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: From<String>,
{
    Ok(Vec::<String>::deserialize(de)?
        .into_iter()
        .map(T::from)
        .collect())
}

/// Deserializes a keyed table — `[tenant.<name>]`, `[fabric.<name>]`, `[extra.<tenant>]` —
/// whose outer key names the construct. The key crosses into its dpaa2-api newtype through
/// the infallible `From<String>` (design D10; restool-baseline), like the [`name`] family of helpers, so
/// identity lives in the TOML structure: a duplicate name is a key-redefinition parse
/// error, unrepresentable rather than validated. The value deserializes as itself.
fn keyed<'de, D, K, V>(de: D) -> Result<BTreeMap<K, V>, D::Error>
where
    D: Deserializer<'de>,
    K: From<String> + Ord,
    V: Deserialize<'de>,
{
    Ok(BTreeMap::<String, V>::deserialize(de)?
        .into_iter()
        .map(|(name, value)| (K::from(name), value))
        .collect())
}

/// A `renamed = { from = "<old>" }` inline table (or `[<construct>.renamed]`
/// sub-table) declaring a construct's prior name (ADR-0015 decision 10; task 6.3).
/// Generic over the name namespace: `RawRenamed<TenantName>` on a tenant,
/// `RawRenamed<ConstructName>` on a port/link/fabric, so the `from` value crosses
/// into the same newtype the construct itself uses and no bare `String` name leaks
/// through (types.rs). `deny_unknown_fields` rejects a mistyped `from` key; the
/// `bound` keeps the derive's requirement at `From<String>` (what [`name`] needs)
/// rather than the `Deserialize` it would otherwise demand of `T`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, bound(deserialize = "T: From<String>"))]
pub struct RawRenamed<T> {
    /// The construct's prior name. [`crate::parse`] validates it as an interface
    /// name, applies rule (i), then carries the accepted clause into the neutral model
    /// as `renamed` (ADR-0015 decision 10). An anchored port's rename is already
    /// realized live: the reconciler matches the dpni by its dpmac edge and emits a
    /// `SetLabel` repair to the new name. The matcher's rename widening for unanchored
    /// constructs engages when an unanchored-family executor lands (bead gqf.57).
    #[serde(deserialize_with = "name")]
    pub from: T,
}

/// Defines a construct table that also carries the six retired count keys
/// (dpio/dpbp/dpcon/dpmcp/queues/workers) as rejected `Option`s. `serde` accepts the
/// key under `deny_unknown_fields` so [`crate::parse`] names it in the "count is
/// derived" error rather than the generic unknown-field one (topology-config spec: "A
/// count field is rejected"; design D1; restool-baseline: counts are derived, never declared). The body
/// fields are written per table; the rejected counts are appended identically to each.
macro_rules! construct_table {
    ($(#[$meta:meta])* $name:ident { $($field:tt)* }) => {
        $(#[$meta])*
        #[derive(Debug, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            $($field)*
            /// Present only to reject a derived count with a targeted error (design D1; restool-baseline).
            #[serde(default)]
            pub dpio: Option<i64>,
            /// See [`Self::dpio`].
            #[serde(default)]
            pub dpbp: Option<i64>,
            /// See [`Self::dpio`].
            #[serde(default)]
            pub dpcon: Option<i64>,
            /// See [`Self::dpio`].
            #[serde(default)]
            pub dpmcp: Option<i64>,
            /// See [`Self::dpio`].
            #[serde(default)]
            pub queues: Option<i64>,
            /// See [`Self::dpio`].
            #[serde(default)]
            pub workers: Option<i64>,
        }
    };
}

/// The whole intent document: the mandatory `[intent]` table, the keyed `[tenant.<name>]`,
/// `[port.<name>]`, `[link.<name>]`, `[fabric.<name>]`, `[shared_uplink.<name>]`, and
/// `[extra.<tenant>]` tables, and
/// the `[[crypto]]` array. `intent` is optional here only so [`crate::parse`] can emit the
/// precise "no `[intent]` table" message rather than serde's generic missing-field one.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawIntent {
    /// The document-level `[intent]` table (schema version).
    pub intent: Option<RawIntentTable>,
    /// The `[tenant.<name>]` tables, keyed by tenant name — a duplicate name is a TOML
    /// key-redefinition parse error, unrepresentable rather than validated.
    #[serde(default, deserialize_with = "keyed")]
    pub tenant: BTreeMap<TenantName, RawTenant>,
    /// The `[port.<name>]` tables, keyed by interface name (ADR-0015 decision 1) — a
    /// duplicate name is a TOML key-redefinition parse error, unrepresentable rather than
    /// validated. Name-keyed, so the built `Intent` carries ports in canonical name
    /// order; the order is cosmetic — the derivation mints the name-ordered dpni ordinal
    /// (ADR-0015 decision 5, the position-independence law), not the document position.
    #[serde(default, deserialize_with = "keyed")]
    pub port: BTreeMap<ConstructName, RawPort>,
    /// The `[link.<name>]` tables, keyed by link name (ADR-0015 decision 1) — a duplicate
    /// name is a TOML key-redefinition parse error, unrepresentable rather than validated.
    /// Name-keyed like [`Self::port`].
    #[serde(default, deserialize_with = "keyed")]
    pub link: BTreeMap<ConstructName, RawLink>,
    /// The `[fabric.<name>]` tables, keyed by fabric name — a duplicate name is a TOML
    /// key-redefinition parse error, unrepresentable rather than validated.
    #[serde(default, deserialize_with = "keyed")]
    pub fabric: BTreeMap<ConstructName, RawFabric>,
    /// The `[shared_uplink.<name>]` tables, keyed by name (design D5 (dpdmux-typestate)) —
    /// a duplicate name is a TOML key-redefinition parse error.
    #[serde(default, deserialize_with = "keyed")]
    pub shared_uplink: BTreeMap<ConstructName, RawSharedUplink>,
    /// The `[[crypto]]` array (ordered — declaration order numbers each dpseci).
    #[serde(default)]
    pub crypto: Vec<RawCrypto>,
    /// The `[extra.<tenant>]` map: the additive raise-only override channel (design D5; ADR-0003),
    /// each per-tenant table carrying `family = count` pairs. Identity is structural, so
    /// a duplicate (tenant, family) is a TOML key-redefinition parse error,
    /// unrepresentable rather than validated. The inner family key stays `String` on
    /// purpose, so [`crate::parse`] can name an unknown family a type error would lose.
    #[serde(default, deserialize_with = "keyed")]
    pub extra: BTreeMap<TenantName, BTreeMap<String, i64>>,
}

/// The `[intent]` table: the document-level properties anchor (design D1; restool-baseline).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawIntentTable {
    /// The mandatory schema version, the `apiVersion` idiom. `Option` only so the
    /// parser can name the accepted versions when it is absent.
    pub schema: Option<i64>,
}

/// Where a tenant's dataplane runs, as written in TOML (design D1; restool-baseline).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RawDataplane {
    /// The kernel's own driver, over netlink.
    KernelNetlink,
    /// A userspace poll-mode process (VPP, DPDK).
    UserspacePoll,
    /// A userspace event-driven process (declared, refused until priced).
    UserspaceEvent,
}

/// How a tenant sits in the container tree, as written in TOML (design D6a).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RawIsolation {
    /// A holder that accepts legal drawers into its own dprc.
    Public,
    /// Community co-residency inside a `pool` holder's dprc.
    Restricted,
    /// Its own child dprc, MC-isolated from siblings — the default.
    #[default]
    Isolated,
}

construct_table! {
    /// A `[tenant.<name>]` table (design D1; restool-baseline). The name lives in the table key, so a
    /// duplicate name is a TOML key-redefinition parse error, unrepresentable rather than
    /// validated; the reserved `kernel` key is refused in [`crate::parse`].
    RawTenant {
        /// Where its dataplane runs, and the sizing regime it selects.
        pub dataplane: RawDataplane,
        /// The core budget the derived thread count must fit under.
        pub max_cores: i64,
        /// Its place in the container tree (default [`RawIsolation::Isolated`]).
        #[serde(default)]
        pub isolation: RawIsolation,
        /// The optional dpcon work-queue priority `0..=7` the tenant's consumers ride
        /// (cross-dprc-links design D9; DPCON-I3). Absent ⇒ today's behavior; [`crate::parse`]
        /// converts it through `DpconPriority::new` and refuses an out-of-range value.
        #[serde(default)]
        pub dpcon_priority: Option<i64>,
        /// A restricted tenant's public holder; absent otherwise.
        #[serde(default, deserialize_with = "name_opt")]
        pub pool: Option<TenantName>,
        /// An optional `renamed = { from = "<old>" }` declaring the tenant's prior
        /// name (ADR-0015 decision 10; task 6.3). Validated in [`crate::parse`] and
        /// carried into the neutral model as `renamed` for the matcher (task 6.5).
        #[serde(default)]
        pub renamed: Option<RawRenamed<TenantName>>,
    }
}

/// How a port's MAC is treated, as written in TOML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RawMacMode {
    /// Verify only (default).
    #[default]
    Assert,
    /// Set the DPNI primary MAC.
    Actuate,
}

construct_table! {
    /// A `[port.<name>]` table (design D1; restool-baseline). The interface name lives in the table key
    /// (ADR-0015 decision 1), so a duplicate name is a TOML key-redefinition parse error,
    /// unrepresentable rather than validated.
    RawPort {
        /// The stable DPMAC anchor, e.g. `"dpmac.7"`. Fallible, so it stays `String`:
        /// [`crate::parse`] must name the offending port when it is malformed.
        pub dpmac: String,
        /// The rate the port must deliver, in Mbps.
        pub rate: i64,
        /// The owning tenant; absent ⇒ the reserved `kernel` terminates the port.
        #[serde(default, deserialize_with = "name_opt")]
        pub tenant: Option<TenantName>,
        /// The port's known/declared MAC, e.g. `"02:00:00:00:00:07"`. Fallible, so it
        /// stays `String`: [`crate::parse`] must name the offending port when it is
        /// malformed.
        #[serde(default)]
        pub mac: Option<String>,
        /// Whether the MAC is asserted (default) or actuated.
        #[serde(default)]
        pub mac_mode: RawMacMode,
        /// Present only to reject DPNI-index pinning with a targeted error; a value
        /// here is always invalid (topology-config spec).
        #[serde(default)]
        pub dpni: Option<String>,
        /// An optional `renamed = { from = "<old>" }` declaring the port's prior name
        /// (ADR-0015 decision 10; task 6.3). Shares the port/link/fabric namespace.
        #[serde(default)]
        pub renamed: Option<RawRenamed<ConstructName>>,
    }
}

construct_table! {
    /// A `[link.<name>]` table: a dpni↔dpni pseudo-wire between two tenant ends (design
    /// D1). The link name lives in the table key (ADR-0015 decision 1), so a duplicate
    /// name is a TOML key-redefinition parse error, unrepresentable rather than validated.
    RawLink {
        /// The tenant whose interface terminates one end.
        #[serde(deserialize_with = "name")]
        pub interface_a: TenantName,
        /// The tenant whose interface terminates the other end.
        #[serde(deserialize_with = "name")]
        pub interface_b: TenantName,
        /// Present only to reject a link `rate` with a targeted, link-named error (cross-dprc-links design D9):
        /// no NXP script ever used link rates, so the attribute stays unexpressed.
        #[serde(default)]
        pub rate: Option<i64>,
        /// An optional `renamed = { from = "<old>" }` declaring the link's prior name
        /// (ADR-0015 decision 10; task 6.3). Shares the port/link/fabric namespace.
        #[serde(default)]
        pub renamed: Option<RawRenamed<ConstructName>>,
    }
}

/// Who forwards between a fabric's members, as written in TOML (design D1; restool-baseline).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RawSwitching {
    /// A dpsw, which only the kernel can drive.
    Hardware,
    /// The forwarding tenant bridges its own dpnis; the MC never sees it.
    Software,
}

construct_table! {
    /// A `[fabric.<name>]` table: one switched domain over its members (design D1; restool-baseline). The
    /// name lives in the table key (the dpsw provenance key), so a duplicate name is a TOML
    /// key-redefinition parse error, unrepresentable rather than validated.
    RawFabric {
        /// Hardware (a dpsw) or software (own bridging).
        pub switching: RawSwitching,
        /// The tenant that runs the forwarding plane.
        #[serde(deserialize_with = "name")]
        pub forwarded_by: TenantName,
        /// The members, in declaration order — each names a port, tenant, or fabric.
        #[serde(default, deserialize_with = "name_vec")]
        pub members: Vec<ConstructName>,
        /// The optional learnable MACs per switched domain (dpsw-typestate design D3).
        /// Fallible, so it stays `i64`: [`crate::parse`] must name the offending fabric
        /// when it is out of range; a `u16` type error would lose it.
        #[serde(default)]
        pub mac_table_size: Option<i64>,
        /// Present only to reject the flooding config with a targeted, fabric-named error:
        /// it is a bindability-law derivation output (dpsw-typestate design D3), never intent.
        #[serde(default)]
        pub flooding_cfg: Option<String>,
        /// Present only to reject the broadcast config with a targeted, fabric-named error:
        /// it is a bindability-law derivation output (dpsw-typestate design D3), never intent.
        #[serde(default)]
        pub broadcast_cfg: Option<String>,
        /// Present only to reject the control-interface flag with a targeted, fabric-named
        /// error: it is a bindability-law derivation output (dpsw-typestate design D3), never intent.
        #[serde(default)]
        pub ctrl_if: Option<bool>,
        /// An optional `renamed = { from = "<old>" }` declaring the fabric's prior
        /// name (ADR-0015 decision 10; task 6.3). Shares the port/link/fabric namespace.
        #[serde(default)]
        pub renamed: Option<RawRenamed<ConstructName>>,
    }
}

construct_table! {
    /// A `[shared_uplink.<name>]` table: one dpmac shared by consumer tenants through a
    /// dpdmux (dpdmux-typestate design D5). A consumer names only its tenant; the
    /// consumer's regime is that tenant's declared `dataplane`. Every other dpdmux value
    /// is derived, so a `method`, `regime`, or `num_ifs` key is an unknown field (topology-config delta, dpdmux-typestate).
    RawSharedUplink {
        /// The tenant that steers the demux; its dataplane picks the method.
        #[serde(deserialize_with = "name")]
        pub steered_by: TenantName,
        /// The declared port whose dpmac the demux shares.
        #[serde(deserialize_with = "name")]
        pub uplink: ConstructName,
        /// The consumer tenants, in declaration order (downlink interfaces 1..N).
        #[serde(default, deserialize_with = "name_vec")]
        pub consumers: Vec<TenantName>,
        /// An optional `renamed = { from = "<old>" }` declaring the shared uplink's prior
        /// name (ADR-0015 decision 10). Shares the port/link/fabric namespace.
        #[serde(default)]
        pub renamed: Option<RawRenamed<ConstructName>>,
    }
}

construct_table! {
    /// A `[[crypto]]` table: one accelerator for one tenant, sized by its own flows.
    RawCrypto {
        /// The owning tenant.
        #[serde(deserialize_with = "name")]
        pub tenant: TenantName,
        /// The flow demand this block sizes its own dpseci to.
        pub flows: i64,
    }
}
