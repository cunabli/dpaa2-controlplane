//! The cells and lines of a plan and of a run, each one type with one written form
//! (nested-cli task 3.2; nested-cli design D5).
//!
//! Each type states its table form in ABNF and is written by its `Value::cell`, or by its
//! `Value::show` for a line. In JSON each type is its parts, never its cell text
//! (nested-cli design D6).

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{Lifecycle, MacAddr};
use dpaa2_api::core::types::{ConstructName, TenantName};
use dpaa2_api::plan::Class;
use dpaa2_api::plan::dprc::PruneBucket;
use serde::ser::{SerializeStruct, Serializer};

use super::color::Tone;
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
/// "plug"`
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
                let interface = interface.map_or_default(|interface| format!(".{interface}"));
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

#[cfg(test)]
mod tests {
    use dpaa2_api::core::family::Family;
    use dpaa2_api::plan::Class;

    use dpaa2_api::core::model::{Lifecycle, MacAddr};

    use super::{
        Action, Admission, Amount, BoardStatus, CommandLine, ContainerName, ConvergedHeadline,
        Disposition, Disruption, FreeText, Headline, Input, Inputs, InterfaceName, Label,
        MacAddress, Maybe, ObjectName, PortState, PruneKind, RemainingState, Scope, Source,
        SourceKind, TenantHeading, Verdict, qualify_on_clash,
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
}
