//! The cells and lines of a plan, of a run and of the board's facts, each one type with one
//! written form (nested-cli task 3.2; nested-cli design D5).
//!
//! Each type states its table form in ABNF and is written by its `Value::cell`, or by its
//! `Value::show` for a line. In JSON each type is its parts, never its cell text
//! (nested-cli design D6).

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::PathBuf;

use dpaa2_api::contract::McFirmwareVersion;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{Lifecycle, MacAddr, ObjectRef};
use dpaa2_api::core::types::{ConstructName, TenantName};
use dpaa2_api::families::dpdmux;
use dpaa2_api::families::dpmac::{Arbitration, CarrierReading, EthIf, LinkType, MacRelation};
use dpaa2_api::families::dpni::{LinkState, OptionMask};
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::dpseci;
use dpaa2_api::families::dpsw::{IfLinkState, ObservedOpts};
use dpaa2_api::families::pool_lifecycle::{PoolMembership, RawDriver};
use dpaa2_api::plan::Class;
use dpaa2_api::plan::dprc::PruneBucket;
use serde::ser::{SerializeStruct, Serializer};

use super::color::{BOLD, Tone, paint};
use super::{Value, table};

/// A cell that may not apply: `-` in a table, `null` in JSON.
///
/// `maybe = value / "-"`
#[derive(serde::Serialize, Clone, PartialEq, Eq, Debug)]
#[serde(transparent)]
pub struct Maybe<T>(pub Option<T>);

impl<T: Value> Value for Maybe<T> {
    fn cell(&self) -> String {
        self.0.as_ref().map_or_else(|| "-".to_owned(), Value::cell)
    }

    fn tone(&self) -> Tone {
        self.0.as_ref().map_or(Tone::Plain, Value::tone)
    }
}

/// A construct name as written in the intent and on the board.
///
/// `label = 1*VCHAR`
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Label(pub ConstructName);

impl Value for Label {
    fn cell(&self) -> String {
        self.0.as_str().to_owned()
    }
}

impl serde::Serialize for Label {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0.as_str())
    }
}

/// The disruption class of a change, in the library's words.
///
/// `class = "hitless" / "boundary" / "disruptive"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Disruption(pub Class);

impl Value for Disruption {
    fn cell(&self) -> String {
        self.0.to_string()
    }
}

impl serde::Serialize for Disruption {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&self.0)
    }
}

/// What a change does to its object.
///
/// `action = "create" / "destroy" / "connect" / "disconnect" / "bind" / "unbind" / "config" /
/// "plug" / "assign" / "unassign"`
#[derive(serde::Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// The object is made.
    Create,
    /// The object is removed.
    Destroy,
    /// The object is wired to its peer.
    Connect,
    /// The object is unwired from its peer.
    Disconnect,
    /// A kernel driver takes the object.
    Bind,
    /// A kernel driver lets the object go.
    Unbind,
    /// A setting of the object is written.
    Config,
    /// The object is placed in its container.
    Plug,
    /// The object is assigned to a container.
    Assign,
    /// The object is taken out of a container.
    Unassign,
}

impl Value for Action {
    fn cell(&self) -> String {
        match self {
            Self::Create => "create",
            Self::Destroy => "destroy",
            Self::Connect => "connect",
            Self::Disconnect => "disconnect",
            Self::Bind => "bind",
            Self::Unbind => "unbind",
            Self::Config => "config",
            Self::Plug => "plug",
            Self::Assign => "assign",
            Self::Unassign => "unassign",
        }
        .to_owned()
    }
}

/// One object: by its family, label and, for one of its interfaces, the interface number when
/// the run makes it; by its board id when the board already holds it; by its family alone for
/// objects of a pool the data counts but does not name. A planned object is written with its
/// tenant in front only when [`qualify_on_clash`] asks for it.
///
/// `object = [ tenant ":" ] family "/" label [ "." interface ] / board-id [ "." interface ] /
/// family`, where `board-id = family "." 1*DIGIT`
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ObjectName {
    /// An object the run makes, named as the intent names it.
    Planned {
        /// The object's family.
        family: Family,
        /// The object's label.
        label: ConstructName,
        /// The interface meant, when the cell names one.
        interface: Option<u32>,
        /// The tenant it belongs to, when the data states it.
        tenant: Option<TenantName>,
        /// Whether the cell writes the tenant in front.
        qualified: bool,
    },
    /// An object the board already holds.
    Existing {
        /// The object's family.
        family: Family,
        /// Its board id, as `family.N`.
        id: String,
        /// The interface meant, when the cell names one.
        interface: Option<u32>,
    },
    /// Objects of a family, counted but not named.
    Unnamed {
        /// The objects' family.
        family: Family,
    },
}

impl ObjectName {
    /// The planned object of `family` labelled `label`, no interface meant.
    #[must_use]
    pub fn planned(family: Family, label: ConstructName) -> Self {
        Self::Planned {
            family,
            label,
            interface: None,
            tenant: None,
            qualified: false,
        }
    }

    /// The same object, stated to belong to `tenant`; existing and unnamed objects are left as
    /// they are.
    #[must_use]
    pub fn of_tenant(self, owner: TenantName) -> Self {
        match self {
            Self::Planned {
                family,
                label,
                interface,
                qualified,
                ..
            } => Self::Planned {
                family,
                label,
                interface,
                tenant: Some(owner),
                qualified,
            },
            other => other,
        }
    }

    /// The object the board holds as `id`.
    #[must_use]
    pub fn existing(family: Family, id: impl std::fmt::Display) -> Self {
        Self::Existing {
            family,
            id: id.to_string(),
            interface: None,
        }
    }

    /// The same object, meaning its interface `number`; an unnamed family is left as it is.
    #[must_use]
    pub fn with_interface(mut self, number: u32) -> Self {
        if let Self::Planned { interface, .. } | Self::Existing { interface, .. } = &mut self {
            *interface = Some(number);
        }
        self
    }
}

impl Value for ObjectName {
    fn cell(&self) -> String {
        match self {
            Self::Planned {
                family,
                label,
                interface,
                tenant,
                qualified,
            } => {
                let interface = interface
                    .map(|interface| format!(".{interface}"))
                    .unwrap_or_default();
                let tenant = match tenant {
                    Some(tenant) if *qualified => format!("{}:", tenant.as_str()),
                    _ => String::new(),
                };
                format!("{tenant}{}/{}{interface}", family.as_str(), label.as_str())
            }
            Self::Existing { id, interface, .. } => match interface {
                Some(interface) => format!("{id}.{interface}"),
                None => id.clone(),
            },
            Self::Unnamed { family } => family.as_str().to_owned(),
        }
    }
}

impl serde::Serialize for ObjectName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (family, label, interface, id, tenant) = match self {
            Self::Planned {
                family,
                label,
                interface,
                tenant,
                ..
            } => (
                family,
                Some(label.as_str()),
                *interface,
                None,
                tenant.as_ref().map(TenantName::as_str),
            ),
            Self::Existing {
                family,
                id,
                interface,
            } => (family, None, *interface, Some(id.as_str()), None),
            Self::Unnamed { family } => (family, None, None, None, None),
        };
        let mut parts = serializer.serialize_struct("ObjectName", 5)?;
        parts.serialize_field("tenant", &tenant)?;
        parts.serialize_field("family", family.as_str())?;
        parts.serialize_field("label", &label)?;
        parts.serialize_field("interface", &interface)?;
        parts.serialize_field("id", &id)?;
        parts.end()
    }
}

/// Writes `object` and `peer` with their tenants in front when they would read the same and the
/// data states both tenants; any other pair is left as it is.
pub fn qualify_on_clash(object: &mut ObjectName, peer: &mut ObjectName) {
    let stated = |name: &ObjectName| {
        matches!(
            name,
            ObjectName::Planned {
                tenant: Some(_),
                ..
            }
        )
    };
    if object.cell() != peer.cell() || !stated(object) || !stated(peer) {
        return;
    }
    for name in [object, peer] {
        if let ObjectName::Planned { qualified, .. } = name {
            *qualified = true;
        }
    }
}

/// A MAC address in canonical colon form.
///
/// `mac = 2HEXDIG 5( ":" 2HEXDIG )`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MacAddress(pub MacAddr);

impl Value for MacAddress {
    fn cell(&self) -> String {
        self.0.to_string()
    }
}

impl serde::Serialize for MacAddress {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&self.0)
    }
}

/// The kind of declared construct a change comes from.
#[derive(serde::Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// A port.
    Port,
    /// A link.
    Link,
    /// A tenant.
    Tenant,
    /// A fabric.
    Fabric,
    /// A shared uplink.
    SharedUplink,
}

/// The declared construct a change comes from.
///
/// `from = kind "/" name`, where `kind = "port" / "link" / "tenant" / "fabric" /
/// "shared_uplink"`
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Source {
    /// The kind of construct.
    pub kind: SourceKind,
    /// The construct's name in the intent.
    pub construct: ConstructName,
}

impl Value for Source {
    fn cell(&self) -> String {
        let kind = match self.kind {
            SourceKind::Port => "port",
            SourceKind::Link => "link",
            SourceKind::Tenant => "tenant",
            SourceKind::Fabric => "fabric",
            SourceKind::SharedUplink => "shared_uplink",
        };
        format!("{kind}/{}", self.construct.as_str())
    }
}

impl serde::Serialize for Source {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut parts = serializer.serialize_struct("Source", 2)?;
        parts.serialize_field("kind", &self.kind)?;
        parts.serialize_field("construct", self.construct.as_str())?;
        parts.end()
    }
}

/// One declared value that sized an object.
#[derive(serde::Serialize, Clone, PartialEq, Eq, Debug)]
pub struct Input {
    /// What the value counts.
    pub key: String,
    /// The value.
    pub value: i64,
    /// Whether the value stands on a board measurement.
    pub measured: bool,
}

/// The declared values that sized an object.
///
/// `inputs = key "=" number *( "," key "=" number ) / "-"` with
/// `number = 1*DIGIT [ " (unmeasured)" ]`
#[derive(serde::Serialize, Clone, PartialEq, Eq, Debug)]
#[serde(transparent)]
pub struct Inputs(pub Vec<Input>);

impl Value for Inputs {
    fn cell(&self) -> String {
        if self.0.is_empty() {
            return "-".to_owned();
        }
        self.0
            .iter()
            .map(|input| {
                let mark = if input.measured { "" } else { " (unmeasured)" };
                format!("{}={}{mark}", input.key, input.value)
            })
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// A container: the board id of one that exists, else the label it will be created with.
///
/// `container = "dprc." 1*DIGIT / "dprc/" label`
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ContainerName {
    /// The board id, when the container exists.
    pub id: Option<String>,
    /// The container's label, when it has one.
    pub label: Option<ConstructName>,
}

impl Value for ContainerName {
    fn cell(&self) -> String {
        match (&self.id, &self.label) {
            (Some(id), _) => id.clone(),
            (None, Some(label)) => format!("dprc/{}", label.as_str()),
            (None, None) => "unknown".to_owned(),
        }
    }
}

impl serde::Serialize for ContainerName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut parts = serializer.serialize_struct("ContainerName", 2)?;
        parts.serialize_field("id", &self.id)?;
        parts.serialize_field("label", &self.label.as_ref().map(ConstructName::as_str))?;
        parts.end()
    }
}

/// An amount the board gives, or `unknown` when it gives none.
///
/// `amount = 1*DIGIT / "unknown"`
#[derive(serde::Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(transparent)]
pub struct Amount(pub Option<i64>);

impl Value for Amount {
    fn cell(&self) -> String {
        self.0
            .map_or_else(|| "unknown".to_owned(), |amount| amount.to_string())
    }

    fn numeric(&self) -> bool {
        true
    }
}

/// What a budget belongs to: one container, or the whole board.
///
/// `scope = "board" / container`
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Scope {
    /// A budget the whole board shares.
    Board,
    /// A budget of one container.
    Container(ContainerName),
}

impl Value for Scope {
    fn cell(&self) -> String {
        match self {
            Self::Board => "board".to_owned(),
            Self::Container(container) => container.cell(),
        }
    }
}

impl serde::Serialize for Scope {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let container = match self {
            Self::Board => None,
            Self::Container(container) => Some(container),
        };
        let mut parts = serializer.serialize_struct("Scope", 2)?;
        parts.serialize_field("board", &container.is_none())?;
        parts.serialize_field("container", &container)?;
        parts.end()
    }
}

/// How one budget judges what the run needs from it.
///
/// `verdict = "fits" / "refused" / "not-judged"`
#[derive(serde::Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// The need fits the free amount.
    #[serde(rename = "fits")]
    Fits,
    /// The need is above the free amount.
    #[serde(rename = "refused")]
    Refused,
    /// The board gives no free amount to judge against.
    #[serde(rename = "not-judged")]
    NotJudged,
}

impl Value for Verdict {
    fn cell(&self) -> String {
        match self {
            Self::Fits => "fits",
            Self::Refused => "refused",
            Self::NotJudged => "not-judged",
        }
        .to_owned()
    }
}

/// Whether every budget admits the run.
///
/// `admission = "admitted" / "refused"`
#[derive(serde::Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Admission {
    /// Every judged budget fits.
    #[serde(rename = "admitted")]
    Admitted,
    /// At least one budget refuses.
    #[serde(rename = "refused")]
    Refused,
}

impl Value for Admission {
    fn cell(&self) -> String {
        match self {
            Self::Admitted => "admitted",
            Self::Refused => "refused",
        }
        .to_owned()
    }
}

/// What an undeclared container is, by how far it matches the containers the tool makes.
///
/// `prune-kind = "candidate" / "partial-candidate" / "report-only"`
#[derive(serde::Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum PruneKind {
    /// Labelled, and shaped as the tool makes its containers.
    #[serde(rename = "candidate")]
    Candidate,
    /// Labelled, but shaped otherwise in part.
    #[serde(rename = "partial-candidate")]
    PartialCandidate,
    /// Unlabelled: the tool never touches it.
    #[serde(rename = "report-only")]
    ReportOnly,
}

impl From<PruneBucket> for PruneKind {
    fn from(bucket: PruneBucket) -> Self {
        match bucket {
            PruneBucket::PruneCandidateFull => Self::Candidate,
            PruneBucket::PruneCandidatePartial => Self::PartialCandidate,
            PruneBucket::ReportOnly | PruneBucket::Converged => Self::ReportOnly,
        }
    }
}

impl Value for PruneKind {
    fn cell(&self) -> String {
        match self {
            Self::Candidate => "candidate",
            Self::PartialCandidate => "partial-candidate",
            Self::ReportOnly => "report-only",
        }
        .to_owned()
    }
}

/// What the run does with an undeclared container.
///
/// `disposition = "destroy" / "kept" / "untouched"`
#[derive(serde::Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Disposition {
    /// Torn down, when pruning is asked and disruption allowed.
    #[serde(rename = "destroy")]
    Destroy,
    /// A candidate left standing because pruning was not asked.
    #[serde(rename = "kept")]
    Kept,
    /// Never touched.
    #[serde(rename = "untouched")]
    Untouched,
}

impl Value for Disposition {
    fn cell(&self) -> String {
        match self {
            Self::Destroy => "destroy",
            Self::Kept => "kept",
            Self::Untouched => "untouched",
        }
        .to_owned()
    }
}

/// The plan's first line: the worst class the plan's passes judge.
///
/// `headline = "plan: " class`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Headline {
    /// The worst class the plan's passes judge.
    pub worst: Class,
}

impl Value for Headline {
    fn cell(&self) -> String {
        self.worst.to_string()
    }

    /// The headline is its own line; the field's key is not written.
    fn show(&self, _key: &str, depth: usize, color: bool, out: &mut String) {
        table::line(out, depth, "plan", &self.cell(), Tone::Plain, color);
    }
}

impl serde::Serialize for Headline {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut parts = serializer.serialize_struct("Headline", 1)?;
        parts.serialize_field("worst", &Disruption(self.worst))?;
        parts.end()
    }
}

/// The line that heads one tenant's objects.
///
/// `tenant-heading = tenant " in " container`
#[derive(Debug)]
pub struct TenantHeading<'a> {
    /// The tenant's name.
    pub tenant: &'a str,
    /// The container its objects live in.
    pub container: &'a ContainerName,
}

impl Value for TenantHeading<'_> {
    fn cell(&self) -> String {
        format!("{} in {}", self.tenant, self.container.cell())
    }

    /// The heading is its own line; the key is not written.
    fn show(&self, _key: &str, depth: usize, _color: bool, out: &mut String) {
        table::text(out, depth, &self.cell());
    }
}

/// What became of an act a failed run leaves on the board.
///
/// `state = "clean-on-reboot" / "not-reversed" / "standing"`
#[derive(serde::Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum RemainingState {
    /// Grow-only capacity no undo reclaims while the board runs; a reboot clears it.
    #[serde(rename = "clean-on-reboot")]
    CleanOnReboot,
    /// Its undo failed; the next run judges it afresh.
    #[serde(rename = "not-reversed")]
    NotReversed,
    /// Left as the run made it, because the run did not unwind.
    #[serde(rename = "standing")]
    Standing,
}

impl Value for RemainingState {
    fn cell(&self) -> String {
        match self {
            Self::CleanOnReboot => "clean-on-reboot",
            Self::NotReversed => "not-reversed",
            Self::Standing => "standing",
        }
        .to_owned()
    }
}

/// The name the kernel gives a network interface.
///
/// `interface-name = 1*VCHAR`
#[derive(serde::Serialize, Clone, PartialEq, Eq, Debug)]
#[serde(transparent)]
pub struct InterfaceName(pub String);

impl Value for InterfaceName {
    fn cell(&self) -> String {
        self.0.clone()
    }
}

/// A reading of something that may exist only once the board converges: its value, `new` while
/// the object that carries it is not made yet, or `unknown` when the object exists and the value
/// cannot be read; `null` in JSON for both (nested-cli task 4.2).
///
/// `reading = value / "new" / "unknown"`
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Reading<T> {
    /// The value read.
    Value(T),
    /// The object is not made yet.
    New,
    /// The object exists and the value cannot be read.
    Unknown,
}

impl<T> Reading<T> {
    /// `value` when it was read; else `new` when its object does not `exist` yet, `unknown` when
    /// it does.
    pub fn of(value: Option<T>, exist: bool) -> Self {
        match (value, exist) {
            (Some(value), _) => Self::Value(value),
            (None, false) => Self::New,
            (None, true) => Self::Unknown,
        }
    }
}

impl<T: Value> Value for Reading<T> {
    fn cell(&self) -> String {
        match self {
            Self::Value(value) => value.cell(),
            Self::New => "new".to_owned(),
            Self::Unknown => "unknown".to_owned(),
        }
    }

    fn tone(&self) -> Tone {
        match self {
            Self::Value(value) => value.tone(),
            Self::New | Self::Unknown => Tone::Plain,
        }
    }
}

impl<T: serde::Serialize> serde::Serialize for Reading<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Value(value) => value.serialize(serializer),
            Self::New | Self::Unknown => serializer.serialize_none(),
        }
    }
}

/// A path on the host's filesystem; a byte the table cannot print reads `?`.
///
/// `file-path = 1*( VCHAR / SP )`
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FilePath(pub PathBuf);

impl Value for FilePath {
    fn cell(&self) -> String {
        self.0.display().to_string()
    }
}

impl serde::Serialize for FilePath {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&self.0.display())
    }
}

/// Text in the library's own words, which may hold spaces; only a row's last column carries
/// it, so it runs to the end of the line.
///
/// `free-text = *( VCHAR / SP )`
#[derive(serde::Serialize, Clone, PartialEq, Eq, Debug)]
#[serde(transparent)]
pub struct FreeText(pub String);

impl Value for FreeText {
    fn cell(&self) -> String {
        self.0.clone()
    }
}

/// A command the operator runs to finish what a report shows pending; in JSON its words.
///
/// `command = rename-with / rebind-with` with
/// `rename-with = "dpaa2ctl systemd service apply"` and
/// `rebind-with = "dpaa2ctl intent apply --allow=disruptive"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CommandLine(&'static [&'static str]);

impl CommandLine {
    /// Renames a port's kernel interface to its declared name.
    pub const RENAME: Self = Self(&["dpaa2ctl", "systemd", "service", "apply"]);
    /// Rebinds a container so the kernel sees the objects created in it.
    pub const REBIND: Self = Self(&["dpaa2ctl", "intent", "apply", "--allow=disruptive"]);
}

impl Value for CommandLine {
    fn cell(&self) -> String {
        self.0.join(" ")
    }
}

impl serde::Serialize for CommandLine {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// Whether the board matches the intent, as the library judges it.
///
/// `status = "converged" / "diverged"`
#[derive(serde::Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum BoardStatus {
    /// The board matches the intent.
    Converged,
    /// A run would still change the board, or it holds a value the intent asserts otherwise.
    Diverged,
}

impl Value for BoardStatus {
    fn cell(&self) -> String {
        match self {
            Self::Converged => "converged",
            Self::Diverged => "diverged",
        }
        .to_owned()
    }

    fn tone(&self) -> Tone {
        match self {
            Self::Converged => Tone::Good,
            Self::Diverged => Tone::Pending,
        }
    }
}

/// How far a port's dpni has come, in the library's lifecycle.
///
/// `port-state = "absent" / "created" / "connected" / "bound"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PortState(pub Lifecycle);

impl Value for PortState {
    fn cell(&self) -> String {
        match self.0 {
            Lifecycle::Absent => "absent",
            Lifecycle::Created => "created",
            Lifecycle::Connected => "connected",
            Lifecycle::Bound => "bound",
        }
        .to_owned()
    }
}

impl serde::Serialize for PortState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.cell())
    }
}

/// The first line of a converged run. It carries nothing JSON needs: the document's kind says
/// the run converged.
///
/// `apply-headline = "apply: converged"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ConvergedHeadline;

impl Value for ConvergedHeadline {
    fn cell(&self) -> String {
        "converged".to_owned()
    }

    /// The headline is its own line; the field's key is not written.
    fn show(&self, _key: &str, depth: usize, color: bool, out: &mut String) {
        table::line(out, depth, "apply", &self.cell(), Tone::Plain, color);
    }
}

/// A Management Complex firmware version; in JSON its three numbers.
///
/// `version = 1*DIGIT "." 1*DIGIT "." 1*DIGIT`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FirmwareVersion(pub McFirmwareVersion);

impl Value for FirmwareVersion {
    fn cell(&self) -> String {
        self.0.to_string()
    }
}

impl serde::Serialize for FirmwareVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut parts = serializer.serialize_struct("FirmwareVersion", 3)?;
        parts.serialize_field("major", &self.0.major)?;
        parts.serialize_field("minor", &self.0.minor)?;
        parts.serialize_field("revision", &self.0.revision)?;
        parts.end()
    }
}

/// How far a child container has come, in the library's lifecycle.
///
/// `container-state = "declared" / "created" / "populated" / "plugged" / "locked" /
/// "emptied" / "destroyed"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DprcState(pub ContainerState);

impl Value for DprcState {
    fn cell(&self) -> String {
        match self.0 {
            ContainerState::Declared => "declared",
            ContainerState::Created => "created",
            ContainerState::Populated => "populated",
            ContainerState::Plugged(_) => "plugged",
            ContainerState::Locked => "locked",
            ContainerState::Emptied => "emptied",
            ContainerState::Destroyed => "destroyed",
        }
        .to_owned()
    }

    fn tone(&self) -> Tone {
        match self.0 {
            ContainerState::Plugged(_) => Tone::Good,
            ContainerState::Locked | ContainerState::Emptied => Tone::Pending,
            ContainerState::Destroyed => Tone::Bad,
            ContainerState::Declared | ContainerState::Created | ContainerState::Populated => {
                Tone::Plain
            }
        }
    }
}

impl serde::Serialize for DprcState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.cell())
    }
}

/// Whether a dpni is connected to a peer, as its container reports.
///
/// `connection = "connected" / "disconnected"`
#[derive(serde::Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Connection {
    /// The dpni has a peer.
    Connected,
    /// The dpni has no peer.
    Disconnected,
}

impl Value for Connection {
    fn cell(&self) -> String {
        match self {
            Self::Connected => "connected",
            Self::Disconnected => "disconnected",
        }
        .to_owned()
    }
}

/// Whether a dpni's link is up.
///
/// `link = "up" / "down"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Link(pub LinkState);

impl Value for Link {
    fn cell(&self) -> String {
        match self.0 {
            LinkState::Up => "up",
            LinkState::Down => "down",
        }
        .to_owned()
    }

    fn tone(&self) -> Tone {
        match self.0 {
            LinkState::Up => Tone::Good,
            LinkState::Down => Tone::Bad,
        }
    }
}

impl serde::Serialize for Link {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.cell())
    }
}

/// An object's options: each named option in lower snake case, then each raw bit by its value;
/// in JSON a list of strings.
///
/// `options = option *( "," option ) / "-"`, where `option = 1*( LOWER / DIGIT / "_" ) /
/// "0x" 1*HEXDIG`
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ObjectOptions(Vec<String>);

impl ObjectOptions {
    /// A dpni's options, in the mask's order.
    #[must_use]
    pub fn dpni(mask: &OptionMask) -> Self {
        Self::of(
            mask.flags().iter().map(|flag| flag.name()),
            mask.escapes().iter().map(|escape| escape.raw_value()),
        )
    }

    /// A dpseci's options, in the mask's order.
    #[must_use]
    pub fn dpseci(mask: &dpseci::OptionMask) -> Self {
        Self::of(
            mask.flags().iter().map(|flag| flag.name()),
            mask.escapes().iter().map(|escape| escape.raw_value()),
        )
    }

    /// A dpsw's options, in the observation's order.
    #[must_use]
    pub fn dpsw(observed: &ObservedOpts) -> Self {
        Self::of(
            observed.named().iter().map(|flag| flag.name()),
            observed.escapes().iter().map(|escape| escape.raw_value()),
        )
    }

    /// A dpdmux's options, in the observation's order.
    #[must_use]
    pub fn dpdmux(observed: &dpdmux::ObservedOpts) -> Self {
        Self::of(
            observed.named().iter().map(|flag| flag.name()),
            observed.escapes().iter().map(|escape| escape.raw_value()),
        )
    }

    /// The `named` options, from the library's variant names, then the `raw` bits.
    fn of(
        named: impl Iterator<Item = &'static str>,
        raw: impl Iterator<Item = impl std::fmt::LowerHex>,
    ) -> Self {
        Self(
            named
                .map(snake_case)
                .chain(raw.map(|bits| format!("{bits:#x}")))
                .collect(),
        )
    }
}

/// A library variant name, such as `PerFdb`, in lower snake case, such as `per_fdb`.
#[must_use]
pub fn snake_case(variant: &str) -> String {
    let mut word = String::new();
    for (place, letter) in variant.chars().enumerate() {
        if letter.is_ascii_uppercase() && place > 0 {
            word.push('_');
        }
        word.push(letter.to_ascii_lowercase());
    }
    word
}

impl Value for ObjectOptions {
    fn cell(&self) -> String {
        if self.0.is_empty() {
            "-".to_owned()
        } else {
            self.0.join(",")
        }
    }
}

impl serde::Serialize for ObjectOptions {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(&self.0)
    }
}

/// The link state of a switch interface, as the library types it.
///
/// `switch-link = "up" / "down" / "n/a"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SwitchLink(pub IfLinkState);

impl Value for SwitchLink {
    fn cell(&self) -> String {
        match self.0 {
            IfLinkState::Up => "up",
            IfLinkState::Down => "down",
            IfLinkState::NotApplicable => "n/a",
        }
        .to_owned()
    }

    fn tone(&self) -> Tone {
        match self.0 {
            IfLinkState::Up => Tone::Good,
            IfLinkState::Down => Tone::Bad,
            IfLinkState::NotApplicable => Tone::Plain,
        }
    }
}

impl serde::Serialize for SwitchLink {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.cell())
    }
}

/// Whether a switch interface drops frames past a threshold; in JSON its three parts, the
/// units in lower case.
///
/// `taildrop = "enabled" / "disabled"`
#[derive(serde::Serialize, Clone, PartialEq, Eq, Debug)]
pub struct Taildrop {
    /// Whether taildrop is on.
    pub enabled: bool,
    /// The threshold, in `units`.
    pub threshold: u32,
    /// The units of the threshold, in lower case.
    pub units: String,
}

impl Value for Taildrop {
    fn cell(&self) -> String {
        if self.enabled { "enabled" } else { "disabled" }.to_owned()
    }
}

/// A dpseci's per-queue transmit priorities; in JSON a list of numbers.
///
/// `priorities = 1*DIGIT *( "," 1*DIGIT ) / "-"`
#[derive(serde::Serialize, Clone, PartialEq, Eq, Debug)]
#[serde(transparent)]
pub struct Priorities(pub Vec<u8>);

impl Value for Priorities {
    fn cell(&self) -> String {
        if self.0.is_empty() {
            return "-".to_owned();
        }
        self.0
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// An object's API version; in JSON its two numbers.
///
/// `api-version = 1*DIGIT "." 1*DIGIT`
#[derive(serde::Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct ApiVersion {
    /// The major version.
    pub major: u16,
    /// The minor version.
    pub minor: u16,
}

impl Value for ApiVersion {
    fn cell(&self) -> String {
        format!("{}.{}", self.major, self.minor)
    }
}

/// The kernel driver bound to an object, verbatim.
///
/// `driver = 1*VCHAR`
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Driver(pub RawDriver);

impl Value for Driver {
    fn cell(&self) -> String {
        self.0.as_str().to_owned()
    }
}

impl serde::Serialize for Driver {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0.as_str())
    }
}

/// How a MAC port meets its line, as the board reports it.
///
/// `link-type = "phy" / "fixed" / "backplane"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DpmacLinkType(pub LinkType);

impl Value for DpmacLinkType {
    fn cell(&self) -> String {
        match self.0 {
            LinkType::PhyManaged => "phy",
            LinkType::Fixed => "fixed",
            LinkType::Backplane => "backplane",
        }
        .to_owned()
    }
}

impl serde::Serialize for DpmacLinkType {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.cell())
    }
}

/// The ethernet interface protocol of a MAC port, in the library's words.
///
/// `eth-if = "usxgmii" / "other_serdes_protocol"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct EthernetInterface(pub EthIf);

impl Value for EthernetInterface {
    fn cell(&self) -> String {
        match self.0 {
            EthIf::Usxgmii => "usxgmii",
            EthIf::OtherSerdesProtocol => "other_serdes_protocol",
        }
        .to_owned()
    }
}

impl serde::Serialize for EthernetInterface {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.cell())
    }
}

/// Who owns a MAC port, as the library judges it.
///
/// `arbitration = "offered" / "kernel-owned" / "remote-owned"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PortArbitration(pub Arbitration);

impl Value for PortArbitration {
    fn cell(&self) -> String {
        match self.0 {
            Arbitration::Offered => "offered",
            Arbitration::KernelOwned => "kernel-owned",
            Arbitration::RemoteOwned => "remote-owned",
        }
        .to_owned()
    }
}

impl serde::Serialize for PortArbitration {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.cell())
    }
}

/// How the MAC of a port's dpni relates to the port, as the library judges it.
///
/// `mac-relation = "inherited" / "overridden" / "pending" / "mismatched"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PortMacRelation(pub MacRelation);

impl Value for PortMacRelation {
    fn cell(&self) -> String {
        match self.0 {
            MacRelation::Inherited => "inherited",
            MacRelation::Overridden => "overridden",
            MacRelation::Pending => "pending",
            MacRelation::Mismatched { .. } => "mismatched",
        }
        .to_owned()
    }
}

impl serde::Serialize for PortMacRelation {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.cell())
    }
}

/// Whose a pool object is, as the library judges its label against the names the intent
/// declares.
///
/// `custody = "managed" / "dpl-born" / "foreign"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Custody(pub PoolMembership);

impl Value for Custody {
    fn cell(&self) -> String {
        match self.0 {
            PoolMembership::Managed => "managed",
            PoolMembership::DplBorn => "dpl-born",
            PoolMembership::Foreign => "foreign",
        }
        .to_owned()
    }
}

impl serde::Serialize for Custody {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.cell())
    }
}

/// The carrier of a MAC port's link; `driverless` where no interface carries it, never `down`.
///
/// `carrier = "up" / "down" / "driverless"`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Carrier(pub CarrierReading);

impl Value for Carrier {
    fn cell(&self) -> String {
        match self.0 {
            CarrierReading::Up => "up",
            CarrierReading::Down => "down",
            CarrierReading::NoObservable => "driverless",
        }
        .to_owned()
    }

    fn tone(&self) -> Tone {
        match self.0 {
            CarrierReading::Up => Tone::Good,
            CarrierReading::Down => Tone::Bad,
            CarrierReading::NoObservable => Tone::Plain,
        }
    }
}

impl serde::Serialize for Carrier {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.cell())
    }
}

/// One object a container holds, and whether it is plugged.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HeldObject {
    /// The object.
    pub object: ObjectRef,
    /// Whether the object is handed to a driver.
    pub plugged: bool,
}

impl serde::Serialize for HeldObject {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut parts = serializer.serialize_struct("HeldObject", 3)?;
        parts.serialize_field("family", self.object.family().as_str())?;
        parts.serialize_field("id", &self.object.to_string())?;
        parts.serialize_field("plugged", &self.plugged)?;
        parts.end()
    }
}

/// One container and the objects it holds, written as one block of lines:
///
/// ```abnf
/// blocks      = 1*block
/// block       = head *family-line [unplugged]     ; a container with no object has no family-line
/// head        = index ": " object ["@" object] ": <" [flags] "> " *(pair SP) "objects " count LF
/// flags       = flag *("," flag)                   ; ROOT / SPAWN / ALLOC / OBJ_CREATE / TOPOLOGY_CHANGES
/// pair        = ("label" / "state") SP word
/// family-line = 4SP family 1*SP count 1*SP run *(SP run) LF
/// run         = object ["-" 1*DIGIT]               ; dpbp.0-11 = neighbouring ordinals 0..=11
/// unplugged   = 4SP "unplugged" 1*SP object *(SP object) LF
/// ```
///
/// The root carries `ROOT` alone and no pair; a child names its holder after `@`, and its flags
/// are its options that are set. Family lines go in family order, their columns aligned.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ContainerBlock {
    /// The block's place in the list, from 1.
    pub index: usize,
    /// The container's board id.
    pub container: String,
    /// The container that holds it; `None` for the root.
    pub holder: Option<String>,
    /// The observed options; `None` for the root, which observes none.
    pub options: Option<Options>,
    /// The observed label; `None` for the root and for an empty label.
    pub label: Option<ConstructName>,
    /// The observed state; `None` for the root.
    pub state: Option<DprcState>,
    /// Every object the container holds.
    pub objects: Vec<HeldObject>,
}

impl ContainerBlock {
    /// Appends the block's lines, the identity bold, the state in its tone and the unplugged
    /// line yellow when `color` is on.
    pub fn write(&self, color: bool, out: &mut String) {
        let identity = match &self.holder {
            Some(holder) => format!("{}@{holder}", self.container),
            None => self.container.clone(),
        };
        let flags = match self.options {
            None => "ROOT".to_owned(),
            Some(options) => [
                (options.spawn, "SPAWN"),
                (options.alloc, "ALLOC"),
                (options.obj_create, "OBJ_CREATE"),
                (options.topology_changes, "TOPOLOGY_CHANGES"),
            ]
            .iter()
            .filter(|(set, _)| *set)
            .map(|(_, flag)| *flag)
            .collect::<Vec<_>>()
            .join(","),
        };
        let mut head = format!(
            "{}: {}: <{flags}> ",
            self.index,
            paint(&table::printable(&identity), BOLD, color)
        );
        if let Some(label) = &self.label {
            let _ = write!(head, "label {} ", table::printable(label.as_str()));
        }
        if let Some(state) = self.state {
            let _ = write!(
                head,
                "state {} ",
                paint(&state.cell(), state.tone().style(), color)
            );
        }
        let _ = writeln!(out, "{head}objects {}", self.objects.len());

        let mut families: BTreeMap<Family, Vec<u32>> = BTreeMap::new();
        for held in &self.objects {
            families
                .entry(held.object.family())
                .or_default()
                .push(held.object.ordinal());
        }
        let family_width = families.keys().map(|f| f.as_str().len()).max().unwrap_or(0);
        let count_width = families
            .values()
            .map(|ordinals| ordinals.len().to_string().len())
            .max()
            .unwrap_or(0);
        for (family, ordinals) in &mut families {
            ordinals.sort_unstable();
            let _ = writeln!(
                out,
                "    {:<family_width$}  {:<count_width$}  {}",
                family.as_str(),
                ordinals.len(),
                runs(*family, ordinals).join(" ")
            );
        }

        let unplugged: Vec<String> = self
            .objects
            .iter()
            .filter(|held| !held.plugged)
            .map(|held| held.object.to_string())
            .collect();
        if !unplugged.is_empty() {
            let line = format!("unplugged  {}", unplugged.join(" "));
            let _ = writeln!(out, "    {}", paint(&line, Tone::Pending.style(), color));
        }
    }
}

/// The sorted `ordinals` of `family` with each stretch of two or more neighbours joined.
fn runs(family: Family, ordinals: &[u32]) -> Vec<String> {
    let mut runs = Vec::new();
    let mut start = 0;
    while start < ordinals.len() {
        let mut end = start;
        while end + 1 < ordinals.len() && ordinals[end + 1] == ordinals[end] + 1 {
            end += 1;
        }
        runs.push(if end > start {
            format!("{family}.{}-{}", ordinals[start], ordinals[end])
        } else {
            format!("{family}.{}", ordinals[start])
        });
        start = end + 1;
    }
    runs
}

/// A child container's options; in JSON one flag per option.
struct OptionBits(Options);

impl serde::Serialize for OptionBits {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut parts = serializer.serialize_struct("Options", 4)?;
        parts.serialize_field("spawn", &self.0.spawn)?;
        parts.serialize_field("alloc", &self.0.alloc)?;
        parts.serialize_field("obj_create", &self.0.obj_create)?;
        parts.serialize_field("topology_changes", &self.0.topology_changes)?;
        parts.end()
    }
}

impl serde::Serialize for ContainerBlock {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let options = self.options.map(OptionBits);
        let mut parts = serializer.serialize_struct("ContainerBlock", 8)?;
        parts.serialize_field("index", &self.index)?;
        parts.serialize_field("container", &self.container)?;
        parts.serialize_field("holder", &self.holder)?;
        parts.serialize_field("root", &self.holder.is_none())?;
        parts.serialize_field("options", &options)?;
        parts.serialize_field("label", &self.label.as_ref().map(ConstructName::as_str))?;
        parts.serialize_field("state", &self.state)?;
        parts.serialize_field("objects", &self.objects)?;
        parts.end()
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::core::family::Family;
    use dpaa2_api::plan::Class;

    use dpaa2_api::core::model::{Lifecycle, MacAddr};

    use dpaa2_api::contract::McFirmwareVersion;
    use dpaa2_api::core::model::ObjectRef;
    use dpaa2_api::families::dpmac::{Arbitration, CarrierReading, EthIf, LinkType, MacRelation};
    use dpaa2_api::families::dpni::{DpniOpt, LinkState, OptionMask, RawEscape};
    use dpaa2_api::families::dprc::{ContainerState, Options, VfioBind};
    use dpaa2_api::families::dpseci;
    use dpaa2_api::families::dpsw::IfLinkState;
    use dpaa2_api::families::pool_lifecycle::PoolMembership;

    use super::{
        Action, Admission, Amount, ApiVersion, BoardStatus, Carrier, CommandLine, Connection,
        ContainerBlock, ContainerName, ConvergedHeadline, Custody, Disposition, Disruption,
        DpmacLinkType, DprcState, Driver, EthernetInterface, FilePath, FirmwareVersion, FreeText,
        Headline, HeldObject, Input, Inputs, InterfaceName, Label, Link, MacAddress, Maybe,
        ObjectName, ObjectOptions, PortArbitration, PortMacRelation, PortState, Priorities,
        PruneKind, Reading, RemainingState, Scope, Source, SourceKind, SwitchLink, Taildrop,
        TenantHeading, Verdict, qualify_on_clash,
    };
    use crate::report::Value;

    fn json(value: &impl serde::Serialize) -> serde_json::Value {
        serde_json::to_value(value).unwrap()
    }

    fn shown(value: &impl Value) -> String {
        let mut out = String::new();
        value.show("ignored", 1, false, &mut out);
        out
    }

    #[test]
    fn maybe_is_a_dash_or_its_value() {
        assert_eq!(Maybe::<u32>(None).cell(), "-");
        assert_eq!(Maybe(Some(1000_u32)).cell(), "1000");
        assert_eq!(json(&Maybe::<u32>(None)), serde_json::Value::Null);
    }

    #[test]
    fn a_reading_is_its_value_new_or_unknown() {
        let read = Reading::Value(InterfaceName("eth1".to_owned()));
        assert_eq!(read.cell(), "eth1");
        assert_eq!(json(&read), "eth1");
        assert_eq!(Reading::of(Some(1_u32), false), Reading::Value(1));
        assert_eq!(Reading::<u32>::of(None, false), Reading::New);
        assert_eq!(Reading::<u32>::of(None, true), Reading::Unknown);
        assert_eq!(Reading::<InterfaceName>::New.cell(), "new");
        assert_eq!(Reading::<InterfaceName>::Unknown.cell(), "unknown");
        assert_eq!(
            json(&Reading::<InterfaceName>::New),
            serde_json::Value::Null
        );
        assert_eq!(
            json(&Reading::<InterfaceName>::Unknown),
            serde_json::Value::Null
        );
    }

    #[test]
    fn a_file_path_is_its_text() {
        let path = FilePath("/run/systemd/network/10-dpaa2-lan0.link".into());
        assert_eq!(path.cell(), "/run/systemd/network/10-dpaa2-lan0.link");
        assert_eq!(json(&path), "/run/systemd/network/10-dpaa2-lan0.link");
    }

    #[test]
    fn a_dpni_reading_is_its_word() {
        assert_eq!(Connection::Disconnected.cell(), "disconnected");
        assert_eq!(json(&Connection::Connected), "connected");
        assert_eq!(Link(LinkState::Up).cell(), "up");
        assert_eq!(json(&Link(LinkState::Down)), "down");
        let driver = Driver("fsl_dpaa2_eth".into());
        assert_eq!(driver.cell(), "fsl_dpaa2_eth");
        assert_eq!(json(&driver), "fsl_dpaa2_eth");
    }

    #[test]
    fn a_switch_reading_is_its_word() {
        assert_eq!(SwitchLink(IfLinkState::Down).cell(), "down");
        assert_eq!(json(&SwitchLink(IfLinkState::Down)), "down");
        let disabled = Taildrop {
            enabled: false,
            threshold: 0,
            units: "frames".to_owned(),
        };
        assert_eq!(disabled.cell(), "disabled");
        assert_eq!(
            json(&disabled),
            serde_json::json!({"enabled": false, "threshold": 0, "units": "frames"})
        );
    }

    #[test]
    fn a_dpmac_reading_is_its_word() {
        assert_eq!(DpmacLinkType(LinkType::PhyManaged).cell(), "phy");
        assert_eq!(json(&DpmacLinkType(LinkType::Backplane)), "backplane");
        assert_eq!(
            json(&EthernetInterface(EthIf::OtherSerdesProtocol)),
            "other_serdes_protocol"
        );
        assert_eq!(
            PortArbitration(Arbitration::KernelOwned).cell(),
            "kernel-owned"
        );
        let mismatched = MacRelation::Mismatched {
            intent_declared: true,
        };
        assert_eq!(json(&PortMacRelation(mismatched)), "mismatched");
        assert_eq!(Carrier(CarrierReading::NoObservable).cell(), "driverless");
        assert_eq!(json(&Carrier(CarrierReading::Down)), "down");
    }

    #[test]
    fn a_custody_is_its_word() {
        assert_eq!(Custody(PoolMembership::Managed).cell(), "managed");
        assert_eq!(json(&Custody(PoolMembership::DplBorn)), "dpl-born");
        assert_eq!(Custody(PoolMembership::Foreign).cell(), "foreign");
    }

    #[test]
    fn dpni_options_are_snake_case_words_then_raw_bits_in_hex() {
        let options = ObjectOptions::dpni(
            &OptionMask::empty()
                .with_flag(DpniOpt::TxFrmRelease)
                .with_flag(DpniOpt::SingleSender)
                .with_escape(RawEscape::PfdrInPeb),
        );
        assert_eq!(options.cell(), "single_sender,tx_frm_release,0x80000000");
        assert_eq!(
            json(&options),
            serde_json::json!(["single_sender", "tx_frm_release", "0x80000000"])
        );
        let none = ObjectOptions::dpni(&OptionMask::empty());
        assert_eq!(none.cell(), "-");
        assert_eq!(json(&none), serde_json::json!([]));
    }

    #[test]
    fn dpseci_readings_are_words_numbers_and_a_version() {
        let options = ObjectOptions::dpseci(
            &dpseci::OptionMask::empty()
                .with_flag(dpseci::DpseciOpt::HasCg)
                .with_escape(dpseci::RawEscape::new(0x4)),
        );
        assert_eq!(options.cell(), "has_cg,0x4");
        assert_eq!(json(&options), serde_json::json!(["has_cg", "0x4"]));
        assert_eq!(Priorities(vec![1, 2]).cell(), "1,2");
        assert_eq!(Priorities(Vec::new()).cell(), "-");
        assert_eq!(json(&Priorities(vec![1, 2])), serde_json::json!([1, 2]));
        let version = ApiVersion { major: 5, minor: 3 };
        assert_eq!(version.cell(), "5.3");
        assert_eq!(
            json(&version),
            serde_json::json!({ "major": 5, "minor": 3 })
        );
    }

    #[test]
    fn a_label_is_its_name() {
        let label = Label("wan0".into());
        assert_eq!(label.cell(), "wan0");
        assert_eq!(json(&label), "wan0");
    }

    #[test]
    fn a_class_is_the_library_word() {
        assert_eq!(Disruption(Class::Disruptive).cell(), "disruptive");
        assert_eq!(json(&Disruption(Class::Hitless)), "hitless");
    }

    #[test]
    fn an_action_is_one_word() {
        assert_eq!(Action::Disconnect.cell(), "disconnect");
        assert_eq!(json(&Action::Config), "config");
    }

    #[test]
    fn an_object_is_family_label_and_interface_or_its_board_id() {
        let object = ObjectName::Planned {
            family: Family::Dpdmux,
            label: "up0".into(),
            interface: Some(2),
            tenant: None,
            qualified: false,
        };
        assert_eq!(object.cell(), "dpdmux/up0.2");
        assert_eq!(
            json(&object),
            serde_json::json!({
                "tenant": null, "family": "dpdmux", "label": "up0", "interface": 2, "id": null
            })
        );
        assert_eq!(
            ObjectName::planned(Family::Dpdmux, "up0".into()).cell(),
            "dpdmux/up0"
        );
        let unnamed = ObjectName::Unnamed {
            family: Family::Dpbp,
        };
        assert_eq!(unnamed.cell(), "dpbp");
        assert_eq!(
            json(&unnamed),
            serde_json::json!({
                "tenant": null, "family": "dpbp", "label": null, "interface": null, "id": null
            })
        );
        let existing = ObjectName::existing(Family::Dpmac, "dpmac.4");
        assert_eq!(existing.cell(), "dpmac.4");
        assert_eq!(
            json(&existing),
            serde_json::json!({
                "tenant": null, "family": "dpmac", "label": null, "interface": null, "id": "dpmac.4"
            })
        );
    }

    #[test]
    fn a_clash_writes_both_ends_with_their_tenant() {
        let end =
            |tenant: &str| ObjectName::planned(Family::Dpni, "l0".into()).of_tenant(tenant.into());
        let (mut a, mut b) = (end("kernel"), end("neta"));
        assert_eq!(a.cell(), "dpni/l0");
        qualify_on_clash(&mut a, &mut b);
        assert_eq!(
            (a.cell(), b.cell()),
            ("kernel:dpni/l0".to_owned(), "neta:dpni/l0".to_owned())
        );
        assert_eq!(json(&a)["tenant"], "kernel");
        let (mut c, mut d) = (
            end("kernel"),
            ObjectName::existing(Family::Dpmac, "dpmac.4"),
        );
        qualify_on_clash(&mut c, &mut d);
        assert_eq!(
            (c.cell(), d.cell()),
            ("dpni/l0".to_owned(), "dpmac.4".to_owned())
        );
    }

    #[test]
    fn a_source_is_kind_and_construct() {
        let source = Source {
            kind: SourceKind::SharedUplink,
            construct: "up0".into(),
        };
        assert_eq!(source.cell(), "shared_uplink/up0");
        assert_eq!(
            json(&source),
            serde_json::json!({ "kind": "shared_uplink", "construct": "up0" })
        );
    }

    #[test]
    fn inputs_are_keyed_numbers_marked_when_unmeasured() {
        let inputs = Inputs(vec![
            Input {
                key: "threads".to_owned(),
                value: 5,
                measured: false,
            },
            Input {
                key: "ports".to_owned(),
                value: 2,
                measured: true,
            },
        ]);
        assert_eq!(inputs.cell(), "threads=5 (unmeasured),ports=2");
        assert_eq!(Inputs(vec![]).cell(), "-");
        assert_eq!(
            json(&inputs)[0],
            serde_json::json!({ "key": "threads", "value": 5, "measured": false })
        );
    }

    #[test]
    fn a_container_is_its_board_id_or_its_label_to_be() {
        let existing = ContainerName {
            id: Some("dprc.1".to_owned()),
            label: None,
        };
        let planned = ContainerName {
            id: None,
            label: Some("router".into()),
        };
        assert_eq!(existing.cell(), "dprc.1");
        assert_eq!(planned.cell(), "dprc/router");
        assert_eq!(
            json(&planned),
            serde_json::json!({ "id": null, "label": "router" })
        );
    }

    #[test]
    fn the_headline_names_the_worst_class() {
        let headline = Headline {
            worst: Class::Disruptive,
        };
        assert_eq!(shown(&headline), "  plan: disruptive\n");
        assert_eq!(
            json(&headline),
            serde_json::json!({ "worst": "disruptive" })
        );
    }

    #[test]
    fn a_tenant_heading_names_its_container() {
        let container = ContainerName {
            id: None,
            label: Some("router".into()),
        };
        let heading = TenantHeading {
            tenant: "router",
            container: &container,
        };
        assert_eq!(shown(&heading), "  router in dprc/router\n");
    }

    #[test]
    fn an_amount_is_a_number_or_unknown() {
        assert_eq!(Amount(Some(63)).cell(), "63");
        assert_eq!(Amount(None).cell(), "unknown");
        assert!(Amount(None).numeric());
        assert_eq!(json(&Amount(None)), serde_json::Value::Null);
    }

    #[test]
    fn a_scope_is_the_board_or_a_container() {
        let container = ContainerName {
            id: Some("dprc.1".to_owned()),
            label: None,
        };
        assert_eq!(Scope::Board.cell(), "board");
        assert_eq!(Scope::Container(container.clone()).cell(), "dprc.1");
        assert_eq!(
            json(&Scope::Board),
            serde_json::json!({ "board": true, "container": null })
        );
        assert_eq!(
            json(&Scope::Container(container)),
            serde_json::json!({ "board": false, "container": { "id": "dprc.1", "label": null } })
        );
    }

    #[test]
    fn a_verdict_is_one_word() {
        assert_eq!(Verdict::NotJudged.cell(), "not-judged");
        assert_eq!(json(&Verdict::NotJudged), "not-judged");
        assert_eq!(Verdict::Fits.cell(), "fits");
    }

    #[test]
    fn an_admission_is_one_word() {
        assert_eq!(Admission::Refused.cell(), "refused");
        assert_eq!(json(&Admission::Admitted), "admitted");
    }

    #[test]
    fn a_prune_kind_is_one_word() {
        assert_eq!(PruneKind::PartialCandidate.cell(), "partial-candidate");
        assert_eq!(json(&PruneKind::ReportOnly), "report-only");
    }

    #[test]
    fn a_disposition_is_one_word() {
        assert_eq!(Disposition::Kept.cell(), "kept");
        assert_eq!(json(&Disposition::Destroy), "destroy");
    }

    #[test]
    fn a_mac_is_its_canonical_form() {
        let mac = MacAddress(MacAddr::new([0x02, 0, 0, 0, 0, 0x0a]));
        let canonical = ["02", "00", "00", "00", "00", "0a"].join(":");
        assert_eq!(mac.cell(), canonical);
        assert_eq!(json(&mac), canonical.as_str());
    }

    #[test]
    fn an_existing_object_can_name_its_interface() {
        let port = ObjectName::existing(Family::Dpsw, "dpsw.9").with_interface(0);
        assert_eq!(port.cell(), "dpsw.9.0");
        assert_eq!(
            json(&port),
            serde_json::json!({
                "tenant": null, "family": "dpsw", "label": null, "interface": 0, "id": "dpsw.9"
            })
        );
    }

    #[test]
    fn a_remaining_state_is_one_word() {
        assert_eq!(RemainingState::CleanOnReboot.cell(), "clean-on-reboot");
        assert_eq!(RemainingState::NotReversed.cell(), "not-reversed");
        assert_eq!(json(&RemainingState::Standing), "standing");
    }

    #[test]
    fn an_interface_name_is_the_kernel_name() {
        let name = InterfaceName("eth1".to_owned());
        assert_eq!(name.cell(), "eth1");
        assert_eq!(json(&name), "eth1");
    }

    #[test]
    fn free_text_is_the_words_as_given() {
        let text = FreeText("num_queues wanted 8 observed 4".to_owned());
        assert_eq!(text.cell(), "num_queues wanted 8 observed 4");
        assert_eq!(json(&text), "num_queues wanted 8 observed 4");
    }

    #[test]
    fn a_command_is_its_words() {
        assert_eq!(CommandLine::RENAME.cell(), "dpaa2ctl systemd service apply");
        assert_eq!(
            json(&CommandLine::RENAME),
            serde_json::json!(["dpaa2ctl", "systemd", "service", "apply"])
        );
        assert_eq!(
            CommandLine::REBIND.cell(),
            "dpaa2ctl intent apply --allow=disruptive"
        );
        assert_eq!(
            json(&CommandLine::REBIND),
            serde_json::json!(["dpaa2ctl", "intent", "apply", "--allow=disruptive"])
        );
    }

    #[test]
    fn a_board_status_is_one_word() {
        assert_eq!(BoardStatus::Converged.cell(), "converged");
        assert_eq!(BoardStatus::Diverged.cell(), "diverged");
        assert_eq!(json(&BoardStatus::Diverged), "diverged");
    }

    #[test]
    fn a_port_state_is_the_lifecycle_in_lower_case() {
        let states = [
            (Lifecycle::Absent, "absent"),
            (Lifecycle::Created, "created"),
            (Lifecycle::Connected, "connected"),
            (Lifecycle::Bound, "bound"),
        ];
        for (lifecycle, word) in states {
            assert_eq!(PortState(lifecycle).cell(), word);
            assert_eq!(json(&PortState(lifecycle)), word);
        }
    }

    #[test]
    fn the_converged_headline_is_one_word() {
        assert_eq!(shown(&ConvergedHeadline), "  apply: converged\n");
    }

    #[test]
    fn a_firmware_version_is_three_numbers() {
        let version = FirmwareVersion(McFirmwareVersion {
            major: 10,
            minor: 39,
            revision: 0,
        });
        assert_eq!(version.cell(), "10.39.0");
        assert_eq!(
            json(&version),
            serde_json::json!({"major": 10, "minor": 39, "revision": 0})
        );
    }

    #[test]
    fn a_container_state_is_one_lower_case_word() {
        let states = [
            (ContainerState::Declared, "declared"),
            (ContainerState::Created, "created"),
            (ContainerState::Populated, "populated"),
            (ContainerState::Plugged(VfioBind::Unbound), "plugged"),
            (ContainerState::Locked, "locked"),
            (ContainerState::Emptied, "emptied"),
            (ContainerState::Destroyed, "destroyed"),
        ];
        for (state, word) in states {
            assert_eq!(DprcState(state).cell(), word);
            assert_eq!(json(&DprcState(state)), word);
        }
    }

    fn held(family: Family, id: u32, plugged: bool) -> HeldObject {
        HeldObject {
            object: ObjectRef::new(family, id),
            plugged,
        }
    }

    fn written(block: &ContainerBlock) -> String {
        let mut out = String::new();
        block.write(false, &mut out);
        out
    }

    #[test]
    fn a_root_block_is_its_head_family_lines_and_unplugged_line() {
        let mut objects: Vec<_> = (0..12).map(|id| held(Family::Dpbp, id, true)).collect();
        objects.extend([
            held(Family::Dpni, 5, true),
            held(Family::Dpni, 0, false),
            held(Family::Dpni, 1, true),
            held(Family::Dprc, 2, true),
        ]);
        let block = ContainerBlock {
            index: 1,
            container: "dprc.1".to_owned(),
            holder: None,
            options: None,
            label: None,
            state: None,
            objects,
        };
        assert_eq!(
            written(&block),
            "1: dprc.1: <ROOT> objects 16\n\
            \x20   dprc  1   dprc.2\n\
            \x20   dpni  3   dpni.0-1 dpni.5\n\
            \x20   dpbp  12  dpbp.0-11\n\
            \x20   unplugged  dpni.0\n"
        );
        assert_eq!(json(&block)["root"], true);
        assert_eq!(json(&block)["options"], serde_json::Value::Null);
    }

    #[test]
    fn a_child_block_names_its_holder_flags_label_and_state() {
        let block = ContainerBlock {
            index: 2,
            container: "dprc.2".to_owned(),
            holder: Some("dprc.1".to_owned()),
            options: Some(Options::DEFAULT),
            label: Some("router".into()),
            state: Some(DprcState(ContainerState::Populated)),
            objects: vec![],
        };
        assert_eq!(
            written(&block),
            "2: dprc.2@dprc.1: <SPAWN,ALLOC,OBJ_CREATE> label router state populated objects 0\n"
        );
        let none = Options {
            spawn: false,
            alloc: false,
            obj_create: false,
            topology_changes: false,
        };
        let bare = ContainerBlock {
            options: Some(none),
            label: None,
            ..block
        };
        assert!(written(&bare).starts_with("2: dprc.2@dprc.1: <> state "));
        assert_eq!(
            json(&bare)["options"],
            serde_json::json!({
                "spawn": false, "alloc": false, "obj_create": false, "topology_changes": false
            })
        );
    }
}
