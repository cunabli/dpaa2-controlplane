//! The shared MBT adapter: model action ↔ wire primitive ↔ read-back
//! observation (design D6; ADR-0002 §4).
//!
//! One mapping binds the three faces for every action of the core machine
//! (`models/core/machine.qnt`):
//!
//! - [`actuation`] — the wire primitive or sysfs write that makes the board
//!   take the step, or [`Actuation::Await`] for transitions the board takes by
//!   itself (kernel probes, pool draws, consumer enables, PHY link changes).
//!   The batch-script generator keeps its own restool rendering
//!   ([`crate::board::generate`]; mc-portal-backend design D16).
//! - [`readback`] + [`expect`] — the probes whose parsed output is the
//!   *observation* of the resulting state, and the model's expectation
//!   for exactly those probes.
//! - [`judge`] — conformance is decided on the read-back alone; the
//!   driving step's typed outcome is carried as auxiliary evidence and
//!   never contributes to the verdict. That is the law DPNI-I6 and
//!   DPMAC-I8 made explicit: restool exits 0 on dead options and partial
//!   failures, so exit status is not an observation.
//!
//! Action vocabulary comes from ITF traces frozen with `quint run --mbt`
//! ([`parse_mbt_trace`]): `mbt::actionTaken` names the machine's nondet
//! wrapper and `mbt::nondetPicks` carries the chosen parameters. Directed
//! (`...At`) runs carry no picks and are not generator input.
//!
//! Model object ids are model-assigned; the board assigns its own at
//! create time. [`Binding`] carries the model→board name map: boot-born
//! objects keep their literal names (their model number reuses the object
//! number), runtime creates are bound from the created object a step reports.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::LazyLock;

use dpaa2_api::contract::{CreateShape, Primitive, RestoolCreateFlags};
use dpaa2_api::core::model::{DpniId, DprcId, Endpoint, MacAddr, ObjectRef};
use dpaa2_api::families::{dpci, dpdcei, dpdmai};
use dpaa2_hal::{DpaiopCreate, McStatus};
use dpaa2_mc::ProbeAct;
use serde_json::Value;

/// The 16 MC object families (object-model.md §3).
///
/// The domain type is [`dpaa2_api::core::family::Family`], not a sibling copy: one Rust
/// transcription of `models/core/types.qnt`, tied to the model by `intent_lint`
/// R14 (ADR-0014; `models/intent/types.qnt` `Family`). This adapter keeps only the ITF/serde plumbing
/// that stays local because `dpaa2-api` carries no serde (design D10; restool-baseline): the
/// variant-name serde (`family_serde`), the ITF-tag and restool-name parsers
/// (`family_from_tag`, `family_from_str`).
pub use dpaa2_api::core::family::Family;

/// The family whose `variant_name` is `tag` — the ITF constructor tag
/// (`"Dpni"`, `"Dprc"`, …), the same token the batch plan serialises.
fn family_from_variant(tag: &str) -> Option<Family> {
    crate::itf::family_of_tag(tag)
}

/// Parses the ITF constructor tag (`"Dpni"`, `"Dprc"`, …).
fn family_from_tag(tag: &str) -> Result<Family, String> {
    family_from_variant(tag).ok_or_else(|| format!("unknown family tag `{tag}`"))
}

/// Parses the restool type name (`dpni`, `dprc`, …), the inverse of
/// [`Family::as_str`]. Shared by [`ObjRef`]'s parsing and the `--create-args`
/// flag parser ([`CreateArgs::parse_flag`]). Local because it inverts the
/// restool projection, an adapter concern the domain type does not carry.
fn family_from_str(s: &str) -> Result<Family, String> {
    dpaa2_api::core::family::ALL_FAMILIES
        .into_iter()
        .find(|f| f.as_str() == s)
        .ok_or_else(|| format!("unknown family `{s}`"))
}

/// serde for the foreign [`Family`] via its [`Family::variant_name`] string
/// (`"Dprc"`) — the form the batch plan/snapshot files already carry. Lives here
/// rather than on the type: `dpaa2-api` stays serde-free (design D10; restool-baseline), and
/// `Serialize`/`Deserialize` for a foreign type is an orphan-rule violation, so
/// the field opts in with `#[serde(with = "family_serde")]` and [`CreateArgs`]
/// maps its keys through [`family_from_variant`].
mod family_serde {
    use super::{Family, family_from_variant};
    use serde::{Deserialize, Deserializer, Serializer};

    // serde's `with` contract fixes the `&Family` receiver; it cannot take the
    // Copy value by value.
    #[allow(clippy::trivially_copy_pass_by_ref)]
    pub(super) fn serialize<S: Serializer>(f: &Family, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(f.variant_name())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Family, D::Error> {
        let tag = String::deserialize(d)?;
        family_from_variant(&tag)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown family `{tag}`")))
    }
}

/// A model-space object id (`ObjId` in `core/types.qnt`): the restool id
/// space, distinct from MC hardware ids (law §6.4).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct ObjRef {
    /// The object family.
    #[serde(with = "family_serde")]
    pub fam: Family,
    /// The model-assigned object number.
    pub num: u32,
}

impl fmt::Display for ObjRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.fam.as_str(), self.num)
    }
}

impl std::str::FromStr for ObjRef {
    type Err = String;

    /// Parses `dpni.100`-style references (the inverse of `Display`).
    fn from_str(s: &str) -> Result<Self, String> {
        let (kind, num) = s
            .split_once('.')
            .ok_or_else(|| format!("not an object ref: `{s}`"))?;
        Ok(Self {
            fam: family_from_str(kind)?,
            num: num.parse().map_err(|e| format!("bad object number: {e}"))?,
        })
    }
}

/// A model-space connect endpoint (`type.id.port`, object-model.md §2).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct EndpointRef {
    /// The endpoint's object.
    pub obj: ObjRef,
    /// The endpoint port; 0 for single-port objects.
    pub port: u32,
}

impl fmt::Display for EndpointRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.port == 0 {
            write!(f, "{}", self.obj)
        } else {
            write!(f, "{}.{}", self.obj, self.port)
        }
    }
}

/// Driver binding, mirroring the model's tri-state (`BindState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindView {
    /// No driver holds the object.
    Unbound,
    /// A kernel driver is bound.
    Kernel,
    /// VFIO holds the object.
    Vfio,
}

/// The adapter-relevant slice of one model object's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjView {
    /// Containing DPRC; `None` only for `mc.global`.
    pub parent: Option<ObjRef>,
    /// Plugged state (`assign --plugged`).
    pub plugged: bool,
    /// Linux-bus visibility (distinct from MC existence, §6.3).
    pub bus_visible: bool,
    /// Driver binding.
    pub bind: BindView,
    /// PHY/consumer link state (distinct from the connection edge).
    pub link_up: bool,
}

/// The generic full-state projection of one ITF state: every object and
/// every connection edge, in model-space ids. (The reconciler-specific
/// projection of phase 3 lives in [`crate::itf`].)
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MachineView {
    /// All objects present in the MC, by model id.
    pub objs: BTreeMap<ObjRef, ObjView>,
    /// Connection edges, each stored with its endpoints in sorted order.
    pub edges: BTreeSet<(EndpointRef, EndpointRef)>,
}

impl MachineView {
    /// The peer endpoint connected to any port of `o`, if one exists.
    #[must_use]
    pub fn peer_of(&self, o: ObjRef) -> Option<EndpointRef> {
        self.edges.iter().find_map(|(a, b)| {
            if a.obj == o {
                Some(*b)
            } else if b.obj == o {
                Some(*a)
            } else {
                None
            }
        })
    }
}

/// The object present in `post` but not in `pre` — the id a create step
/// assigned in the model.
#[must_use]
pub fn created_object(pre: &MachineView, post: &MachineView) -> Option<ObjRef> {
    post.objs
        .keys()
        .find(|o| !pre.objs.contains_key(o))
        .copied()
}

/// One core-machine action with its parameters, as taken in a trace.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum ModelAction {
    CreateContainer { parent: ObjRef },
    CreateObject { fam: Family, container: ObjRef },
    PreplugMutate { obj: ObjRef },
    AssignChild { obj: ObjRef, dst: ObjRef },
    Plug { obj: ObjRef },
    Unplug { obj: ObjRef },
    KernelBind { obj: ObjRef },
    VfioBind { obj: ObjRef },
    Unbind { obj: ObjRef },
    ConnectEdge { a: EndpointRef, b: EndpointRef },
    DisconnectEdge { e: EndpointRef },
    Rescan { container: ObjRef },
    ChildIrqRefresh { container: ObjRef },
    Allocate { consumer: ObjRef, pool: ObjRef },
    Free { pool: ObjRef },
    Enable { obj: ObjRef },
    Disable { obj: ObjRef },
    SetLocked { container: ObjRef, locked: bool },
    LinkChange { obj: ObjRef },
    Destroy { obj: ObjRef },
    // The in-DPC recreate of boot dpmac `num` under its own id (V-FLIP-DPMAC-1 probe rev1).
    RecreateBootDpmac { num: u32 },
}

impl ModelAction {
    /// Every object the action references through its parameters — the
    /// surface the safety envelope screens at generation time
    /// ([`crate::board::safety::check_trace`]). Objects the action *creates*
    /// have no id yet and are covered by the execution-side scan once
    /// the board names them.
    #[must_use]
    pub fn refs(&self) -> Vec<ObjRef> {
        match self {
            Self::CreateContainer { parent } => vec![*parent],
            Self::CreateObject { container, .. }
            | Self::Rescan { container }
            | Self::ChildIrqRefresh { container }
            | Self::SetLocked { container, .. } => vec![*container],
            Self::PreplugMutate { obj }
            | Self::Plug { obj }
            | Self::Unplug { obj }
            | Self::KernelBind { obj }
            | Self::VfioBind { obj }
            | Self::Unbind { obj }
            | Self::Enable { obj }
            | Self::Disable { obj }
            | Self::LinkChange { obj }
            | Self::Destroy { obj } => vec![*obj],
            Self::AssignChild { obj, dst } => vec![*obj, *dst],
            Self::ConnectEdge { a, b } => vec![a.obj, b.obj],
            Self::DisconnectEdge { e } => vec![e.obj],
            Self::Allocate { consumer, pool } => vec![*consumer, *pool],
            Self::Free { pool } => vec![*pool],
            Self::RecreateBootDpmac { num } => vec![ObjRef {
                fam: Family::Dpmac,
                num: *num,
            }],
        }
    }
}

/// One step of an MBT trace: the action taken and the state it produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MbtStep {
    /// The action the simulator took.
    pub action: ModelAction,
    /// The machine state after the action.
    pub post: MachineView,
}

/// A parsed `quint run --mbt` trace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MbtTrace {
    /// The initial state (before any action).
    pub init: MachineView,
    /// The actions taken and their post-states, in order.
    pub steps: Vec<MbtStep>,
}

// --- ITF parsing -----------------------------------------------------

/// The `#bigint`-encoded integer of an ITF value.
fn num(v: &Value) -> Result<u32, String> {
    v["#bigint"]
        .as_str()
        .ok_or_else(|| format!("not a #bigint: {v}"))?
        .parse()
        .map_err(|e| format!("bad integer: {e}"))
}

/// The constructor tag of an ITF sum-type value.
fn tag(v: &Value) -> Result<&str, String> {
    v["tag"]
        .as_str()
        .ok_or_else(|| format!("not a variant: {v}"))
}

fn obj_ref(v: &Value) -> Result<ObjRef, String> {
    Ok(ObjRef {
        fam: family_from_tag(tag(&v["fam"])?)?,
        num: num(&v["num"])?,
    })
}

fn endpoint_ref(v: &Value) -> Result<EndpointRef, String> {
    Ok(EndpointRef {
        obj: obj_ref(&v["obj"])?,
        port: num(&v["port"])?,
    })
}

/// The payload of a taken nondet pick, or an error naming the missing one.
fn pick<'a>(picks: &'a Value, name: &str) -> Result<&'a Value, String> {
    let v = &picks[name];
    match v["tag"].as_str() {
        Some("Some") => Ok(&v["value"]),
        Some("None") => Err(format!("nondet pick `{name}` was not taken")),
        _ => Err(format!("no nondet pick `{name}` in trace")),
    }
}

/// Parses `mbt::actionTaken` + `mbt::nondetPicks` into a [`ModelAction`].
/// Pick names are the machine's nondet binder names (`machine.qnt`).
fn action(taken: &str, picks: &Value) -> Result<ModelAction, String> {
    let obj = |name: &str| obj_ref(pick(picks, name)?);
    let ep = |name: &str| endpoint_ref(pick(picks, name)?);
    Ok(match taken {
        "createContainer" => ModelAction::CreateContainer {
            parent: obj("parent")?,
        },
        "createObject" => ModelAction::CreateObject {
            fam: family_from_tag(tag(pick(picks, "fam")?)?)?,
            container: obj("c")?,
        },
        "preplugMutate" => ModelAction::PreplugMutate { obj: obj("o")? },
        "assignChild" => ModelAction::AssignChild {
            obj: obj("o")?,
            dst: obj("dst")?,
        },
        "plug" => ModelAction::Plug { obj: obj("o")? },
        "unplug" => ModelAction::Unplug { obj: obj("o")? },
        "kernelBind" => ModelAction::KernelBind { obj: obj("o")? },
        "vfioBind" => ModelAction::VfioBind { obj: obj("o")? },
        "unbind" => ModelAction::Unbind { obj: obj("o")? },
        "connectEdge" => ModelAction::ConnectEdge {
            a: ep("a")?,
            b: ep("b")?,
        },
        "disconnectEdge" => ModelAction::DisconnectEdge { e: ep("e")? },
        "rescan" => ModelAction::Rescan {
            container: obj("c")?,
        },
        "childIrqRefresh" => ModelAction::ChildIrqRefresh {
            container: obj("c")?,
        },
        "allocate" => ModelAction::Allocate {
            consumer: obj("consumer")?,
            pool: obj("p")?,
        },
        "free" => ModelAction::Free { pool: obj("p")? },
        "enable" => ModelAction::Enable { obj: obj("o")? },
        "disable" => ModelAction::Disable { obj: obj("o")? },
        "setLocked" => ModelAction::SetLocked {
            container: obj("c")?,
            locked: pick(picks, "v")?
                .as_bool()
                .ok_or("setLocked pick `v` is not a bool")?,
        },
        "linkChange" => ModelAction::LinkChange { obj: obj("o")? },
        "destroy" => ModelAction::Destroy { obj: obj("o")? },
        // By its own name, never as createObject (ruling R-7.2-2, bead lah.26.5).
        "recreateBootDpmac" => ModelAction::RecreateBootDpmac {
            num: num(pick(picks, "n")?)?,
        },
        other => {
            return Err(format!(
                "unknown action `{other}` (mbt traces come from `quint run --mbt`)"
            ));
        }
    })
}

/// Reduces one ITF-encoded `CoreState` to a [`MachineView`].
fn view(s: &Value) -> Result<MachineView, String> {
    let mut out = MachineView::default();
    for entry in s["objs"]["#map"].as_array().ok_or("objs is not a map")? {
        let id = obj_ref(&entry[0])?;
        let st = &entry[1];
        let parent = match tag(&st["parent"])? {
            "Some" => Some(obj_ref(&st["parent"]["value"])?),
            _ => None,
        };
        let bind = match tag(&st["bind"])? {
            "BoundKernel" => BindView::Kernel,
            "BoundVfio" => BindView::Vfio,
            _ => BindView::Unbound,
        };
        out.objs.insert(
            id,
            ObjView {
                parent,
                plugged: st["plugged"].as_bool().ok_or("plugged not a bool")?,
                bus_visible: st["busVisible"].as_bool().ok_or("busVisible not a bool")?,
                bind,
                link_up: st["linkUp"].as_bool().ok_or("linkUp not a bool")?,
            },
        );
    }
    for conn in s["conns"]["#set"].as_array().ok_or("conns is not a set")? {
        let p = conn["#tup"].as_array().ok_or("conn is not a pair")?;
        let (a, b) = (endpoint_ref(&p[0])?, endpoint_ref(&p[1])?);
        out.edges.insert(if a <= b { (a, b) } else { (b, a) });
    }
    Ok(out)
}

/// Parses a `quint run --mbt` ITF trace into its action/state sequence.
///
/// # Errors
///
/// Returns a description of the first structural mismatch — a trace not
/// produced with `--mbt` over the core machine (directed `...At` runs
/// carry no nondet picks and are rejected by name).
pub fn parse_mbt_trace(json: &str) -> Result<MbtTrace, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    // The CoreState variable is the sole non-`mbt::` var — except that a
    // trace frozen after the ioctl-policy change also carries the machine's
    // `lastVerbs` var, which this parser ignores (the `lastverbs_trace` test
    // reads it directly). Exclude it so `s` is picked, not `lastVerbs`.
    let state_var = root["vars"]
        .as_array()
        .ok_or("trace has no vars")?
        .iter()
        .filter_map(Value::as_str)
        .find(|v| !v.starts_with("mbt::") && !v.ends_with("lastVerbs"))
        .ok_or("trace has no machine state variable")?
        .to_owned();
    let states = root["states"].as_array().ok_or("trace has no states")?;
    let mut it = states.iter();
    let init = view(&it.next().ok_or("trace is empty")?[&state_var])?;
    let steps = it
        .map(|s| {
            Ok(MbtStep {
                action: action(
                    s["mbt::actionTaken"]
                        .as_str()
                        .ok_or("state has no mbt::actionTaken")?,
                    &s["mbt::nondetPicks"],
                )?,
                post: view(&s[&state_var])?,
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(MbtTrace { init, steps })
}

// --- model → board name binding --------------------------------------

/// The model→board object-name map.
///
/// Boot-born objects (the DPC/DPL population present in the init state)
/// keep their literal names: their model number reuses the real object
/// number. Runtime creates are bound from the create command's output as
/// the suite executes.
#[derive(Debug, Clone, Default)]
pub struct Binding {
    names: BTreeMap<ObjRef, String>,
}

impl Binding {
    /// Seeds the binding with every object of the initial state.
    #[must_use]
    pub fn seed(init: &MachineView) -> Self {
        Self {
            names: init.objs.keys().map(|o| (*o, o.to_string())).collect(),
        }
    }

    /// Binds a model id to the object a create names (`dpni.5`, bare or
    /// as `--script` output), validating the family prefix.
    ///
    /// # Errors
    ///
    /// Fails when the output carries no object reference or one of the
    /// wrong family.
    pub fn bind_created(&mut self, model: ObjRef, create_stdout: &str) -> Result<String, String> {
        let name = dpaa2_mc::parse::parse_object_ref(create_stdout)
            .ok_or_else(|| format!("no object id in `{}`", create_stdout.trim()))?;
        if !name.starts_with(&format!("{}.", model.fam.as_str())) {
            return Err(format!("created `{name}` does not match model {model}"));
        }
        self.names.insert(model, name.to_owned());
        Ok(name.to_owned())
    }

    /// Binds a model id to an arbitrary name without validation — the
    /// batch generator uses this to render commands over shell variables
    /// (`${OBJ_dpni_100}`) whose real names only exist at run time.
    pub fn bind_symbolic(&mut self, model: ObjRef, name: impl Into<String>) {
        self.names.insert(model, name.into());
    }

    /// The board name bound to a model id.
    ///
    /// # Errors
    ///
    /// Fails when the id was never seeded or bound — a trace referencing
    /// an object before its create step, or a stale binding.
    pub fn name(&self, o: ObjRef) -> Result<&str, String> {
        self.names
            .get(&o)
            .map(String::as_str)
            .ok_or_else(|| format!("model object {o} has no board binding"))
    }

    /// The board object bound to a model id, typed.
    ///
    /// # Errors
    ///
    /// Fails when the id has no binding or the bound name is not a board
    /// object reference.
    pub fn object(&self, o: ObjRef) -> Result<ObjectRef, String> {
        let bound: ObjRef = self.name(o)?.parse()?;
        Ok(ObjectRef::new(bound.fam, bound.num))
    }

    /// The board container bound to a model container id.
    ///
    /// # Errors
    ///
    /// Fails as [`Self::object`] does, or when the object is no container.
    pub fn container(&self, o: ObjRef) -> Result<DprcId, String> {
        let obj = self.object(o)?;
        if obj.family() != Family::Dprc {
            return Err(format!("{o} is bound to {obj}, not a container"));
        }
        Ok(DprcId::new(obj.ordinal()))
    }

    /// The board endpoint bound to a model endpoint; port 0 names the bare
    /// object, as [`Self::endpoint`] renders it.
    ///
    /// # Errors
    ///
    /// Fails as [`Self::object`] does.
    pub fn wire_endpoint(&self, e: EndpointRef) -> Result<Endpoint, String> {
        Ok(Endpoint::new(
            self.object(e.obj)?,
            (e.port != 0).then_some(e.port),
        ))
    }

    /// Renders an endpoint in restool syntax (`dpni.5`, `dpsw.0.1` —
    /// port 0 is implied by the bare object reference).
    ///
    /// # Errors
    ///
    /// Fails when the endpoint's object has no binding.
    pub fn endpoint(&self, e: EndpointRef) -> Result<String, String> {
        let name = self.name(e.obj)?;
        Ok(if e.port == 0 {
            name.to_owned()
        } else {
            format!("{name}.{}", e.port)
        })
    }
}

// --- actuation side --------------------------------------------------

/// Locally-administered scratch MAC for the pre-plug mutation probe —
/// deliberately not any device's real address.
pub const SCRATCH_MAC: MacAddr = MacAddr::new([0x02, 0, 0, 0, 0, 0x01]);

/// The Linux root container, present in every board trace's boot state.
pub const ROOT_DPRC: ObjRef = ObjRef {
    fam: Family::Dprc,
    num: 1,
};

/// [`ROOT_DPRC`] as the backends are opened at it.
pub const ROOT_CONTAINER: DprcId = DprcId::new(ROOT_DPRC.num);

/// Await reasons for the transitions the board takes by itself, shared by
/// the online actuation and the batch renderer so both say the same thing.
pub(crate) const AWAIT_NO_PREPLUG: &str =
    "no restool-expressible pre-plug mutation for this family";
pub(crate) const AWAIT_KERNEL_PROBE: &str =
    "the kernel probes plugged bus-visible objects on its own; observe the driver link";
pub(crate) const AWAIT_CHILD_IRQ: &str =
    "child containers refresh via their own IRQ path (dprc.md unknown 12)";
pub(crate) const AWAIT_POOL_DRAW: &str =
    "pool draws are kernel-internal (§3 census); not drivable from userspace";
pub(crate) const AWAIT_CONSUMER_ENABLE: &str =
    "enable is always consumer-side; restool enables nothing (§5 step 7)";
pub(crate) const AWAIT_LINK: &str =
    "PHY reality; link-signaling scenarios observe it, nothing drives it";

/// Per-family overrides of the `restool <fam> create` arguments a suite
/// renders, replacing the default table
/// ([`dpaa2_mc::wire::default_create_flags`]) for those families. Empty (the
/// [`Default`]) means the table applies unchanged — every suite committed so
/// far was generated this way, so a default `CreateArgs` reproduces them byte
/// for byte. A suite states the arguments it renders (e.g. a dpio on
/// `DPIO_NO_CHANNEL`) so the plan records them; the create arguments never
/// enter the model, because channel mode is not a lifecycle attribute.
///
/// Keyed by [`Family`] directly rather than its `as_str()` string: the family
/// already derives `Ord` (a `BTreeMap` key), and its [`Family::variant_name`]
/// renders the map key as the `"Dpio"` form the plan already uses for `created`,
/// so keying by the value stays the smaller of the two. serde is hand-written
/// (via `family_serde`) because the foreign [`Family`] carries none of its own
/// (design D10; restool-baseline); a transparent map with the key mapped through
/// `family_from_variant` reproduces the committed on-disk form byte for byte.
///
/// The second field is the drive-time opt-in set: those tier-C families' driven creates
/// carry their CUE create shape (tier-c-families design D8, D15). It never serializes, so
/// batch plans and the committed suites stay unshaped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreateArgs(BTreeMap<Family, Vec<String>>, BTreeSet<Family>);

impl serde::Serialize for CreateArgs {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let by_name: BTreeMap<&str, &Vec<String>> =
            self.0.iter().map(|(f, v)| (f.variant_name(), v)).collect();
        by_name.serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for CreateArgs {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let by_name: BTreeMap<String, Vec<String>> = BTreeMap::deserialize(d)?;
        by_name
            .into_iter()
            .map(|(tag, v)| {
                family_from_variant(&tag)
                    .map(|f| (f, v))
                    .ok_or_else(|| serde::de::Error::custom(format!("unknown family `{tag}`")))
            })
            .collect()
    }
}

impl CreateArgs {
    /// Whether no family carries an override, so the default table
    /// applies to every family.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The create arguments a suite renders for `fam`: its stated
    /// override if one exists, else the default table.
    #[must_use]
    pub fn args_for(&self, fam: Family) -> Vec<String> {
        self.0.get(&fam).cloned().unwrap_or_else(|| {
            dpaa2_mc::wire::default_create_flags(fam)
                .iter()
                .map(|s| (*s).to_owned())
                .collect()
        })
    }

    /// The suite's stated override for `fam`, verbatim, or `None` when the
    /// backend's own defaults apply (mc-portal-backend design D16).
    #[must_use]
    pub fn override_for(&self, fam: Family) -> Option<RestoolCreateFlags> {
        self.0.get(&fam).cloned().map(RestoolCreateFlags::new)
    }

    /// Opts one `--shaped-create` family, by restool name, into its CUE create shape.
    ///
    /// # Errors
    ///
    /// Fails on an unknown family or one with no create shape.
    pub fn shape(&mut self, fam: &str) -> Result<(), String> {
        self.1.insert(Self::shaped_family(fam)?);
        Ok(())
    }

    /// Parses a family by restool name, refusing one with no CUE create shape; the
    /// `--shaped-create` and `--recreate-probe` flags share it.
    ///
    /// # Errors
    ///
    /// Fails on an unknown family or one with no create shape.
    pub fn shaped_family(fam: &str) -> Result<Family, String> {
        let fam = family_from_str(fam.trim())?;
        if tier_c_shape(fam)?.is_none() {
            return Err(format!("no CUE create shape for {}", fam.as_str()));
        }
        Ok(fam)
    }

    /// Parses one `--create-args` value, `<fam>=<args>`, into the family
    /// and the whitespace-separated arguments it overrides the default
    /// table with (`dpio=--channel-mode=DPIO_NO_CHANNEL --num-priorities=8`).
    ///
    /// # Errors
    ///
    /// Fails on a value with no `=`, an unknown family, or empty
    /// arguments.
    pub fn parse_flag(s: &str) -> Result<(Family, Vec<String>), String> {
        let (fam, args) = s
            .split_once('=')
            .ok_or_else(|| format!("create-args `{s}` is not <fam>=<args>"))?;
        let fam: Family = family_from_str(fam.trim())?;
        let args: Vec<String> = args.split_whitespace().map(str::to_owned).collect();
        if args.is_empty() {
            return Err(format!(
                "create-args for {} names no arguments",
                fam.as_str()
            ));
        }
        Ok((fam, args))
    }
}

impl FromIterator<(Family, Vec<String>)> for CreateArgs {
    fn from_iter<I: IntoIterator<Item = (Family, Vec<String>)>>(it: I) -> Self {
        Self(it.into_iter().collect(), BTreeSet::new())
    }
}

/// The containing DPRC of `o` in `view`.
pub(crate) fn parent_of(view: &MachineView, o: ObjRef) -> Result<ObjRef, String> {
    view.objs
        .get(&o)
        .ok_or_else(|| format!("{o} not in state"))?
        .parent
        .ok_or_else(|| format!("{o} has no parent container"))
}

pub(crate) fn dev_path(obj: &str, tail: &str) -> String {
    format!("/sys/bus/fsl-mc/devices/{obj}/{tail}")
}

pub(crate) fn argv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| (*s).to_owned()).collect()
}

/// One sysfs write of the kernel-side leg: binding was never an MC command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SysfsWrite {
    /// Absolute sysfs path.
    pub path: String,
    /// Value to write.
    pub value: String,
}

/// The sysfs writes that hand `dev` to vfio-fsl-mc.
pub(crate) fn vfio_bind_writes(dev: &str) -> Vec<SysfsWrite> {
    vec![
        SysfsWrite {
            path: dev_path(dev, "driver_override"),
            value: "vfio-fsl-mc".to_owned(),
        },
        SysfsWrite {
            path: "/sys/bus/fsl-mc/drivers/vfio-fsl-mc/bind".to_owned(),
            value: dev.to_owned(),
        },
    ]
}

/// The sysfs write that releases `dev` from whatever driver holds it.
pub(crate) fn unbind_writes(dev: &str) -> Vec<SysfsWrite> {
    vec![SysfsWrite {
        path: dev_path(dev, "driver/unbind"),
        value: dev.to_owned(),
    }]
}

/// The direction of a one-hop move. The restool/MC primitive moves along one
/// tree edge (ADR-0007): assign pushes down into a direct child, unassign pulls
/// back up to the container's parent.
pub(crate) enum Hop {
    /// From `parent` down into its direct child (the move's destination).
    Down {
        /// The current holder.
        parent: ObjRef,
    },
    /// From `child` up into its parent (the move's destination).
    Up {
        /// The current holder.
        child: ObjRef,
    },
}

/// The hop `obj -> dst` takes, read off the pre-state tree.
///
/// # Errors
///
/// Fails when the move is not a single tree edge — the board refuses the
/// equivalent command outright (V-DPRC-1).
pub(crate) fn hop(pre: &MachineView, obj: ObjRef, dst: ObjRef) -> Result<Hop, String> {
    let parent = parent_of(pre, obj)?;
    if parent_of(pre, dst).is_ok_and(|p| p == parent) {
        Ok(Hop::Down { parent })
    } else if parent_of(pre, parent)? == dst {
        Ok(Hop::Up { child: parent })
    } else {
        Err(format!(
            "assignChild {obj} -> {dst} is not a single hop from {parent}"
        ))
    }
}

/// The lx2160a IR export; its `create_operands` pin the tier-C create operands.
const SILICON_JSON: &str = include_str!("../../../../data/dpaa2/lx2160a/gen/lx2160a.json");

/// The CUE-pinned dpci, dpdcei, and dpdmai create shapes, parsed once through the typed
/// constructors so an out-of-domain value refuses (tier-c-families design D8, D15).
static CREATE_SHAPES: LazyLock<Result<[CreateShape; 3], String>> = LazyLock::new(|| {
    let ir: Value = serde_json::from_str(SILICON_JSON).map_err(|e| e.to_string())?;
    let ops = &ir["create_operands"];
    let byte = |ptr: &str| {
        ops.pointer(ptr)
            .and_then(Value::as_u64)
            .and_then(|v| u8::try_from(v).ok())
            .ok_or_else(|| format!("create_operands{ptr} is not a byte"))
    };
    let typed = |e: dpaa2_api::core::error::Error| e.to_string();
    let engine = match ops.pointer("/dpdcei/engine").and_then(Value::as_str) {
        Some("compression") => dpdcei::Engine::Compression,
        Some("decompression") => dpdcei::Engine::Decompression,
        other => {
            return Err(format!(
                "create_operands/dpdcei/engine {other:?} is no engine"
            ));
        }
    };
    Ok([
        CreateShape::Dpci(dpci::Priorities::new(byte("/dpci/num_of_priorities")?).map_err(typed)?),
        CreateShape::Dpdcei(dpdcei::DpdceiCfg {
            engine,
            priority: dpdcei::Priority::new(byte("/dpdcei/priority")?).map_err(typed)?,
        }),
        CreateShape::Dpdmai(dpdmai::DpdmaiCfg {
            priorities: [
                dpdmai::Priority::new(byte("/dpdmai/priorities/0")?).map_err(typed)?,
                dpdmai::Priority::new(byte("/dpdmai/priorities/1")?).map_err(typed)?,
            ],
            num_queues: dpdmai::NumQueues::new(byte("/dpdmai/num_queues")?).map_err(typed)?,
        }),
    ])
});

/// The CUE create shape of a tier-C family's create, which the portal carries shaped only;
/// `None` for every other family.
pub(crate) fn tier_c_shape(fam: Family) -> Result<Option<CreateShape>, String> {
    Ok(match fam {
        Family::Dprtc => Some(CreateShape::Dprtc),
        Family::Dpdbg => Some(CreateShape::Dpdbg),
        Family::Dpci | Family::Dpdcei | Family::Dpdmai => {
            let shapes = CREATE_SHAPES.as_ref().map_err(Clone::clone)?;
            shapes.iter().find(|s| s.family() == fam).cloned()
        }
        _ => None,
    })
}

/// The MC status a declared refusal probe expects the tap to witness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpectedStatus {
    /// The declared status.
    Status(McStatus),
    /// The module-linked unknown: either outcome banks.
    Unknown,
}

/// One refusal probe the lx2160a export declares (tier-c-families design D3; ruling R-7.1-1
/// on bead dpaa2-controlplane-lvt1.16), parsed through typed constructors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusalProbe {
    /// The declaration's id.
    pub id: String,
    /// The family probed.
    pub family: Family,
    /// The catalogued verb, `family.verb`.
    pub verb: String,
    /// The catalogue word the tap referee matches the probe's frame by.
    pub word: u16,
    /// The portal leg's frame.
    pub act: ProbeAct,
    /// The restool leg's argv; `None` for a portal-only probe.
    pub restool: Option<Vec<String>>,
    /// The status the tap must witness.
    pub expected: ExpectedStatus,
}

/// The portal frame a catalogued verb and its declared operands build; a verb with no
/// frame here fails the parse.
fn probe_act(verb: &str, ops: &Value) -> Result<ProbeAct, String> {
    let op = |key: &str| {
        ops.get(key)
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| format!("{verb} declares no u32 operand {key}"))
    };
    Ok(match verb {
        "dpaiop.create" => ProbeAct::CreateDpaiop(DpaiopCreate {
            aiop_id: op("aiop_id")?,
            aiop_container_id: op("aiop_container_id")?,
        }),
        "dpaiop.destroy" => ProbeAct::DestroyDpaiop(op("object_id")?),
        "dpaiop.open" => ProbeAct::OpenDpaiop(op("object_id")?),
        "dpaiop.get_api_version" => ProbeAct::DpaiopApiVersion,
        "dprtc.create" => ProbeAct::CreateDprtc,
        other => return Err(format!("no portal probe frame for {other}")),
    })
}

/// Parses one `refusal_probes` entry of the IR export.
fn refusal_probe(row: &Value) -> Result<RefusalProbe, String> {
    let text = |key: &str| {
        row.get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("refusal probe {row} has no {key}"))
    };
    let id = text("id")?;
    let verb = text("verb")?;
    let word = row
        .get("word")
        .and_then(Value::as_u64)
        .and_then(|w| u16::try_from(w).ok())
        .ok_or_else(|| format!("refusal probe {id} has no u16 word"))?;
    let expected = match text("expected")? {
        "unknown" => ExpectedStatus::Unknown,
        hex => ExpectedStatus::Status(McStatus::from_code(
            hex.strip_prefix("0x")
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or_else(|| format!("refusal probe {id} expects `{hex}`, no status"))?,
        )),
    };
    let restool = match (text("legs")?, row.get("restool")) {
        ("portal-only", None) => None,
        ("both", Some(argv)) => Some(
            serde_json::from_value(argv.clone())
                .map_err(|e| format!("refusal probe {id} restool argv: {e}"))?,
        ),
        (legs, _) => {
            return Err(format!(
                "refusal probe {id}: legs `{legs}` and argv disagree"
            ));
        }
    };
    Ok(RefusalProbe {
        id: id.to_owned(),
        family: family_from_str(text("family")?)?,
        verb: verb.to_owned(),
        word,
        act: probe_act(verb, &row["operands"])?,
        restool,
        expected,
    })
}

/// Every refusal probe the lx2160a export declares, parsed once.
static REFUSAL_PROBES: LazyLock<Result<Vec<RefusalProbe>, String>> = LazyLock::new(|| {
    let ir: Value = serde_json::from_str(SILICON_JSON).map_err(|e| e.to_string())?;
    ir["refusal_probes"]
        .as_object()
        .ok_or("the IR export declares no refusal_probes")?
        .values()
        .map(refusal_probe)
        .collect()
});

/// The refusal probes the lx2160a export declares for `fam`, in declaration-id order.
///
/// # Errors
///
/// Fails when the export does not parse or declares no probe for `fam`.
pub fn refusal_probes(fam: Family) -> Result<Vec<RefusalProbe>, String> {
    let probes: Vec<_> = REFUSAL_PROBES
        .as_ref()
        .map_err(Clone::clone)?
        .iter()
        .filter(|p| p.family == fam)
        .cloned()
        .collect();
    if probes.is_empty() {
        return Err(format!("no declared refusal probes for {}", fam.as_str()));
    }
    Ok(probes)
}

/// Parses a family by restool name for `--refusal-probes`, refusing one the export
/// declares no probe for.
///
/// # Errors
///
/// Fails on an unknown family or one with no declared probe.
pub fn probed_family(fam: &str) -> Result<Family, String> {
    let fam = family_from_str(fam.trim())?;
    refusal_probes(fam).map(|_| fam)
}

/// How the online driver takes a model action (mc-portal-backend design D16):
/// a wire primitive on the MC, the kernel-side sysfs leg, or nothing at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actuation {
    /// One wire-primitive step through the [`dpaa2_api::contract::WireControl`] port.
    Wire(Primitive),
    /// Kernel-side writes, in order.
    Sysfs(Vec<SysfsWrite>),
    /// Not drivable from userspace: the board takes this step by itself and
    /// the suite only observes it. The string says why.
    Await(&'static str),
}

/// Maps a model action to the step the online driver takes. Thin by design:
/// it resolves model ids to board objects and picks the primitive, and knows
/// nothing of any backend's command line. `create` supplies a suite's verbatim
/// create-flag overrides; the backend's own defaults apply elsewhere.
///
/// `pre` is the machine state the action fires from (parent containers are
/// resolved there); `names` must already bind every referenced id.
///
/// # Errors
///
/// Fails when the action references an object with no binding or not in
/// `pre` — a malformed trace, never a board condition.
pub fn actuation(
    action: &ModelAction,
    pre: &MachineView,
    names: &Binding,
    create: &CreateArgs,
) -> Result<Actuation, String> {
    let wire = |p: Primitive| Ok(Actuation::Wire(p));
    match action {
        ModelAction::CreateContainer { parent } => wire(Primitive::CreateContainer {
            parent: names.container(*parent)?,
            flags: create.override_for(Family::Dprc),
        }),
        ModelAction::CreateObject { fam, container } => {
            let shape = if create.1.contains(fam) {
                tier_c_shape(*fam)?
            } else {
                None
            };
            let flags = create.override_for(*fam);
            if shape.is_some() && flags.is_some() {
                return Err(format!(
                    "create-args names {}, whose create operands are pinned in CUE",
                    fam.as_str()
                ));
            }
            wire(Primitive::Create {
                family: *fam,
                container: names.container(*container)?,
                flags,
                shape,
            })
        }
        ModelAction::PreplugMutate { obj } if obj.fam == Family::Dpni => wire(Primitive::SetMac {
            dpni: DpniId::new(names.object(*obj)?.ordinal()),
            mac: SCRATCH_MAC,
        }),
        ModelAction::PreplugMutate { .. } => Ok(Actuation::Await(AWAIT_NO_PREPLUG)),
        ModelAction::AssignChild { obj, dst } => wire(match hop(pre, *obj, *dst)? {
            Hop::Down { parent } => Primitive::Assign {
                parent: names.container(parent)?,
                object: names.object(*obj)?,
                child: names.container(*dst)?,
            },
            Hop::Up { child } => Primitive::Unassign {
                parent: names.container(*dst)?,
                object: names.object(*obj)?,
                child: names.container(child)?,
            },
        }),
        ModelAction::Plug { obj } | ModelAction::Unplug { obj } => wire(Primitive::SetPlugged {
            container: names.container(parent_of(pre, *obj)?)?,
            object: names.object(*obj)?,
            plugged: matches!(action, ModelAction::Plug { .. }),
        }),
        ModelAction::KernelBind { .. } => Ok(Actuation::Await(AWAIT_KERNEL_PROBE)),
        ModelAction::VfioBind { obj } => Ok(Actuation::Sysfs(vfio_bind_writes(names.name(*obj)?))),
        ModelAction::Unbind { obj } => Ok(Actuation::Sysfs(unbind_writes(names.name(*obj)?))),
        // Always the root, never the endpoints' own container: a container
        // created without DPRC_CFG_OPT_TOPOLOGY_CHANGES_ALLOWED may not connect
        // anything (board: MC No privilege, status 0x4), and the root is the one
        // ancestor guaranteed to hold the privilege. Disconnect is the other half
        // of the same privilege.
        ModelAction::ConnectEdge { a, b } => wire(Primitive::Connect {
            ancestor: names.container(ROOT_DPRC)?,
            a: names.wire_endpoint(*a)?,
            b: names.wire_endpoint(*b)?,
        }),
        ModelAction::DisconnectEdge { e } => wire(Primitive::Disconnect {
            ancestor: names.container(ROOT_DPRC)?,
            endpoint: names.wire_endpoint(*e)?,
        }),
        // The model's rescan is the root-only bus rescan (DPRC-I6: sync is not visibility).
        ModelAction::Rescan { .. } => wire(Primitive::Rescan),
        ModelAction::ChildIrqRefresh { .. } => Ok(Actuation::Await(AWAIT_CHILD_IRQ)),
        ModelAction::Allocate { .. } | ModelAction::Free { .. } => {
            Ok(Actuation::Await(AWAIT_POOL_DRAW))
        }
        ModelAction::Enable { .. } | ModelAction::Disable { .. } => {
            Ok(Actuation::Await(AWAIT_CONSUMER_ENABLE))
        }
        ModelAction::SetLocked { container, locked } => wire(Primitive::SetLocked {
            container: names.container(*container)?,
            locked: *locked,
        }),
        ModelAction::LinkChange { .. } => Ok(Actuation::Await(AWAIT_LINK)),
        ModelAction::Destroy { obj } => wire(Primitive::Destroy {
            object: names.object(*obj)?,
        }),
        // The mac id is the boot id, as the typed teardown's rebuild restates it.
        ModelAction::RecreateBootDpmac { num } => wire(Primitive::Create {
            family: Family::Dpmac,
            container: names.container(ROOT_DPRC)?,
            flags: Some(RestoolCreateFlags::new(vec![format!("--mac-id={num}")])),
            shape: None,
        }),
    }
}

// --- read-back side --------------------------------------------------

/// One observation probe.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Probe {
    /// A read-only `restool` invocation.
    Restool(Vec<String>),
    /// A read-only `restool` invocation whose answer is one block per
    /// interface (dpsw, dpdmux). Same command as [`Probe::Restool`] —
    /// only the parse differs, and it needs to know which interface the
    /// step asked about.
    RestoolIface {
        /// The invocation (argv after the binary name).
        argv: Vec<String>,
        /// Endpoint port whose block carries the answer.
        port: u32,
    },
    /// A sysfs read (symlink or attribute).
    SysfsRead {
        /// Absolute sysfs path.
        path: String,
    },
}

/// The model's expectation for one step's read-back, in model-space ids.
/// Only the fields the step's probes can observe are `Some`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Expected {
    /// The object the expectation is about.
    pub object: ObjRef,
    /// Listed in its container's `dprc show`.
    pub present: Option<bool>,
    /// `dprc show` plugged-state column.
    pub plugged: Option<bool>,
    /// The `endpoint:` peer (`Some(None)` = no peer expected).
    pub endpoint: Option<Option<EndpointRef>>,
    /// A driver claims the device in sysfs.
    pub driver_bound: Option<bool>,
    /// Live link status, as `<fam> info` prints it. Defaulted so plan
    /// files written before this field existed still deserialize.
    #[serde(default)]
    pub link_up: Option<bool>,
}

impl Expected {
    fn about(object: ObjRef) -> Self {
        Self {
            object,
            present: None,
            plugged: None,
            endpoint: None,
            driver_bound: None,
            link_up: None,
        }
    }
}

/// The probes observing a step's post-state, aligned with [`expect`]:
/// the same actions yield probes and expectations, in the same shape.
///
/// # Errors
///
/// Fails on unresolvable bindings or objects absent from the views —
/// malformed traces, never board conditions.
pub fn readback(
    action: &ModelAction,
    pre: &MachineView,
    post: &MachineView,
    names: &Binding,
) -> Result<Vec<Probe>, String> {
    let show = |c: ObjRef| -> Result<Vec<Probe>, String> {
        Ok(vec![Probe::Restool(argv(&[
            "dprc",
            "show",
            names.name(c)?,
        ]))])
    };
    let info = |e: EndpointRef| -> Result<Vec<Probe>, String> {
        let v = argv(&[e.obj.fam.as_str(), "info", names.name(e.obj)?]);
        Ok(vec![if speaks_per_interface(e.obj.fam) {
            Probe::RestoolIface {
                argv: v,
                port: e.port,
            }
        } else {
            Probe::Restool(v)
        }])
    };
    let driver = |o: ObjRef| -> Result<Vec<Probe>, String> {
        Ok(vec![Probe::SysfsRead {
            path: dev_path(names.name(o)?, "driver"),
        }])
    };
    match action {
        ModelAction::CreateContainer { parent } => show(*parent),
        ModelAction::CreateObject { container, .. } => show(*container),
        ModelAction::RecreateBootDpmac { .. } => show(ROOT_DPRC),
        ModelAction::AssignChild { dst, .. } => show(*dst),
        ModelAction::Plug { obj } => show(parent_of(post, *obj)?),
        // Unplug is also the kernel's unbind trigger (DPRC-I2), so the
        // driver link is part of what it must be read back on.
        ModelAction::Unplug { obj } => {
            let mut probes = show(parent_of(post, *obj)?)?;
            probes.extend(driver(*obj)?);
            Ok(probes)
        }
        ModelAction::Destroy { obj } => show(parent_of(pre, *obj)?),
        ModelAction::ConnectEdge { a, .. } => info(*a),
        ModelAction::DisconnectEdge { e } => info(*e),
        // A link change has no driving command, but it does have a
        // read-back: the object's own `info`, which is where restool
        // renders link status. A connected object gets its peer's `info`
        // captured beside it — the peer's `, link is up` is DPRC
        // *connection* state, and the whole point of DPMAC-I5 is that it
        // does not move with the link. Capturing both in one step is the
        // evidence for that split; only the first probe is judged.
        ModelAction::LinkChange { obj } => {
            let mut probes = info(EndpointRef { obj: *obj, port: 0 })?;
            if let Some(peer) = post.peer_of(*obj) {
                probes.extend(info(peer)?);
            }
            Ok(probes)
        }
        ModelAction::KernelBind { obj }
        | ModelAction::VfioBind { obj }
        | ModelAction::Unbind { obj } => driver(*obj),
        // No restool-visible observable for the remaining actions; their
        // effects surface through later steps' probes (e.g. a rescan
        // enables a kernel bind) or through hand-authored V-* scenarios.
        _ => Ok(vec![]),
    }
}

/// The expectation the step's [`readback`] probes must confirm, or
/// `None` for steps with no restool-visible observable.
///
/// # Errors
///
/// Fails on objects absent from the views — a malformed trace.
pub fn expect(
    action: &ModelAction,
    pre: &MachineView,
    post: &MachineView,
) -> Result<Option<Expected>, String> {
    let plugged_of = |o: ObjRef| -> Result<bool, String> {
        Ok(post
            .objs
            .get(&o)
            .ok_or_else(|| format!("{o} not in post-state"))?
            .plugged)
    };
    // Only asserted for families whose `info` renders link status the
    // model can predict ([`renders_link_status`]); for the rest the
    // expectation stays silent rather than claim an unobservable field.
    let link_of = |o: ObjRef| -> Result<Option<bool>, String> {
        renders_link_status(o.fam)
            .then(|| {
                Ok(post
                    .objs
                    .get(&o)
                    .ok_or_else(|| format!("{o} not in post-state"))?
                    .link_up)
            })
            .transpose()
    };
    let bound_of = |o: ObjRef| -> Result<bool, String> {
        Ok(post
            .objs
            .get(&o)
            .ok_or_else(|| format!("{o} not in post-state"))?
            .bind
            != BindView::Unbound)
    };
    Ok(match action {
        ModelAction::CreateContainer { .. }
        | ModelAction::CreateObject { .. }
        | ModelAction::RecreateBootDpmac { .. } => {
            let created =
                created_object(pre, post).ok_or("create step added no object to the state")?;
            Some(Expected {
                present: Some(true),
                plugged: Some(plugged_of(created)?),
                ..Expected::about(created)
            })
        }
        ModelAction::AssignChild { obj, .. } | ModelAction::Plug { obj } => Some(Expected {
            present: Some(true),
            plugged: Some(plugged_of(*obj)?),
            ..Expected::about(*obj)
        }),
        // `assign --plugged=0` is the kernel's unbind trigger (DPRC-I2),
        // and the model's `unplugT` releases the bind with the plug — so
        // the driver must be gone by the read-back. Read from the
        // post-state rather than restated here, as everywhere else.
        ModelAction::Unplug { obj } => Some(Expected {
            present: Some(true),
            plugged: Some(plugged_of(*obj)?),
            driver_bound: Some(bound_of(*obj)?),
            ..Expected::about(*obj)
        }),
        ModelAction::Destroy { obj } => Some(Expected {
            present: Some(false),
            ..Expected::about(*obj)
        }),
        ModelAction::ConnectEdge { a, b } => Some(Expected {
            endpoint: Some(Some(*b)),
            link_up: link_of(a.obj)?,
            ..Expected::about(a.obj)
        }),
        ModelAction::LinkChange { obj } => Some(Expected {
            present: Some(true),
            link_up: link_of(*obj)?,
            ..Expected::about(*obj)
        }),
        ModelAction::DisconnectEdge { e } => Some(Expected {
            endpoint: Some(post.peer_of(e.obj)),
            ..Expected::about(e.obj)
        }),
        ModelAction::KernelBind { obj } | ModelAction::VfioBind { obj } => Some(Expected {
            // Not always true: some families never bind an object
            // created at runtime on the reference pair (ADR-0008), and
            // the probe leaves them unbound. The trace's post-state is
            // where that verdict lives, so read it rather than restate
            // the table here.
            driver_bound: Some(bound_of(*obj)?),
            ..Expected::about(*obj)
        }),
        ModelAction::Unbind { obj } => Some(Expected {
            driver_bound: Some(false),
            ..Expected::about(*obj)
        }),
        _ => None,
    })
}

// --- observation and judgement ---------------------------------------

/// What the read-back probes actually reported. `None` = not observed.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct Observed {
    /// Listed in `dprc show`.
    pub present: Option<bool>,
    /// `dprc show` plugged-state column.
    pub plugged: Option<bool>,
    /// The `endpoint:` peer as restool prints it.
    pub endpoint: Option<Option<String>>,
    /// A driver claims the device in sysfs.
    pub driver_bound: Option<bool>,
    /// Live link status as `<fam> info` renders it.
    pub link_up: Option<bool>,
}

/// Parses probe outputs into an [`Observed`], for the object named
/// `object_name` on the board. `outputs[i]` is the captured output of
/// `probes[i]`; a sysfs probe against a missing path captures empty.
///
/// # Errors
///
/// Fails when `outputs` does not align with `probes`.
pub fn observe(
    probes: &[Probe],
    outputs: &[String],
    object_name: &str,
) -> Result<Observed, String> {
    if probes.len() != outputs.len() {
        return Err(format!(
            "{} probes but {} outputs",
            probes.len(),
            outputs.len()
        ));
    }
    let mut obs = Observed::default();
    // A step may carry more than one `info` probe, and only the first is
    // the observation: a link change also probes its peer, whose output
    // is captured as evidence of the DPMAC-I5 split and must not be read
    // as this object's answer. First `info` wins; later ones live in
    // their result file.
    let mut info_read = false;
    for (probe, out) in probes.iter().zip(outputs) {
        match probe {
            Probe::Restool(v)
                if v.first().map(String::as_str) == Some("dprc")
                    && v.get(1).map(String::as_str) == Some("show") =>
            {
                let row = out
                    .lines()
                    .find(|l| l.split_whitespace().next() == Some(object_name));
                obs.present = Some(row.is_some());
                obs.plugged = row.map(|l| !l.split_whitespace().any(|t| t == "unplugged"));
            }
            Probe::Restool(v) if v.get(1).map(String::as_str) == Some("info") => {
                if !info_read {
                    info_read = true;
                    if reports_absent(out) {
                        // Not an info block at all: the object is not
                        // there, and a nonexistent object has no peer.
                        obs.present = Some(false);
                        obs.endpoint = Some(None);
                    } else {
                        obs.endpoint = Some(parse_endpoint_line(
                            v.first().map_or("", String::as_str),
                            out,
                        ));
                        // Nothing on stdout is the object's absence too:
                        // restool sends some of its errors to stderr,
                        // which the probe discards.
                        obs.present = Some(!out.trim().is_empty());
                        obs.link_up = parse_link_status_line(out);
                    }
                }
            }
            Probe::Restool(v) => {
                return Err(format!("unrecognized read-back probe: {v:?}"));
            }
            Probe::RestoolIface { port, .. } => {
                obs.endpoint = Some(parse_interface_block(*port, out));
            }
            Probe::SysfsRead { .. } => {
                obs.driver_bound = Some(!out.trim().is_empty());
            }
        }
    }
    Ok(obs)
}

/// Whether an `<fam> info` capture is restool's "no such object" answer
/// rather than an info block. restool prints `<obj> does not exist` on
/// *stdout*, so the probe captures it verbatim (board V-LINK-2 step 0:
/// `dpni.1 does not exist`, the consumer container absent on a bare
/// boot). Read as an ordinary info it would look like a present object
/// with no endpoint line; it is the opposite — an absent one.
fn reports_absent(info_output: &str) -> bool {
    info_output.trim().ends_with("does not exist")
}

/// The peer object reference an `<fam> info` read-back reports, e.g.
/// `endpoint: dpmac.7, link is up` → `dpmac.7`.
///
/// restool words this per family rather than uniformly — the same trap
/// the dpdcei and dpseci create flags sprang. dpci prints `connected
/// peer: dpci.1`, or `no peer` when it has none (`dpci_commands.c:335-339`).
/// dpni and dpmac print `endpoint: <type>.<id>` (a dpsw or dpdmux peer
/// adds its interface id), or `No object associated`
/// (`dpni_commands.c:648`, `dpmac_commands.c:177`). Either unconnected
/// wording, and an absent line, mean no peer.
fn parse_endpoint_line(fam: &str, info_output: &str) -> Option<String> {
    let prefix = if fam == Family::Dpci.as_str() {
        "connected peer:"
    } else {
        "endpoint:"
    };
    let line = info_output
        .lines()
        .find_map(|l| l.trim().strip_prefix(prefix))?;
    let token = line.split(',').next()?.trim();
    let (kind, _idx) = token.split_once('.')?;
    kind.starts_with("dp").then(|| token.to_owned())
}

/// The live link status an `<fam> info` read-back reports, or `None`
/// when the output carries no such line.
///
/// restool prints it as `link status: <n> - up` / `- down` / `- error
/// state` (`dpci_commands.c:343`, `dpni_commands.c:902`); the numeric
/// field is the same value spelled twice, so the word is what is read.
///
/// This is deliberately NOT the `, link is up` that `dpmac info` and the
/// `endpoint:` line of `dpni info` append (`dpmac_commands.c:190`,
/// `dpni_commands.c:661`). That text is the DPRC *connection* state that
/// `dprc_get_connection` returned, not MAC link state, and reading it as
/// link state is exactly what DPMAC-I5 forbids — the different wording
/// is what keeps it out of this parse.
fn parse_link_status_line(info_output: &str) -> Option<bool> {
    let line = info_output
        .lines()
        .find_map(|l| l.trim().strip_prefix("link status:"))?;
    match line.rsplit('-').next()?.trim() {
        "up" => Some(true),
        "down" => Some(false),
        // "error state", or wording a later restool invents: unobserved
        // beats guessed.
        _ => None,
    }
}

/// Whether `<fam> info` renders a link status the model can predict, and
/// so whether a step's expectation may assert one.
///
/// dpci and dpni. A dpci link has no PHY behind it — DPCI-I5 holds that
/// it follows the two ends' consumer enables, which the model carries —
/// so the model's `linkUp` is the whole answer. `dpni info` prints the
/// identical `link status:` line (`dpni_commands.c:902`), and the V-LINK
/// scenarios put the cable behind it into the model: an operator drives
/// the physical flap and the trace's `linkChange` steps carry the state
/// it produces, so the field is predicted and therefore asserted.
///
/// dpmac stays out: it prints no link status at all, only the DPRC
/// connection state that DPMAC-I5 forbids reading as one.
fn renders_link_status(fam: Family) -> bool {
    matches!(fam, Family::Dpci | Family::Dpni)
}

/// Whether `<fam> info` reports peers as one block per interface rather
/// than a single line — the multi-port families (§2: `dpsw.N.M`,
/// `dpdmux.N.M`).
fn speaks_per_interface(fam: Family) -> bool {
    matches!(fam, Family::Dpsw | Family::Dpdmux)
}

/// The peer reported for one interface of a multi-port object. dpsw and
/// dpdmux print an `endpoints:` section of per-interface blocks
/// (`dpsw_commands.c:388`, `dpdmux_commands.c:327`):
///
/// ```text
/// endpoints:
/// interface 0:
///     connection: dpmac.4
///     link state: down
/// interface 1:
///     connection: none
///     link state: n/a
/// ```
///
/// so the answer depends on *which* interface was asked about — hence
/// the port. `none` is the unconnected wording here, where dpni says
/// "No object associated" and dpci says "no peer". A switch-family peer
/// always prints three-part (`dpsw.0.1`), any other peer two-part; both
/// are returned verbatim, since that is what the board calls the peer.
/// dpdmux prints one block more than its `--num-ifs`, interface 0 being
/// the uplink.
fn parse_interface_block(port: u32, info_output: &str) -> Option<String> {
    let mut lines = info_output
        .lines()
        .skip_while(|l| l.trim() != format!("interface {port}:"));
    lines.next()?;
    // Stop at the next block: a `connection:` further down belongs to
    // another interface, not this one.
    let line = lines
        .take_while(|l| !l.trim().starts_with("interface "))
        .find_map(|l| l.trim().strip_prefix("connection:"))?;
    let token = line.trim();
    let (kind, _rest) = token.split_once('.')?;
    kind.starts_with("dp").then(|| token.to_owned())
}

/// The driving command's exit status — auxiliary evidence only, never an
/// observation (DPNI-I6, DPMAC-I8: restool exits 0 on dead options and
/// partial failures).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitEvidence {
    /// Whether the process reported success.
    pub ok: bool,
}

/// The verdict on one executed step.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct StepVerdict {
    /// Read-back conformance: every expected field matched.
    pub pass: bool,
    /// Field-level mismatches; empty iff `pass`.
    pub mismatches: Vec<String>,
    /// The exit status, reported beside the verdict but never part of it.
    pub exit: ExitEvidence,
}

/// Judges one step: the observation (read-back) against the model's
/// expectation. The exit status is attached as auxiliary evidence and
/// does not influence `pass` in either direction — a clean exit with a
/// diverging read-back fails, a dirty exit with a conforming read-back
/// passes (mbt-harness spec, "Observation is read-back, not exit
/// status").
///
/// # Errors
///
/// Fails when the expected endpoint's object has no binding in `names`.
pub fn judge(
    expected: &Expected,
    observed: &Observed,
    names: &Binding,
    exit: ExitEvidence,
) -> Result<StepVerdict, String> {
    let mut mismatches = Vec::new();
    let mut check = |field: &str, want: String, got: Option<String>| match got {
        Some(got) if got == want => {}
        Some(got) => mismatches.push(format!("{field}: expected {want}, read back {got}")),
        None => mismatches.push(format!("{field}: expected {want}, not observed")),
    };
    if let Some(want) = expected.present {
        check(
            "present",
            want.to_string(),
            observed.present.map(|b| b.to_string()),
        );
    }
    if let Some(want) = expected.plugged {
        check(
            "plugged",
            want.to_string(),
            observed.plugged.map(|b| b.to_string()),
        );
    }
    if let Some(want) = expected.endpoint {
        let want = match want {
            Some(e) => names.endpoint(e)?,
            None => "none".to_owned(),
        };
        let got = observed
            .endpoint
            .as_ref()
            .map(|p| p.clone().unwrap_or_else(|| "none".to_owned()));
        check("endpoint", want, got);
    }
    if let Some(want) = expected.driver_bound {
        check(
            "driver_bound",
            want.to_string(),
            observed.driver_bound.map(|b| b.to_string()),
        );
    }
    if let Some(want) = expected.link_up {
        check(
            "link_up",
            want.to_string(),
            observed.link_up.map(|b| b.to_string()),
        );
    }
    Ok(StepVerdict {
        pass: mismatches.is_empty(),
        mismatches,
        exit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dprc1() -> ObjRef {
        ObjRef {
            fam: Family::Dprc,
            num: 1,
        }
    }

    fn dpni(num: u32) -> ObjRef {
        ObjRef {
            fam: Family::Dpni,
            num,
        }
    }

    fn obj(parent: Option<ObjRef>, plugged: bool, bind: BindView) -> ObjView {
        ObjView {
            parent,
            plugged,
            bus_visible: true,
            bind,
            link_up: false,
        }
    }

    /// A state with dprc.1 holding a dpmac.7 and, optionally, a dpni.
    fn state(with_dpni: Option<(u32, bool)>) -> MachineView {
        let mut v = MachineView::default();
        v.objs.insert(dprc1(), obj(None, true, BindView::Unbound));
        v.objs.insert(
            ObjRef {
                fam: Family::Dpmac,
                num: 7,
            },
            obj(Some(dprc1()), true, BindView::Unbound),
        );
        if let Some((num, plugged)) = with_dpni {
            v.objs
                .insert(dpni(num), obj(Some(dprc1()), plugged, BindView::Unbound));
        }
        v
    }

    #[test]
    fn create_args_flag_parses_family_and_arguments() {
        let (fam, args) =
            CreateArgs::parse_flag("dpio=--channel-mode=DPIO_NO_CHANNEL --num-priorities=8")
                .unwrap();
        assert_eq!(fam, Family::Dpio);
        assert_eq!(
            args,
            vec!["--channel-mode=DPIO_NO_CHANNEL", "--num-priorities=8"]
        );

        // Unknown family and empty arguments both fail.
        assert!(CreateArgs::parse_flag("dpnope=--x").is_err());
        assert!(CreateArgs::parse_flag("dpio=   ").is_err());
        // A value with no `=` is not <fam>=<args>.
        assert!(CreateArgs::parse_flag("dpio").is_err());
    }

    /// The leg each action must take, spelled without a wildcard so a new
    /// machine action fails to compile until it is placed.
    fn expected_leg(action: &ModelAction) -> &'static str {
        match action {
            ModelAction::PreplugMutate { obj } if obj.fam != Family::Dpni => "await",
            ModelAction::CreateContainer { .. }
            | ModelAction::CreateObject { .. }
            | ModelAction::PreplugMutate { .. }
            | ModelAction::AssignChild { .. }
            | ModelAction::Plug { .. }
            | ModelAction::Unplug { .. }
            | ModelAction::ConnectEdge { .. }
            | ModelAction::DisconnectEdge { .. }
            | ModelAction::Rescan { .. }
            | ModelAction::SetLocked { .. }
            | ModelAction::Destroy { .. }
            | ModelAction::RecreateBootDpmac { .. } => "wire",
            ModelAction::VfioBind { .. } | ModelAction::Unbind { .. } => "sysfs",
            ModelAction::KernelBind { .. }
            | ModelAction::ChildIrqRefresh { .. }
            | ModelAction::Allocate { .. }
            | ModelAction::Free { .. }
            | ModelAction::Enable { .. }
            | ModelAction::Disable { .. }
            | ModelAction::LinkChange { .. } => "await",
        }
    }

    /// A restool runner that answers every invocation with exit 0, naming a
    /// `--script` create's object `<family>.9`.
    struct AllOk;

    impl dpaa2_mc::Runner for AllOk {
        fn run(&self, args: &[&str]) -> Result<String, dpaa2_api::core::error::Error> {
            Ok(self.run_capture(args)?.stdout)
        }

        fn run_capture(
            &self,
            args: &[&str],
        ) -> Result<dpaa2_mc::RunOutcome, dpaa2_api::core::error::Error> {
            let stdout = if args.first() == Some(&"--script") {
                format!("{}.9\n", args[1])
            } else {
                String::new()
            };
            Ok(dpaa2_mc::RunOutcome {
                stdout,
                stderr: String::new(),
                code: Some(0),
            })
        }
    }

    /// Vocabulary coverage (mc-portal-backend design D16): every machine
    /// action — every family's create and destroy included — lands on a wire
    /// primitive the restool leg carries, the sysfs leg, or an await; nothing
    /// is dropped, and only a primitive ever reaches the MC.
    #[test]
    fn every_action_lands_on_a_primitive_the_sysfs_leg_or_an_await() {
        use dpaa2_api::contract::WireControl;

        let scratch = ObjRef {
            fam: Family::Dprc,
            num: 2,
        };
        let mut pre = state(Some((100, false)));
        pre.objs
            .insert(scratch, obj(Some(dprc1()), false, BindView::Unbound));
        let mut actions = vec![
            ModelAction::CreateContainer { parent: dprc1() },
            ModelAction::PreplugMutate { obj: dpni(100) },
            ModelAction::AssignChild {
                obj: dpni(100),
                dst: scratch,
            },
            ModelAction::Plug { obj: dpni(100) },
            ModelAction::Unplug { obj: dpni(100) },
            ModelAction::KernelBind { obj: dpni(100) },
            ModelAction::VfioBind { obj: dpni(100) },
            ModelAction::Unbind { obj: dpni(100) },
            ModelAction::ConnectEdge {
                a: EndpointRef {
                    obj: dpni(100),
                    port: 0,
                },
                b: EndpointRef {
                    obj: scratch,
                    port: 1,
                },
            },
            ModelAction::DisconnectEdge {
                e: EndpointRef {
                    obj: dpni(100),
                    port: 0,
                },
            },
            ModelAction::Rescan { container: dprc1() },
            ModelAction::ChildIrqRefresh { container: scratch },
            ModelAction::Allocate {
                consumer: dpni(100),
                pool: dpni(100),
            },
            ModelAction::Free { pool: dpni(100) },
            ModelAction::Enable { obj: dpni(100) },
            ModelAction::Disable { obj: dpni(100) },
            ModelAction::SetLocked {
                container: scratch,
                locked: true,
            },
            ModelAction::LinkChange { obj: dpni(100) },
            ModelAction::RecreateBootDpmac { num: 5 },
        ];
        let mut names = Binding::seed(&pre);
        for fam in dpaa2_api::core::family::ALL_FAMILIES {
            let o = ObjRef { fam, num: 3 };
            names.bind_symbolic(o, o.to_string());
            pre.objs
                .insert(o, obj(Some(dprc1()), false, BindView::Unbound));
            actions.push(ModelAction::CreateObject {
                fam,
                container: dprc1(),
            });
            actions.push(ModelAction::Destroy { obj: o });
        }
        // Non-dpni pre-plug mutation has no primitive and is awaited.
        actions.push(ModelAction::PreplugMutate {
            obj: ObjRef {
                fam: Family::Dpbp,
                num: 3,
            },
        });

        let restool = dpaa2_mc::RestoolMc::with_runner(AllOk, DprcId::new(1));
        for action in &actions {
            let leg = actuation(action, &pre, &names, &CreateArgs::default())
                .unwrap_or_else(|e| panic!("{action:?}: {e}"));
            let got = match &leg {
                Actuation::Wire(p) => {
                    let a = restool.actuate(p);
                    assert!(
                        matches!(a.outcome, Ok(Ok(_))),
                        "{action:?}: {:?}",
                        a.outcome
                    );
                    "wire"
                }
                Actuation::Sysfs(writes) => {
                    assert!(!writes.is_empty(), "{action:?}");
                    "sysfs"
                }
                Actuation::Await(why) => {
                    assert!(!why.is_empty(), "{action:?}");
                    "await"
                }
            };
            assert_eq!(got, expected_leg(action), "{action:?}");
        }
    }

    /// A suite's create-flag override rides the primitive verbatim; with
    /// none the backend's defaults apply, so the adapter carries no restool
    /// flag of its own.
    #[test]
    fn create_overrides_pass_through_the_primitive_verbatim() {
        let pre = state(None);
        let names = Binding::seed(&pre);
        let create = ModelAction::CreateObject {
            fam: Family::Dpio,
            container: dprc1(),
        };
        let flags = vec!["--channel-mode=DPIO_NO_CHANNEL".to_owned()];
        let overrides: CreateArgs = [(Family::Dpio, flags.clone())].into_iter().collect();
        assert_eq!(
            actuation(&create, &pre, &names, &overrides).unwrap(),
            Actuation::Wire(Primitive::Create {
                family: Family::Dpio,
                container: ROOT_CONTAINER,
                flags: Some(RestoolCreateFlags::new(flags)),
                shape: None,
            })
        );
        assert_eq!(
            actuation(&create, &pre, &names, &CreateArgs::default()).unwrap(),
            Actuation::Wire(Primitive::Create {
                family: Family::Dpio,
                container: ROOT_CONTAINER,
                flags: None,
                shape: None,
            })
        );
    }

    /// An opted-in tier-C create carries its CUE create shape; the literals are the
    /// byte-differential's rows (`tests/lifecycle_families_differential.rs`), so a CUE drift fails.
    #[test]
    fn opted_in_tier_c_creates_carry_their_pinned_shapes() {
        let pre = state(None);
        let names = Binding::seed(&pre);
        let p = |v| dpdmai::Priority::new(v).unwrap();
        let cases = [
            (
                Family::Dpci,
                CreateShape::Dpci(dpci::Priorities::new(2).unwrap()),
            ),
            (
                Family::Dpdcei,
                CreateShape::Dpdcei(dpdcei::DpdceiCfg {
                    engine: dpdcei::Engine::Decompression,
                    priority: dpdcei::Priority::new(3).unwrap(),
                }),
            ),
            (
                Family::Dpdmai,
                CreateShape::Dpdmai(dpdmai::DpdmaiCfg {
                    priorities: [p(4), p(5)],
                    num_queues: dpdmai::NumQueues::new(2).unwrap(),
                }),
            ),
            (Family::Dprtc, CreateShape::Dprtc),
            (Family::Dpdbg, CreateShape::Dpdbg),
        ];
        for (fam, shape) in cases {
            let mut shaped = CreateArgs::default();
            shaped.shape(fam.as_str()).unwrap();
            let create = ModelAction::CreateObject {
                fam,
                container: dprc1(),
            };
            assert_eq!(
                actuation(&create, &pre, &names, &shaped).unwrap(),
                Actuation::Wire(Primitive::Create {
                    family: fam,
                    container: ROOT_CONTAINER,
                    flags: None,
                    shape: Some(shape),
                }),
                "{fam:?}"
            );
        }
    }

    /// Shaping is opt-in: without it a tier-C create stays shapeless, as committed.
    #[test]
    fn tier_c_create_is_shapeless_unless_opted_in() {
        let pre = state(None);
        let names = Binding::seed(&pre);
        let create = ModelAction::CreateObject {
            fam: Family::Dpci,
            container: dprc1(),
        };
        let shape = |args: &CreateArgs| match actuation(&create, &pre, &names, args).unwrap() {
            Actuation::Wire(Primitive::Create { shape, .. }) => shape,
            other => panic!("{other:?}"),
        };
        assert_eq!(shape(&CreateArgs::default()), None);
        let mut shaped = CreateArgs::default();
        shaped.shape("dpci").unwrap();
        assert_eq!(
            shape(&shaped),
            Some(CreateShape::Dpci(dpci::Priorities::new(2).unwrap()))
        );
    }

    /// An opted-in create refuses a `--create-args` override: its operands are CUE-pinned.
    #[test]
    fn opted_in_tier_c_create_refuses_a_flag_override() {
        let pre = state(None);
        let names = Binding::seed(&pre);
        let create = ModelAction::CreateObject {
            fam: Family::Dpci,
            container: dprc1(),
        };
        let mut args: CreateArgs = [(Family::Dpci, vec!["--num-priorities=1".to_owned()])]
            .into_iter()
            .collect();
        args.shape("dpci").unwrap();
        let err = actuation(&create, &pre, &names, &args).unwrap_err();
        assert!(err.contains("pinned in CUE"), "{err}");
    }

    /// Families outside tier C keep the shapeless create.
    #[test]
    fn non_tier_c_creates_stay_shapeless() {
        let pre = state(None);
        let names = Binding::seed(&pre);
        let create = ModelAction::CreateObject {
            fam: Family::Dpni,
            container: dprc1(),
        };
        assert_eq!(
            actuation(&create, &pre, &names, &CreateArgs::default()).unwrap(),
            Actuation::Wire(Primitive::Create {
                family: Family::Dpni,
                container: ROOT_CONTAINER,
                flags: None,
                shape: None,
            })
        );
    }

    /// Only a tier-C family has a create shape to opt into.
    #[test]
    fn opting_in_a_non_tier_c_family_errors() {
        assert_eq!(
            CreateArgs::default().shape("dpni"),
            Err("no CUE create shape for dpni".to_owned())
        );
    }

    #[test]
    fn judgement_trusts_readback_over_exit_status() {
        let names = Binding::seed(&state(None));
        // A plug's expectation: present and plugged.
        let expected = Expected {
            present: Some(true),
            plugged: Some(true),
            ..Expected::about(dpni(100))
        };

        // Exit 0, but the read-back says unplugged: the step FAILS on the
        // observation; the clean exit is auxiliary.
        let diverging = Observed {
            present: Some(true),
            plugged: Some(false),
            ..Observed::default()
        };
        let v = judge(&expected, &diverging, &names, ExitEvidence { ok: true }).unwrap();
        assert!(!v.pass);
        assert!(v.exit.ok);
        assert_eq!(
            v.mismatches,
            vec!["plugged: expected true, read back false"]
        );

        // Exit nonzero, but the read-back shows the expected state: the
        // step PASSES; the dirty exit is auxiliary.
        let conforming = Observed {
            present: Some(true),
            plugged: Some(true),
            ..Observed::default()
        };
        let v = judge(&expected, &conforming, &names, ExitEvidence { ok: false }).unwrap();
        assert!(v.pass);
        assert!(!v.exit.ok);
    }

    #[test]
    fn observe_parses_show_info_and_sysfs() {
        let show = Probe::Restool(argv(&["dprc", "show", "dprc.1"]));
        let out = "dprc.1 contains 3 objects:\n\
                   object          label           plugged-state\n\
                   dpni.5          scratch         unplugged\n\
                   dpmac.7                         plugged\n"
            .to_owned();
        let obs = observe(std::slice::from_ref(&show), &[out], "dpni.5").unwrap();
        assert_eq!(obs.present, Some(true));
        assert_eq!(obs.plugged, Some(false));

        let obs = observe(
            &[show],
            &["object label plugged-state\n".to_owned()],
            "dpni.5",
        )
        .unwrap();
        assert_eq!(obs.present, Some(false));

        let info = Probe::Restool(argv(&["dpni", "info", "dpni.5"]));
        let out = "dpni version: 7.8\nendpoint: dpmac.7, link is down\n".to_owned();
        let obs = observe(std::slice::from_ref(&info), &[out], "dpni.5").unwrap();
        assert_eq!(obs.endpoint, Some(Some("dpmac.7".to_owned())));
        let obs = observe(
            &[info],
            &["endpoint: No object associated\n".to_owned()],
            "dpni.5",
        )
        .unwrap();
        assert_eq!(obs.endpoint, Some(None));

        // dpci speaks its own dialect: `connected peer:`, and `no peer`
        // where dpni says `No object associated`. Text as the board
        // prints it.
        let info = Probe::Restool(argv(&["dpci", "info", "dpci.0"]));
        let out = "dpci version: 3.4\n\
                   dpci id: 0\n\
                   plugged state: unplugged\n\
                   num_priorities: 1\n\
                   connected peer: dpci.1\n\
                   peer's num_of_priorities: 1\n\
                   link status: 0 - down\n"
            .to_owned();
        let obs = observe(std::slice::from_ref(&info), &[out], "dpci.0").unwrap();
        assert_eq!(obs.endpoint, Some(Some("dpci.1".to_owned())));
        let out = "dpci version: 3.4\n\
                   dpci id: 0\n\
                   plugged state: unplugged\n\
                   num_priorities: 1\n\
                   connected peer: no peer\n\
                   link status: 0 - down\n"
            .to_owned();
        let obs = observe(&[info], &[out], "dpci.0").unwrap();
        assert_eq!(obs.endpoint, Some(None));

        let probe = Probe::SysfsRead {
            path: dev_path("dpni.5", "driver"),
        };
        let obs = observe(
            std::slice::from_ref(&probe),
            &["fsl_dpaa2_eth\n".to_owned()],
            "dpni.5",
        )
        .unwrap();
        assert_eq!(obs.driver_bound, Some(true));
        let obs = observe(&[probe], &[String::new()], "dpni.5").unwrap();
        assert_eq!(obs.driver_bound, Some(false));
    }

    /// restool answers `info` on an object that is not there with
    /// `<obj> does not exist`, on stdout. V-LINK-2 step 0 meets it on a
    /// bare boot: the consumer container and its dpni were captured from
    /// a provisioned moment and do not exist yet, so the auxiliary
    /// disconnect no-ops and reads this back. It must observe an absent
    /// object with no peer — and the step's `endpoint=none` expectation
    /// must keep passing on it.
    #[test]
    fn observe_reads_does_not_exist_as_an_absent_object() {
        let info = Probe::Restool(argv(&["dpni", "info", "dpni.1"]));
        let obs = observe(&[info], &["dpni.1 does not exist\n".to_owned()], "dpni.1").unwrap();
        assert_eq!(obs.present, Some(false));
        assert_eq!(obs.endpoint, Some(None));
        assert_eq!(obs.link_up, None);

        let names = Binding::seed(&state(Some((1, true))));
        let v = judge(
            &Expected {
                endpoint: Some(None),
                ..Expected::about(dpni(1))
            },
            &obs,
            &names,
            ExitEvidence { ok: true },
        )
        .unwrap();
        assert!(v.pass, "{:?}", v.mismatches);

        // Nothing more is claimed than absence: an expectation that the
        // object is present fails against the same read-back.
        let v = judge(
            &Expected {
                present: Some(true),
                ..Expected::about(dpni(1))
            },
            &obs,
            &names,
            ExitEvidence { ok: true },
        )
        .unwrap();
        assert!(!v.pass);
        assert_eq!(
            v.mismatches,
            vec!["present: expected true, read back false"]
        );
    }

    #[test]
    fn binding_rejects_foreign_creates_and_unbound_refs() {
        let mut names = Binding::seed(&state(None));
        assert!(names.bind_created(dpni(100), "dpbp.2\n").is_err());
        assert!(names.name(dpni(100)).is_err());
        names.bind_created(dpni(100), "dpni.5\n").unwrap();
        assert_eq!(names.name(dpni(100)).unwrap(), "dpni.5");
        // Boot-born objects keep their literal names.
        assert_eq!(
            names
                .name(ObjRef {
                    fam: Family::Dpmac,
                    num: 7
                })
                .unwrap(),
            "dpmac.7"
        );
    }

    /// A hand-written two-state `--mbt` trace: init (dprc.1 + dpmac.7),
    /// then `createObject` picking `fam=Dpni, c=dprc.1`.
    #[test]
    fn mbt_trace_parses_actions_and_views() {
        let none = r##"{"tag": "None", "value": {"#tup": []}}"##;
        let obj_state = |parent: &str, plugged: bool| {
            format!(
                r##"{{"parent": {parent}, "plugged": {plugged}, "busVisible": true,
                    "bind": {{"tag": "Unbound", "value": {{"#tup": []}}}},
                    "enabled": false, "pristine": true, "linkUp": false,
                    "allocatedBy": {none}, "hwId": {{"#bigint": "1"}}}}"##
            )
        };
        let id = |fam: &str, num: u32| {
            format!(
                r##"{{"fam": {{"tag": "{fam}", "value": {{"#tup": []}}}}, "num": {{"#bigint": "{num}"}}}}"##
            )
        };
        let in_root = format!(r#"{{"tag": "Some", "value": {}}}"#, id("Dprc", 1));
        let state =
            |objs: &str| format!(r##"{{"objs": {{"#map": [{objs}]}}, "conns": {{"#set": []}}}}"##);
        let init_objs = format!(
            "[{}, {}], [{}, {}]",
            id("Dprc", 1),
            obj_state(none, true),
            id("Dpmac", 7),
            obj_state(&in_root, true)
        );
        let post_objs = format!(
            "{init_objs}, [{}, {}]",
            id("Dpni", 100),
            obj_state(&in_root, false)
        );
        let picks = format!(
            r##"{{"fam": {{"tag": "Some", "value": {{"tag": "Dpni", "value": {{"#tup": []}}}}}},
                "c": {{"tag": "Some", "value": {}}}, "o": {none}}}"##,
            id("Dprc", 1)
        );
        let trace = format!(
            r#"{{"vars": ["mbt::actionTaken", "main::machine::s", "mbt::nondetPicks"],
                "states": [
                  {{"main::machine::s": {init}, "mbt::actionTaken": "init", "mbt::nondetPicks": {{}}}},
                  {{"main::machine::s": {post}, "mbt::actionTaken": "createObject", "mbt::nondetPicks": {picks}}}
                ]}}"#,
            init = state(&init_objs),
            post = state(&post_objs),
        );

        let parsed = parse_mbt_trace(&trace).unwrap();
        assert_eq!(parsed.init.objs.len(), 2);
        assert_eq!(parsed.steps.len(), 1);
        assert_eq!(
            parsed.steps[0].action,
            ModelAction::CreateObject {
                fam: Family::Dpni,
                container: dprc1()
            }
        );
        let created = created_object(&parsed.init, &parsed.steps[0].post).unwrap();
        assert_eq!(created, dpni(100));
        assert!(!parsed.steps[0].post.objs[&created].plugged);

        // The expectation for the create step reads straight off the views.
        let expected = expect(&parsed.steps[0].action, &parsed.init, &parsed.steps[0].post)
            .unwrap()
            .unwrap();
        assert_eq!(expected.object, created);
        assert_eq!(expected.present, Some(true));
        assert_eq!(expected.plugged, Some(false));
    }

    /// The machine's boot dpmac recreate parses by its own name and actuates the dpmac
    /// create under `--mac-id=<n>` in the root, never as a generic createObject
    /// (ruling R-7.2-2, bead dpaa2-controlplane-lah.26.5).
    #[test]
    fn the_boot_dpmac_recreate_parses_by_name_and_carries_its_mac_id() {
        let picks: Value =
            serde_json::from_str(r##"{"n": {"tag": "Some", "value": {"#bigint": "5"}}}"##).unwrap();
        let taken = action("recreateBootDpmac", &picks).unwrap();
        assert_eq!(taken, ModelAction::RecreateBootDpmac { num: 5 });
        let mut pre = MachineView::default();
        pre.objs.insert(dprc1(), obj(None, true, BindView::Unbound));
        let names = Binding::seed(&pre);
        assert_eq!(
            actuation(&taken, &pre, &names, &CreateArgs::default()).unwrap(),
            Actuation::Wire(Primitive::Create {
                family: Family::Dpmac,
                container: DprcId::new(1),
                flags: Some(RestoolCreateFlags::new(vec!["--mac-id=5".to_owned()])),
                shape: None,
            })
        );
        assert!(action("recreateBootDpmacAt", &picks).is_err());
    }

    /// dpsw and dpdmux answer per interface, so the same output means
    /// different things depending on which port was asked about.
    #[test]
    fn observe_reads_the_queried_interface_block() {
        // Two switch ports, one connected: a dpmac on interface 0 (a
        // non-switch peer, so two-part) and nothing on interface 1.
        let sw = "dpsw version: 8.9\n\
                  dpsw id: 0\n\
                  plugged state: plugged\n\
                  endpoints:\n\
                  interface 0:\n\
                  \tconnection: dpmac.5\n\
                  \tlink state: down\n\
                  interface 1:\n\
                  \tconnection: none\n\
                  \tlink state: n/a\n"
            .to_owned();
        let at = |port| Probe::RestoolIface {
            argv: argv(&["dpsw", "info", "dpsw.0"]),
            port,
        };
        let obs = observe(&[at(0)], std::slice::from_ref(&sw), "dpsw.0").unwrap();
        assert_eq!(obs.endpoint, Some(Some("dpmac.5".to_owned())));
        // Port 1 must read its own block, not interface 0's line.
        let obs = observe(&[at(1)], &[sw], "dpsw.0").unwrap();
        assert_eq!(obs.endpoint, Some(None));

        // A switch-family peer always prints three-part, port included.
        let sw = "endpoints:\n\
                  interface 0:\n\
                  \tconnection: none\n\
                  \tlink state: n/a\n\
                  interface 1:\n\
                  \tconnection: dpsw.0.1\n\
                  \tlink state: up\n"
            .to_owned();
        let obs = observe(&[at(1)], &[sw], "dpsw.0").unwrap();
        assert_eq!(obs.endpoint, Some(Some("dpsw.0.1".to_owned())));

        // dpdmux prints one block more than its --num-ifs; interface 0
        // is the uplink, which is the one a suite connects to a dpmac.
        let mux = "dpdmux version: 6.9\n\
                   endpoints:\n\
                   interface 0:\n\
                   \tconnection: dpmac.4\n\
                   \tlink state: down\n\
                   interface 1:\n\
                   \tconnection: none\n\
                   \tlink state: n/a\n\
                   num_ifs: 1\n"
            .to_owned();
        let obs = observe(
            &[Probe::RestoolIface {
                argv: argv(&["dpdmux", "info", "dpdmux.0"]),
                port: 0,
            }],
            &[mux],
            "dpdmux.0",
        )
        .unwrap();
        assert_eq!(obs.endpoint, Some(Some("dpmac.4".to_owned())));
    }

    /// The dpci link line, in restool's own wording, and the dpmac line
    /// that must never be read as one (DPMAC-I5).
    #[test]
    fn observe_reads_the_dpci_link_status_line_and_no_other() {
        let dpci_info = |status: &str| {
            format!(
                "dpci version: 3.4\n\
                 dpci id: 0\n\
                 plugged state: unplugged\n\
                 num_priorities: 1\n\
                 connected peer: dpci.1\n\
                 peer's num_of_priorities: 1\n\
                 link status: {status}\n"
            )
        };
        let probe = Probe::Restool(argv(&["dpci", "info", "dpci.0"]));

        let obs = observe(
            std::slice::from_ref(&probe),
            &[dpci_info("0 - down")],
            "dpci.0",
        )
        .unwrap();
        assert_eq!(obs.link_up, Some(false));
        let obs = observe(
            std::slice::from_ref(&probe),
            &[dpci_info("1 - up")],
            "dpci.0",
        )
        .unwrap();
        assert_eq!(obs.link_up, Some(true));
        // Neither up nor down: unobserved beats guessed.
        let obs = observe(&[probe], &[dpci_info("2 - error state")], "dpci.0").unwrap();
        assert_eq!(obs.link_up, None);

        // `dpmac info` says "link is up", and that is the DPRC connection
        // state, not MAC link state (DPMAC-I5): it must not be read here.
        let obs = observe(
            &[Probe::Restool(argv(&["dpmac", "info", "dpmac.4"]))],
            &["dpmac version: 4.5\nendpoint: dpni.5, link is up\n".to_owned()],
            "dpmac.4",
        )
        .unwrap();
        assert_eq!(obs.link_up, None);
    }

    /// The suite's whole point: connecting two dpcis with nothing enabled
    /// must expect the link *down* — and a board that says otherwise must
    /// fail the step, not slip through.
    #[test]
    fn connect_carries_the_link_expectation_for_dpci() {
        let dpci = |num| ObjRef {
            fam: Family::Dpci,
            num,
        };
        let ep = |o| EndpointRef { obj: o, port: 0 };

        let mut pre = state(None);
        pre.objs
            .insert(dpci(0), obj(Some(dprc1()), false, BindView::Unbound));
        pre.objs
            .insert(dpci(1), obj(Some(dprc1()), false, BindView::Unbound));
        let mut post = pre.clone();
        post.edges.insert((ep(dpci(0)), ep(dpci(1))));

        let connect = ModelAction::ConnectEdge {
            a: ep(dpci(0)),
            b: ep(dpci(1)),
        };
        let e = expect(&connect, &pre, &post).unwrap().unwrap();
        assert_eq!(e.link_up, Some(false));

        // A board reporting the link up refutes DPCI-I5; the step fails.
        let names = Binding::seed(&pre);
        let v = judge(
            &e,
            &Observed {
                endpoint: Some(Some("dpci.1".to_owned())),
                link_up: Some(true),
                ..Observed::default()
            },
            &names,
            ExitEvidence { ok: true },
        )
        .unwrap();
        assert!(!v.pass);
        assert_eq!(
            v.mismatches,
            vec!["link_up: expected false, read back true"]
        );

        // A dpmac endpoint has no predictable link status, so the
        // expectation stays silent rather than assert an unobservable.
        let dpmac = ObjRef {
            fam: Family::Dpmac,
            num: 7,
        };
        let connect = ModelAction::ConnectEdge {
            a: ep(dpmac),
            b: ep(dpci(0)),
        };
        let e = expect(&connect, &pre, &post).unwrap().unwrap();
        assert_eq!(e.link_up, None);
    }

    /// A bind step expects whatever the model's post-state says: a
    /// family the reference pair cannot hot-bind (ADR-0008) must be
    /// expected *unbound*, or the suite scores a conforming board wrong.
    #[test]
    fn bind_expectation_follows_the_model_not_the_action() {
        let bind = ModelAction::KernelBind { obj: dpni(100) };
        let pre = state(Some((100, true)));

        let mut post = pre.clone();
        post.objs.get_mut(&dpni(100)).unwrap().bind = BindView::Kernel;
        let e = expect(&bind, &pre, &post).unwrap().unwrap();
        assert_eq!(e.driver_bound, Some(true));

        // The probe ran and did not take: state unchanged.
        let e = expect(&bind, &pre, &pre).unwrap().unwrap();
        assert_eq!(e.driver_bound, Some(false));
    }
}
