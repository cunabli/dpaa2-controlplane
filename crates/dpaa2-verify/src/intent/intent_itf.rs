//! Reader and comparator for frozen intent-model ITF traces
//! (`models/traces/intent/*.itf.json`, emitted by `models/intent/replay.qnt`).
//!
//! quint-connect evaluation (task 3.2, design D9; ADR-0006): Informal's `quint-connect`
//! MBT crate was weighed against this hand-rolled reader and NOT adopted. It is
//! a *step-driver* framework — a `Driver::step(&mut self, &Step)` trait that
//! walks a system-under-test through a model's transitions — whereas an intent
//! trace is one state feeding a *pure* `compile`, so its paradigm does not fit;
//! and it maps trace states with `serde::Deserialize`, which `dpaa2-api` refuses
//! to carry (design D10; restool-baseline), so adopting it would need serde mirror types in verify
//! plus ~7 new dependencies (quint-connect, -macros, itf, tempfile, colored,
//! rand, similar) — code and deps ADDED, none retired. The few-dependencies
//! tenet decides against it (design D9; ADR-0006). The stepped-machine revisit trigger
//! fired at task 6.7 — `edits.qnt` is a perturb/converge stepped machine and
//! `tests/intent_edit_replay.rs` walks its frozen sweeps — and was re-judged
//! for hand-rolled trace replay: the D10 (restool-baseline) no-serde stance and the ~7 added
//! dependencies decide it alone. Revisit if `dpaa2-api` ever gains serde.
//!
//! Structural comparison (design D9; ADR-0006): the model is the oracle. Each trace's
//! frozen `intent`/`inv` are parsed into the Rust [`Intent`]/[`Inventory`] and
//! re-compiled by the Rust [`compile`]; the frozen `outcome` is parsed into the
//! same [`Outcome`] projection and the two are asserted equal — objects (key,
//! container, attributes, provenance key), edges (both ends and provenance key),
//! emission order, the provenance DAG, warnings, and (the refused arm) the
//! refusal set. `PlannedObject`/`Edge` have no public constructor (witness-only,
//! design D6; ADR-0004), so both sides project to tuples of their *public* leaf types
//! ([`ObjectKey`], [`Container`], [`Attributes`], [`AttachPoint`], [`ProvenanceKey`], [`ProvenanceNode`]),
//! which carry the derived equality this diff rides on.
//!
//! The one mapping layer (the only place the two encodings are reconciled):
//! - `Compiled::Ok{plan,warnings}` / `Refused(set)` ⇒ Rust `Result<_, set>`;
//! - refusal tags `ReservedAnchor`/`ForeignAnchor` ⇒ [`Refusal::Reserved`] /
//!   [`Refusal::Foreign`] (refuse.qnt DEVIATION; the accepted ADR-0013 §5
//!   spelling);
//! - `#bigint` strings ⇒ `i64`/`u32` (`itf::int64`/`itf::num`);
//! - a refusal's `Set[str]` payload (`DoubleClaimed.constructs`) ⇒ a sorted
//!   `Vec<ConstructName>`, matching the `BTreeSet`-derived order the Rust compiler emits.
//!
//! A tenant's `priority` and a port's `mac`/`mac_mode` are Rust-only fields: the model's
//! `Tenant` and `Port` (`types.qnt`) carry none, so the reader sets them to their absent
//! values (bead dpaa2-controlplane-dla.3).
//!
//! The raw escape decode accepts only `PfdrInPeb`: the intent model takes every option mask
//! from the two dpni profiles (`dpni.qnt` `PMD_PROFILE`, `KERNEL_PROFILE`;
//! dpni-typestate design D3) or the escape-free dpseci block, so it never emits
//! `HasReplication`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use dpaa2_api::core::family::{DERIVED_FAMILIES, Family, Permission};
use dpaa2_api::core::inventory::{
    Availability, Ceiling, DpmacLinkType, DpmacOffer, EthInterface, Inventory,
};
use dpaa2_api::core::model::{DpmacId, MacMode};
use dpaa2_api::core::types::{ConstructName, TenantName};
use dpaa2_api::families::dpdmux::{DpdmuxCfg, Method};
use dpaa2_api::families::dpni::{
    DistKeySize, DpniCfg, DpniOpt, FsEntries, MacFilterEntries, NumCeetmCh, NumCgs, NumOpr,
    NumQueues, NumTcs, OptionMask, QosEntries, RawEscape, VlanFilterEntries,
};
use dpaa2_api::families::dpseci::DpseciCfg;
use dpaa2_api::intent::compiled::{
    AttachPoint, Attributes, Container, Measurement, ObjectKey, ProvenanceKey, ProvenanceNode,
};
use dpaa2_api::intent::refuse::{Compiled, Referrer, Refusal, Warning, compile};
use dpaa2_api::intent::{
    Crypto, Dataplane, Extra, Fabric, Intent, Isolation, Link, Member, Port, SharedUplink,
    Switching, Tenant, TenantRef,
};

use crate::itf::{family_of_tag, field, int64, num, set_items, tag, text};

// ---- the comparable projection ----

/// A planned object as its public leaf tuple: `(key, container, attributes, provenance)`.
type PlainObj = (ObjectKey, Container, Attributes, ProvenanceKey);
/// A connection as its public leaf tuple: `(end a, end b, provenance)`.
type PlainEdge = (AttachPoint, AttachPoint, ProvenanceKey);

/// The accepted arm's plan, projected to comparable public leaves plus warnings.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PlainOk {
    /// The planned objects.
    pub objs: BTreeSet<PlainObj>,
    /// The connection edges.
    pub edges: BTreeSet<PlainEdge>,
    /// The emission order.
    pub order: Vec<ObjectKey>,
    /// The provenance DAG.
    pub provenance: BTreeMap<ProvenanceKey, ProvenanceNode>,
    /// The non-fatal warnings.
    pub warnings: BTreeSet<Warning>,
}

/// The comparable projection of a `compile` result: the plan (Ok) or the
/// complete refusal set (Err). Both the Rust compiler's output and the model's
/// frozen `outcome` land here so a `==` is the whole conformance check.
pub type Outcome = Result<PlainOk, BTreeSet<Refusal>>;

/// One replay case: the two `compile` inputs and the model's frozen outcome.
pub struct ReplayCase {
    /// The parsed intent (`compile`'s first input).
    pub intent: Intent,
    /// The parsed inventory (`compile`'s second input).
    pub inv: Inventory,
    /// The model's own `compile` outcome, projected for comparison (the oracle).
    pub outcome: Outcome,
}

impl ReplayCase {
    /// Runs the Rust [`compile`] over this case's inputs and projects it into the
    /// comparable [`Outcome`], to assert against the model's frozen `outcome`.
    ///
    /// # Errors
    ///
    /// The `Err` arm is not a failure: it carries `compile`'s complete refusal
    /// set, the refused half of the [`Outcome`] the caller compares.
    pub fn rust_outcome(&self) -> Outcome {
        project(&compile(&self.intent, &self.inv))
    }
}

/// Projects a Rust `compile` result into the comparable [`Outcome`], reading the
/// witness-built `PlannedObject`/`Edge` through their public accessors.
fn project(r: &Result<Compiled, BTreeSet<Refusal>>) -> Outcome {
    match r {
        Ok(c) => Ok(PlainOk {
            objs: c
                .plan
                .objects
                .iter()
                .map(|o| {
                    (
                        o.key().clone(),
                        o.container().clone(),
                        o.attributes().clone(),
                        o.provenance().clone(),
                    )
                })
                .collect(),
            edges: c
                .plan
                .edges
                .iter()
                .map(|e| (e.a().clone(), e.b().clone(), e.provenance().clone()))
                .collect(),
            order: c.plan.order.clone(),
            provenance: c.plan.provenance.clone(),
            warnings: c.warnings.clone(),
        }),
        Err(rs) => Err(rs.clone()),
    }
}

// ---- intent-alphabet shape helpers (atop itf.rs's field/text/set_items) ----

/// A JSON string as a [`TenantName`] — the boundary conversion for a name slot the
/// model spells as a bare `str` but the Rust intent types distinguish.
pub(crate) fn tname(v: &Value) -> Result<TenantName, String> {
    Ok(text(v)?.into())
}

/// A JSON string as a [`ConstructName`] (a port/link/fabric or any construct name).
pub(crate) fn cname(v: &Value) -> Result<ConstructName, String> {
    Ok(text(v)?.into())
}

fn flag(v: &Value) -> Result<bool, String> {
    v.as_bool().ok_or_else(|| format!("not a bool: {v}"))
}

/// A string slot as the neutral `renamed`/`label` `Option`: `""` ⇒ `None`, else
/// `Some(name)`. This decodes the model layers that still spell the slot as a bare
/// `str` — `edits.qnt`'s change `from`/`label` (`edits_itf.rs`) — not the intent
/// records' `from`, which is now the `Rename` sum (see [`rename`]). Generic over the
/// name newtype, the field type driving the inference.
pub(crate) fn opt_name<T: From<String>>(v: &Value) -> Result<Option<T>, String> {
    let s = text(v)?;
    Ok(if s.is_empty() { None } else { Some(s.into()) })
}

/// The intent records' `from` slot — the model's `Rename` sum (`types.qnt`, design D2; ADR-0002)
/// — as the neutral `renamed` field, which IS that two-case sum: `NotRenamed` ⇒ `None`,
/// `RenamedFrom(name)` ⇒ `Some(name)`, the accepted rename clause the matcher consumes
/// (ADR-0015 decision 10 / task 6.5). Decodes the sum by tag exactly as [`tenant_ref`]
/// does. Generic over the name newtype (a tenant reads `Option<TenantName>`, a construct
/// `Option<ConstructName>`), the field type driving the inference.
fn rename<T: From<String>>(v: &Value) -> Result<Option<T>, String> {
    match tag(v)? {
        "NotRenamed" => Ok(None),
        "RenamedFrom" => Ok(Some(text(&v["value"])?.into())),
        t => Err(format!("unknown rename `{t}`")),
    }
}

/// The `[key, value]` pairs of an ITF `#map`.
pub(crate) fn map_items(v: &Value) -> Result<&Vec<Value>, String> {
    v["#map"]
        .as_array()
        .ok_or_else(|| format!("not a #map: {v}"))
}

pub(crate) fn list_items(v: &Value) -> Result<&Vec<Value>, String> {
    v.as_array().ok_or_else(|| format!("not a list: {v}"))
}

/// The [`Family`] whose ITF constructor tag this is (the shared
/// [`crate::itf::family_of_tag`] scan).
fn family(v: &Value) -> Result<Family, String> {
    let t = tag(v)?;
    family_of_tag(t).ok_or_else(|| format!("unknown family tag `{t}`"))
}

// ---- intent ----

fn dataplane(v: &Value) -> Result<Dataplane, String> {
    match tag(v)? {
        "KernelNetlink" => Ok(Dataplane::KernelNetlink),
        "UserspacePoll" => Ok(Dataplane::UserspacePoll),
        "UserspaceEvent" => Ok(Dataplane::UserspaceEvent),
        t => Err(format!("unknown dataplane `{t}`")),
    }
}

fn isolation(v: &Value) -> Result<Isolation, String> {
    match tag(v)? {
        "Public" => Ok(Isolation::Public),
        // The `Restricted` payload is the pool holder name (vocabulary-v2 D1).
        "Restricted" => Ok(Isolation::Restricted {
            pool: tname(&v["value"])?,
        }),
        "Isolated" => Ok(Isolation::Isolated),
        t => Err(format!("unknown isolation `{t}`")),
    }
}

fn switching(v: &Value) -> Result<Switching, String> {
    match tag(v)? {
        "Hardware" => Ok(Switching::Hardware),
        "Software" => Ok(Switching::Software),
        t => Err(format!("unknown switching `{t}`")),
    }
}

/// A `TenantRef` sum: `Kernel` (a nullary constructor, `value` is the empty tuple)
/// or `Named(str)` (vocabulary-v2 D2). The reserved kernel and a declared tenant,
/// one encoding — a port owner and each link end.
fn tenant_ref(v: &Value) -> Result<TenantRef, String> {
    match tag(v)? {
        "Kernel" => Ok(TenantRef::Kernel),
        "Named" => Ok(TenantRef::Named(tname(&v["value"])?)),
        t => Err(format!("unknown tenant ref `{t}`")),
    }
}

/// A `Referrer` sum (vocabulary-v2 D3): the model's `Ref`-prefixed constructors
/// (`refuse.qnt`, prefixed to dodge Quint's type/constructor clash) map to the clean
/// `Referrer::*` variants, exactly as `MPort` ⇒ `Member::Port` above. Port/link/fabric
/// carry a construct name; crypto/extra/pool carry the referencing tenant name.
pub(crate) fn referrer(v: &Value) -> Result<Referrer, String> {
    let p = &v["value"];
    match tag(v)? {
        "RefPort" => Ok(Referrer::Port(cname(p)?)),
        "RefLinkEnd" => Ok(Referrer::LinkEnd(cname(p)?)),
        "RefFabric" => Ok(Referrer::Fabric(cname(p)?)),
        "RefCrypto" => Ok(Referrer::Crypto(tname(p)?)),
        "RefExtra" => Ok(Referrer::Extra(tname(p)?)),
        "RefPool" => Ok(Referrer::Pool(tname(p)?)),
        t => Err(format!("unknown referrer `{t}`")),
    }
}

fn member(v: &Value) -> Result<Member, String> {
    let p = &v["value"];
    match tag(v)? {
        "MPort" => Ok(Member::Port(cname(p)?)),
        "MTenant" => Ok(Member::Tenant(tname(p)?)),
        "MFabric" => Ok(Member::Fabric(cname(p)?)),
        t => Err(format!("unknown member `{t}`")),
    }
}

fn tenant(v: &Value) -> Result<Tenant, String> {
    Ok(Tenant {
        name: tname(field(v, "name")?)?,
        dataplane: dataplane(field(v, "dataplane")?)?,
        max_cores: int64(field(v, "maxCores")?)?,
        isolation: isolation(field(v, "isolation")?)?,
        renamed: rename(field(v, "from")?)?,
        priority: None,
    })
}

fn port(v: &Value) -> Result<Port, String> {
    Ok(Port {
        name: cname(field(v, "name")?)?,
        dpmac: DpmacId::new(num(field(v, "dpmac")?)?),
        rate: int64(field(v, "rate")?)?,
        tenant: tenant_ref(field(v, "tenant")?)?,
        // `mac`/`mac_mode` are actuation-only facts the derivation never reads; the
        // Quint model omits them, so the ITF trace carries none — default them.
        mac: None,
        mac_mode: MacMode::default(),
        renamed: rename(field(v, "from")?)?,
    })
}

fn link(v: &Value) -> Result<Link, String> {
    Ok(Link {
        name: cname(field(v, "name")?)?,
        interface_a: tenant_ref(field(v, "interfaceA")?)?,
        interface_b: tenant_ref(field(v, "interfaceB")?)?,
        renamed: rename(field(v, "from")?)?,
    })
}

fn fabric(v: &Value) -> Result<Fabric, String> {
    Ok(Fabric {
        name: cname(field(v, "name")?)?,
        switching: switching(field(v, "switching")?)?,
        forwarded_by: tname(field(v, "forwardedBy")?)?,
        members: list_items(field(v, "members")?)?
            .iter()
            .map(member)
            .collect::<Result<_, _>>()?,
        mac_table_size: match opt_int(field(v, "macTableSize")?)? {
            Some(n) => {
                Some(u16::try_from(n).map_err(|_| format!("macTableSize {n} out of u16 range"))?)
            }
            None => None,
        },
        renamed: rename(field(v, "from")?)?,
    })
}

fn shared_uplink(v: &Value) -> Result<SharedUplink, String> {
    Ok(SharedUplink {
        name: cname(field(v, "name")?)?,
        steered_by: tname(field(v, "steeredBy")?)?,
        uplink: cname(field(v, "uplink")?)?,
        consumers: list_items(field(v, "consumers")?)?
            .iter()
            .map(tname)
            .collect::<Result<_, _>>()?,
        renamed: rename(field(v, "from")?)?,
    })
}

fn crypto(v: &Value) -> Result<Crypto, String> {
    Ok(Crypto {
        tenant: tname(field(v, "tenant")?)?,
        flows: int64(field(v, "flows")?)?,
    })
}

fn extra(v: &Value) -> Result<Extra, String> {
    Ok(Extra {
        tenant: tname(field(v, "tenant")?)?,
        family: family(field(v, "family")?)?,
        count: int64(field(v, "count")?)?,
    })
}

pub(crate) fn intent(v: &Value) -> Result<Intent, String> {
    Ok(Intent {
        tenants: list_items(field(v, "tenants")?)?
            .iter()
            .map(tenant)
            .collect::<Result<_, _>>()?,
        ports: list_items(field(v, "ports")?)?
            .iter()
            .map(port)
            .collect::<Result<_, _>>()?,
        links: list_items(field(v, "links")?)?
            .iter()
            .map(link)
            .collect::<Result<_, _>>()?,
        fabrics: list_items(field(v, "fabrics")?)?
            .iter()
            .map(fabric)
            .collect::<Result<_, _>>()?,
        crypto: list_items(field(v, "crypto")?)?
            .iter()
            .map(crypto)
            .collect::<Result<_, _>>()?,
        extras: set_items(field(v, "extras")?)?
            .iter()
            .map(extra)
            .collect::<Result<_, _>>()?,
        shared_uplinks: list_items(field(v, "sharedUplinks")?)?
            .iter()
            .map(shared_uplink)
            .collect::<Result<_, _>>()?,
    })
}

// ---- inventory ----

fn eth_if(v: &Value) -> Result<EthInterface, String> {
    match tag(v)? {
        "XFI" => Ok(EthInterface::Xfi),
        "CAUI" => Ok(EthInterface::Caui),
        "RGMII" => Ok(EthInterface::Rgmii),
        t => Err(format!("unknown ethIf `{t}`")),
    }
}

fn dpmac_link_type(v: &Value) -> Result<DpmacLinkType, String> {
    match tag(v)? {
        "LinkNone" => Ok(DpmacLinkType::None),
        "LinkFixed" => Ok(DpmacLinkType::Fixed),
        "LinkPhy" => Ok(DpmacLinkType::Phy),
        "LinkBackplane" => Ok(DpmacLinkType::Backplane),
        t => Err(format!("unknown linkType `{t}`")),
    }
}

fn availability(v: &Value) -> Result<Availability, String> {
    match tag(v)? {
        "Free" => Ok(Availability::Free),
        "Reserved" => Ok(Availability::Reserved(text(&v["value"])?)),
        "Foreign" => Ok(Availability::Foreign(text(&v["value"])?)),
        t => Err(format!("unknown availability `{t}`")),
    }
}

fn dpmac_offer(v: &Value) -> Result<DpmacOffer, String> {
    Ok(DpmacOffer {
        id: DpmacId::new(num(field(v, "id")?)?),
        max_rate: int64(field(v, "maxRate")?)?,
        eth_if: eth_if(field(v, "ethIf")?)?,
        link_type: dpmac_link_type(field(v, "linkType")?)?,
        avail: availability(field(v, "avail")?)?,
    })
}

fn ceiling(v: &Value) -> Result<Ceiling, String> {
    match tag(v)? {
        "Counted" => Ok(Ceiling::Counted(int64(&v["value"])?)),
        "Observed" => Ok(Ceiling::Observed {
            n: int64(field(&v["value"], "n")?)?,
            provenance: text(field(&v["value"], "provenance")?)?,
        }),
        "Unknown" => Ok(Ceiling::Unknown),
        t => Err(format!("unknown ceiling `{t}`")),
    }
}

/// An ITF-encoded `ObjId` `{ fam, num }` (the inventory `foreign` map's key).
fn obj_id(v: &Value) -> Result<(Family, u32), String> {
    Ok((family(field(v, "fam")?)?, num(field(v, "num")?)?))
}

fn inventory(v: &Value) -> Result<Inventory, String> {
    let mut dpmacs = BTreeMap::new();
    for pair in map_items(field(v, "dpmacs")?)? {
        let offer = dpmac_offer(&pair[1])?;
        dpmacs.insert(DpmacId::new(num(&pair[0])?), offer);
    }
    // The model's `foreign` map records DPL-owned objects by their owner label; it
    // decodes into the Rust `labels` map, where availability_of judges each label
    // against the declared-name set. The model's owners ("dpl", third-party names) are
    // never declared names, so they read Foreign exactly as the model's availabilityOf
    // does (correspondence preserved).
    let mut labels = BTreeMap::new();
    for pair in map_items(field(v, "foreign")?)? {
        labels.insert(obj_id(&pair[0])?, text(&pair[1])?);
    }
    let mut ceilings = BTreeMap::new();
    for pair in map_items(field(v, "ceilings")?)? {
        ceilings.insert(family(&pair[0])?, ceiling(&pair[1])?);
    }
    // The model's ceilings domain is every derived family; a gap is a stale trace (bead dpaa2-controlplane-dla.5).
    if let Some(missing) = DERIVED_FAMILIES.iter().find(|f| !ceilings.contains_key(*f)) {
        return Err(format!(
            "inventory `ceilings` lacks derived family `{missing:?}`"
        ));
    }
    Ok(Inventory {
        cpus: num(field(v, "cpus")?)?,
        dpmacs,
        labels,
        ceilings,
    })
}

// ---- the plan (outcome, accepted arm) ----

fn perm(v: &Value) -> Result<Permission, String> {
    match tag(v)? {
        "Spawn" => Ok(Permission::Spawn),
        "Alloc" => Ok(Permission::Alloc),
        "ObjCreate" => Ok(Permission::ObjCreate),
        "IrqCfg" => Ok(Permission::IrqCfg),
        "TopologyChanges" => Ok(Permission::TopologyChanges),
        t => Err(format!("unknown perm `{t}`")),
    }
}

fn key(v: &Value) -> Result<ObjectKey, String> {
    Ok(ObjectKey::new(
        text(field(v, "tenant")?)?,
        family(field(v, "family")?)?,
        num(field(v, "ordinal")?)?,
    ))
}

fn container(v: &Value) -> Result<Container, String> {
    match tag(v)? {
        "Root" => Ok(Container::Root),
        "Child" => Ok(Container::Child(tname(&v["value"])?)),
        t => Err(format!("unknown container `{t}`")),
    }
}

fn dpni_opt(v: &Value) -> Result<DpniOpt, String> {
    match tag(v)? {
        "SingleSender" => Ok(DpniOpt::SingleSender),
        "CustomCg" => Ok(DpniOpt::CustomCg),
        "HasKeyMasking" => Ok(DpniOpt::HasKeyMasking),
        "HasOpr" => Ok(DpniOpt::HasOpr),
        "OprPerTc" => Ok(DpniOpt::OprPerTc),
        "TxFrmRelease" => Ok(DpniOpt::TxFrmRelease),
        "HasPolicing" => Ok(DpniOpt::HasPolicing),
        "SharedCongestion" => Ok(DpniOpt::SharedCongestion),
        "NoMacFilter" => Ok(DpniOpt::NoMacFilter),
        "StashingDis" => Ok(DpniOpt::StashingDis),
        t => Err(format!("unknown dpni opt `{t}`")),
    }
}

fn raw_escape(v: &Value) -> Result<RawEscape, String> {
    match tag(v)? {
        "PfdrInPeb" => Ok(RawEscape::PfdrInPeb),
        t => Err(format!("unknown raw escape `{t}`")),
    }
}

fn option_mask(v: &Value) -> Result<OptionMask, String> {
    let mut m = OptionMask::empty();
    for f in set_items(field(v, "flags")?)? {
        m = m.with_flag(dpni_opt(f)?);
    }
    for e in set_items(field(v, "escapes")?)? {
        m = m.with_escape(raw_escape(e)?);
    }
    Ok(m)
}

/// The frozen `CreateCfg` (`dpni.qnt` `type CreateCfg`) as the Rust [`DpniCfg`]: every
/// range field is in-envelope on an accepted trace, so the refined constructors succeed.
fn dpni_cfg(v: &Value) -> Result<DpniCfg, String> {
    // Each numeric field is a `#bigint` inside the restool envelope; narrow to the u16
    // the refined range type carries, then construct it (fallible only off-envelope).
    macro_rules! ranged {
        ($ty:ty, $f:literal) => {{
            let n = u16::try_from(num(field(v, $f)?)?).map_err(|e| e.to_string())?;
            <$ty>::new(n).map_err(|e| e.to_string())?
        }};
    }
    Ok(DpniCfg {
        options: option_mask(field(v, "options")?)?,
        num_queues: ranged!(NumQueues, "numQueues"),
        num_tcs: ranged!(NumTcs, "numTcs"),
        mac_filter_entries: ranged!(MacFilterEntries, "macFilterEntries"),
        vlan_filter_entries: ranged!(VlanFilterEntries, "vlanFilterEntries"),
        qos_entries: ranged!(QosEntries, "qosEntries"),
        fs_entries: ranged!(FsEntries, "fsEntries"),
        num_cgs: ranged!(NumCgs, "numCgs"),
        dist_key_size: ranged!(DistKeySize, "distKeySize"),
        num_ceetm_ch: ranged!(NumCeetmCh, "numCeetmCh"),
        num_opr: ranged!(NumOpr, "numOpr"),
        root_container: flag(field(v, "rootContainer")?)?,
    })
}

/// The frozen dpseci `CreateCfg` (`dpseci_lifecycle.qnt` `dpseci_lifecycle` `type CreateCfg`) as the
/// Rust [`DpseciCfg`]. The derived block is in-envelope on an accepted trace, so the
/// classify-order constructor succeeds. The dpseci option vocabulary is distinct from
/// dpni's, so its [`OptionMask`]/[`RawEscape`] are named fully qualified — the unqualified
/// names in scope are dpni's.
fn dpseci_cfg(v: &Value) -> Result<DpseciCfg, String> {
    use dpaa2_api::families::dpseci::{DpseciOpt, OptionMask as DsMask, RawEscape as DsEscape};
    let opts = field(v, "options")?;
    let mut mask = DsMask::empty();
    for f in set_items(field(opts, "flags")?)? {
        mask = mask.with_flag(match tag(f)? {
            "HasCg" => DpseciOpt::HasCg,
            "HasOpr" => DpseciOpt::HasOpr,
            "OprShared" => DpseciOpt::OprShared,
            t => return Err(format!("unknown dpseci opt `{t}`")),
        });
    }
    for e in set_items(field(opts, "escapes")?)? {
        mask = mask.with_escape(DsEscape::new(num(field(e, "value")?)?));
    }
    let priorities = field(v, "priorities")?
        .as_array()
        .ok_or_else(|| format!("priorities not a list: {v}"))?
        .iter()
        .map(|p| u8::try_from(num(p)?).map_err(|e| e.to_string()))
        .collect::<Result<Vec<u8>, String>>()?;
    DpseciCfg::new(mask, num(field(v, "numQueues")?)? as usize, priorities)
        .map_err(|r| r.to_string())
}

/// The dpdmux `CreateCfg` (`dpdmux_lifecycle.qnt` `dpdmux_lifecycle` `type CreateCfg`) as the
/// Rust [`DpdmuxCfg`]; the model's `Method*` constructors map to [`Method`].
fn dpdmux_cfg(v: &Value) -> Result<DpdmuxCfg, String> {
    let method = match tag(field(v, "method")?)? {
        "MethodNone" => Method::None,
        "MethodMac" => Method::Mac,
        "MethodCVlan" => Method::CVlan,
        "MethodCVlanMac" => Method::CVlanMac,
        "MethodCustom" => Method::Custom,
        t => return Err(format!("unknown dpdmux method `{t}`")),
    };
    let narrow = |f: &str| -> Result<u16, String> {
        u16::try_from(num(field(v, f)?)?).map_err(|e| e.to_string())
    };
    Ok(DpdmuxCfg {
        method,
        num_ifs: num(field(v, "numIfs")?)?,
        default_if: num(field(v, "defaultIf")?)?,
        max_dmat_entries: narrow("maxDmatEntries")?,
        max_mc_groups: narrow("maxMcGroups")?,
        sends_custom_key_size: flag(field(v, "sendsCustomKeySize")?)?,
    })
}

fn attributes(v: &Value) -> Result<Attributes, String> {
    let p = &v["value"];
    match tag(v)? {
        "Unsized" => Ok(Attributes::Unsized),
        "DpniAttrs" => Ok(Attributes::Dpni {
            cfg: dpni_cfg(field(p, "cfg")?)?,
        }),
        "DpseciAttrs" => Ok(Attributes::Dpseci {
            cfg: dpseci_cfg(field(p, "cfg")?)?,
        }),
        "DpswAttrs" => Ok(Attributes::Dpsw {
            num_ifs: num(field(p, "numIfs")?)?,
            max_fdbs: num(field(p, "maxFdbs")?)?,
            max_fdb_entries: num(field(p, "maxFdbEntries")?)?,
            per_fdb_flooding: flag(field(p, "perFdbFlooding")?)?,
            per_fdb_broadcast: flag(field(p, "perFdbBroadcast")?)?,
            ctrl_if: flag(field(p, "ctrlIf")?)?,
        }),
        "DpdmuxAttrs" => Ok(Attributes::Dpdmux {
            cfg: dpdmux_cfg(field(p, "cfg")?)?,
        }),
        "DprcAttrs" => Ok(Attributes::Dprc {
            options: set_items(field(p, "options")?)?
                .iter()
                .map(perm)
                .collect::<Result<_, _>>()?,
        }),
        t => Err(format!("unknown attributes `{t}`")),
    }
}

fn prov_key(v: &Value) -> Result<ProvenanceKey, String> {
    Ok(ProvenanceKey::new(
        text(field(v, "tenant")?)?,
        text(field(v, "rule")?)?,
        text(field(v, "construct")?)?,
    ))
}

fn end(v: &Value) -> Result<AttachPoint, String> {
    match tag(v)? {
        "ObjectAttach" => Ok(AttachPoint::object(
            key(field(&v["value"], "key")?)?,
            num(field(&v["value"], "port")?)?,
        )),
        "MacAttach" => Ok(AttachPoint::mac(DpmacId::new(num(&v["value"])?))),
        t => Err(format!("unknown end `{t}`")),
    }
}

fn mark(v: &Value) -> Result<Measurement, String> {
    match tag(v)? {
        "Measured" => Ok(Measurement::Measured),
        "Unmeasured" => Ok(Measurement::Unmeasured),
        t => Err(format!("unknown mark `{t}`")),
    }
}

fn opt_int(v: &Value) -> Result<Option<i64>, String> {
    match tag(v)? {
        "None" => Ok(None),
        "Some" => Ok(Some(int64(&v["value"])?)),
        t => Err(format!("unknown Option `{t}`")),
    }
}

fn prov_node(v: &Value) -> Result<ProvenanceNode, String> {
    Ok(ProvenanceNode {
        rule: text(field(v, "rule")?)?.into(),
        anchor: text(field(v, "anchor")?)?,
        mark: mark(field(v, "mark")?)?,
        request: int64(field(v, "request")?)?,
        extra: opt_int(field(v, "extra")?)?,
        value: int64(field(v, "value")?)?,
        inputs: set_items(field(v, "inputs")?)?
            .iter()
            .map(prov_key)
            .collect::<Result<_, _>>()?,
        constructs: set_items(field(v, "constructs")?)?
            .iter()
            .map(cname)
            .collect::<Result<_, _>>()?,
    })
}

fn plan_obj(v: &Value) -> Result<PlainObj, String> {
    Ok((
        key(field(v, "key")?)?,
        container(field(v, "container")?)?,
        attributes(field(v, "attributes")?)?,
        prov_key(field(v, "provenance")?)?,
    ))
}

fn edge(v: &Value) -> Result<PlainEdge, String> {
    Ok((
        end(field(v, "a")?)?,
        end(field(v, "b")?)?,
        prov_key(field(v, "provenance")?)?,
    ))
}

fn warning(v: &Value) -> Result<Warning, String> {
    let p = &v["value"];
    let t = tag(v)?;
    let w = match t {
        "UnknownCeiling" => Warning::UnknownCeiling {
            family: family(field(p, "family")?)?,
            needed: int64(field(p, "needed")?)?,
        },
        // `rates` is a model `Set[int]`; sorted matches the `BTreeSet`-derived
        // order the Rust compiler emits (the mapping-layer note). `UnknownRateClass`
        // below carries a `List[int]` instead, kept in declaration order.
        "UnmeasuredCombination" => Warning::UnmeasuredCombination {
            tenant: tname(field(p, "tenant")?)?,
            rates: ints_sorted(field(p, "rates")?)?,
        },
        t => return Err(format!("unknown warning `{t}`")),
    };
    // The decoder's tag vocabulary is `Warning::name()`'s (ADR-0014; lint R14):
    // a decoded value must answer to the tag that built it.
    debug_assert_eq!(w.name(), t);
    Ok(w)
}

fn plain_ok(v: &Value) -> Result<PlainOk, String> {
    let plan = field(v, "plan")?;
    let mut provenance = BTreeMap::new();
    for pair in map_items(field(plan, "provenance")?)? {
        provenance.insert(prov_key(&pair[0])?, prov_node(&pair[1])?);
    }
    Ok(PlainOk {
        objs: set_items(field(plan, "objs")?)?
            .iter()
            .map(plan_obj)
            .collect::<Result<_, _>>()?,
        edges: set_items(field(plan, "edges")?)?
            .iter()
            .map(edge)
            .collect::<Result<_, _>>()?,
        order: list_items(field(plan, "order")?)?
            .iter()
            .map(key)
            .collect::<Result<_, _>>()?,
        provenance,
        warnings: set_items(field(v, "warnings")?)?
            .iter()
            .map(warning)
            .collect::<Result<_, _>>()?,
    })
}

// ---- refusals (outcome, refused arm) ----

fn constructs_sorted(v: &Value) -> Result<Vec<ConstructName>, String> {
    // A model `Set[str]` payload; a BTreeSet gives the sorted order the Rust
    // compiler emits from its own `BTreeSet` (the mapping-layer note).
    let s: BTreeSet<ConstructName> = set_items(v)?.iter().map(cname).collect::<Result<_, _>>()?;
    Ok(s.into_iter().collect())
}

fn tenants_sorted(v: &Value) -> Result<Vec<TenantName>, String> {
    // A model `Set[str]` payload, sorted as the Rust compiler's `BTreeSet` emits it.
    let s: BTreeSet<TenantName> = set_items(v)?.iter().map(tname).collect::<Result<_, _>>()?;
    Ok(s.into_iter().collect())
}

fn ints_list(v: &Value) -> Result<Vec<i64>, String> {
    list_items(v)?.iter().map(int64).collect()
}

fn ints_sorted(v: &Value) -> Result<Vec<i64>, String> {
    // A model `Set[int]` payload; a BTreeSet gives the sorted order the Rust
    // compiler emits from its own `BTreeSet`.
    let s: BTreeSet<i64> = set_items(v)?.iter().map(int64).collect::<Result<_, _>>()?;
    Ok(s.into_iter().collect())
}

#[allow(clippy::too_many_lines)]
fn refusal(v: &Value) -> Result<Refusal, String> {
    let p = &v["value"];
    Ok(match tag(v)? {
        "TenantAbsent" => Refusal::TenantAbsent {
            referrer: referrer(field(p, "referrer")?)?,
            tenant: tname(field(p, "tenant")?)?,
        },
        "MemberUnresolved" => Refusal::MemberUnresolved {
            fabric: cname(field(p, "fabric")?)?,
            member: member(field(p, "member")?)?,
        },
        "SelfMember" => Refusal::SelfMember {
            fabric: cname(field(p, "fabric")?)?,
            member: member(field(p, "member")?)?,
        },
        "CoLocatedConstruct" => Refusal::CoLocatedConstruct {
            construct: cname(field(p, "construct")?)?,
            tenants: tenants_sorted(field(p, "tenants")?)?,
        },
        "Unanchored" => Refusal::Unanchored {
            port: cname(field(p, "port")?)?,
            dpmac: DpmacId::new(num(field(p, "dpmac")?)?),
        },
        // refuse.qnt DEVIATION: model `ReservedAnchor`/`ForeignAnchor` carry the
        // accepted ADR-0013 §5 spelling here (the one mapping-layer rename).
        "ReservedAnchor" => Refusal::Reserved {
            port: cname(field(p, "port")?)?,
            dpmac: DpmacId::new(num(field(p, "dpmac")?)?),
            why: text(field(p, "why")?)?,
        },
        "ForeignAnchor" => Refusal::Foreign {
            port: cname(field(p, "port")?)?,
            dpmac: DpmacId::new(num(field(p, "dpmac")?)?),
            owner: text(field(p, "owner")?)?,
        },
        "DoubleClaimed" => Refusal::DoubleClaimed {
            dpmac: DpmacId::new(num(field(p, "dpmac")?)?),
            constructs: constructs_sorted(field(p, "constructs")?)?,
        },
        "OverRate" => Refusal::OverRate {
            port: cname(field(p, "port")?)?,
            rate: int64(field(p, "rate")?)?,
            max_rate: int64(field(p, "maxRate")?)?,
        },
        "FabricNotKernelForwarded" => Refusal::FabricNotKernelForwarded {
            fabric: cname(field(p, "fabric")?)?,
            forwarded_by: tname(field(p, "forwardedBy")?)?,
        },
        "PortTenantMismatch" => Refusal::PortTenantMismatch {
            fabric: cname(field(p, "fabric")?)?,
            port: cname(field(p, "port")?)?,
            tenant: tname(field(p, "tenant")?)?,
        },
        "UnsupportedEdge" => Refusal::UnsupportedEdge {
            fabric: cname(field(p, "fabric")?)?,
            member: cname(field(p, "member")?)?,
        },
        "MacTableOverflow" => Refusal::MacTableOverflow {
            fabric: cname(field(p, "fabric")?)?,
            num_ifs: num(field(p, "numIfs")?)?,
            mac_table_size: {
                let n = int64(field(p, "macTableSize")?)?;
                u16::try_from(n).map_err(|_| format!("macTableSize {n} out of u16 range"))?
            },
            bound: num(field(p, "bound")?)?,
        },
        "FabricMemberOverflow" => Refusal::FabricMemberOverflow {
            fabric: cname(field(p, "fabric")?)?,
            num_ifs: num(field(p, "numIfs")?)?,
            bound: num(field(p, "bound")?)?,
        },
        "MacTableOnSoftwareFabric" => Refusal::MacTableOnSoftwareFabric {
            fabric: cname(field(p, "fabric")?)?,
        },
        "EmptyFabric" => Refusal::EmptyFabric {
            fabric: cname(field(p, "fabric")?)?,
        },
        "UnknownRateClass" => Refusal::UnknownRateClass {
            tenant: tname(field(p, "tenant")?)?,
            rates: ints_list(field(p, "rates")?)?,
        },
        "CoreBudgetExceeded" => Refusal::CoreBudgetExceeded {
            tenant: tname(field(p, "tenant")?)?,
            t: int64(field(p, "t")?)?,
            max_cores: int64(field(p, "maxCores")?)?,
        },
        "QueueEnvelopeExceeded" => Refusal::QueueEnvelopeExceeded {
            tenant: tname(field(p, "tenant")?)?,
            num_queues: int64(field(p, "numQueues")?)?,
            hi: int64(field(p, "hi")?)?,
        },
        "ExtraNotCompanion" => Refusal::ExtraNotCompanion {
            tenant: tname(field(p, "tenant")?)?,
            family: family(field(p, "family")?)?,
        },
        "ExtraNotPositive" => Refusal::ExtraNotPositive {
            tenant: tname(field(p, "tenant")?)?,
            family: family(field(p, "family")?)?,
            count: int64(field(p, "count")?)?,
        },
        "CryptoFlowsNotPositive" => Refusal::CryptoFlowsNotPositive {
            tenant: tname(field(p, "tenant")?)?,
            ordinal: num(field(p, "ordinal")?)?,
            flows: int64(field(p, "flows")?)?,
        },
        "CryptoFlowsOverDevice" => Refusal::CryptoFlowsOverDevice {
            tenant: tname(field(p, "tenant")?)?,
            ordinal: num(field(p, "ordinal")?)?,
            flows: int64(field(p, "flows")?)?,
            max_flows: int64(field(p, "maxFlows")?)?,
        },
        "Infeasible" => Refusal::Infeasible {
            family: family(field(p, "family")?)?,
            needed: int64(field(p, "needed")?)?,
            available: int64(field(p, "available")?)?,
        },
        "UnpricedDataplane" => Refusal::UnpricedDataplane {
            tenant: tname(field(p, "tenant")?)?,
            dataplane: dataplane(field(p, "dataplane")?)?,
        },
        // `PoolWithoutRestricted` / `RestrictedWithoutPool` are gone from the
        // compile vocabulary (vocabulary-v2 D1) — no intent trace carries them.
        "HolderNotPublic" => Refusal::HolderNotPublic {
            tenant: tname(field(p, "tenant")?)?,
            holder: tname(field(p, "holder")?)?,
        },
        "PoolChain" => Refusal::PoolChain {
            tenant: tname(field(p, "tenant")?)?,
            holder: tname(field(p, "holder")?)?,
        },
        "PoolDataplaneMismatch" => Refusal::PoolDataplaneMismatch {
            tenant: tname(field(p, "tenant")?)?,
            drawer: dataplane(field(p, "drawer")?)?,
            holder: dataplane(field(p, "holder")?)?,
        },
        // The three parity twins (vocabulary-v2 D4). `KernelDeclared` is nullary.
        "LinkSelfLoop" => Refusal::LinkSelfLoop {
            link: cname(field(p, "link")?)?,
        },
        "RenameDoubleClaim" => Refusal::RenameDoubleClaim {
            construct: cname(field(p, "construct")?)?,
            from: cname(field(p, "from")?)?,
        },
        "KernelDeclared" => Refusal::KernelDeclared,
        // The shared-uplink refusals (design D5 (dpdmux-typestate)).
        "SteeringTenantUnresolved" => Refusal::SteeringTenantUnresolved {
            shared_uplink: cname(field(p, "sharedUplink")?)?,
            tenant: tname(field(p, "tenant")?)?,
        },
        "UplinkUnresolved" => Refusal::UplinkUnresolved {
            shared_uplink: cname(field(p, "sharedUplink")?)?,
            port: cname(field(p, "port")?)?,
        },
        "ConsumerUnresolved" => Refusal::ConsumerUnresolved {
            shared_uplink: cname(field(p, "sharedUplink")?)?,
            tenant: tname(field(p, "tenant")?)?,
        },
        "EmptySharedUplink" => Refusal::EmptySharedUplink {
            shared_uplink: cname(field(p, "sharedUplink")?)?,
        },
        "DuplicateConsumer" => Refusal::DuplicateConsumer {
            shared_uplink: cname(field(p, "sharedUplink")?)?,
            tenant: tname(field(p, "tenant")?)?,
        },
        "ConsumerOverflow" => Refusal::ConsumerOverflow {
            shared_uplink: cname(field(p, "sharedUplink")?)?,
            num_ifs: num(field(p, "numIfs")?)?,
            bound: num(field(p, "bound")?)?,
        },
        "UplinkTenantMismatch" => Refusal::UplinkTenantMismatch {
            shared_uplink: cname(field(p, "sharedUplink")?)?,
            port: cname(field(p, "port")?)?,
            tenant: tname(field(p, "tenant")?)?,
            steered_by: tname(field(p, "steeredBy")?)?,
        },
        t => return Err(format!("unknown refusal `{t}`")),
    })
}

fn outcome(v: &Value) -> Result<Outcome, String> {
    match tag(v)? {
        "Ok" => Ok(Ok(plain_ok(&v["value"])?)),
        "Refused" => Ok(Err(set_items(&v["value"])?
            .iter()
            .map(refusal)
            .collect::<Result<_, _>>()?)),
        t => Err(format!("unknown Compiled `{t}`")),
    }
}

/// Parses a frozen intent trace into its [`ReplayCase`].
///
/// # Errors
///
/// Returns a description of the first structural mismatch — a trace not produced
/// by `models/intent/replay.qnt` (missing `intent`/`inv`/`outcome` vars, or a
/// tag/shape the mapping layer does not recognise), or a trace with more than one state.
pub fn parse_case(json: &str) -> Result<ReplayCase, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let states = field(&root, "states")?
        .as_array()
        .ok_or("trace has no states")?;
    let [state] = states.as_slice() else {
        return Err(format!(
            "trace has {} states, the intent model freezes one",
            states.len()
        ));
    };
    Ok(ReplayCase {
        intent: intent(field(state, "intent")?)?,
        inv: inventory(field(state, "inv")?)?,
        outcome: outcome(field(state, "outcome")?)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each of the two `Warning` decoder arms answers to the tag that built it —
    /// the tie `Warning::name()` makes (ADR-0014; lint R14). No frozen trace
    /// reaches a warning (synthesis PASS7 Q1), so this is the only exercise of
    /// these arms; it fails if an arm's tag drifts from `name()`. The JSON is the
    /// `{"tag", "value"}` shape the decoder reads, with `#bigint` ints and a
    /// `#set` of rates, mirroring the field helpers (`family`, `int64`, `tname`,
    /// `ints_sorted`).
    #[test]
    fn warning_decoder_answers_to_name() {
        let cases = [
            (
                "UnknownCeiling",
                r##"{"tag":"UnknownCeiling","value":{"family":{"tag":"Dpni"},"needed":{"#bigint":"3"}}}"##,
            ),
            (
                "UnmeasuredCombination",
                r##"{"tag":"UnmeasuredCombination","value":{"tenant":"router","rates":{"#set":[{"#bigint":"10000"},{"#bigint":"25000"}]}}}"##,
            ),
        ];
        for (tag, json) in cases {
            let v: Value = serde_json::from_str(json).expect("valid ITF json");
            let w = warning(&v).expect("decodes");
            assert_eq!(w.name(), tag);
        }
    }
}
