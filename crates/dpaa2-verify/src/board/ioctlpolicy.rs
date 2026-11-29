//! The fsl-mc ioctl command-id policy as code (verify-foundation task 6.5).
//!
//! The kernel's `fsl-mc-uapi` driver refuses any MC command not on a
//! fixed whitelist with `-EACCES`, regardless of privilege; some accepted
//! commands additionally need `CAP_NET_ADMIN` (ADR-0003 §5). This module
//! reads the kernel whitelist (ADR-0021) and the verb resolution from the
//! interface-descriptor IR export (ADR-0026) and re-implements the kernel
//! match rule, so the harness can name every verb it drives against the
//! same policy the board enforces.
//!
//! The IR carries no verdicts; every verdict is recomputed here from the
//! whitelist. The verb-key catalogues (`verbs_of`, `ADAPTER_VERBS`,
//! `HARNESS_VERBS`) mirror the restool invocations the model driver, the
//! `dpaa2-mc` shim and the suite harness emit, so a new invocation with no
//! IR row fails here rather than surprising an operator mid-sitting.

use std::sync::OnceLock;

use dpaa2_hal::CommandName;
use serde_json::Value;

use crate::board::adapter::{Family, ModelAction};

/// The kernel whitelist export, embedded so the resolution below needs no
/// working directory (the tests re-read it from the repo to prove the
/// on-disk file still parses).
const WHITELIST_JSON: &str = include_str!("../../../../data/dpaa2/lx2160a/gen/lx2160a.json");

/// The verb, probe and invocation export (ADR-0026).
const VERBS_JSON: &str = include_str!("../../../../data/dpaa2/gen/dpaa2.json");

/// One kernel whitelist entry (`fsl_mc_accepted_cmds[]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Whitelisted {
    /// The entry name (`DPRC_CREATE_CONT`, `OPEN`, …).
    pub name: CommandName,
    /// The value a masked command id must equal.
    pub value: u16,
    /// The mask applied before the equality test.
    pub mask: u16,
    /// The command needs `CAP_NET_ADMIN`.
    pub cap_net_admin: bool,
    /// The command id's module field must be in `1..=0x10`.
    pub check_module_id: bool,
}

/// The parsed kernel whitelist, in kernel order (first match wins).
#[derive(Debug, Clone, Default)]
pub struct Whitelist {
    /// The accepted-command entries, in the order the kernel scans them.
    pub entries: Vec<Whitelisted>,
}

/// The kernel's verdict for one 16-bit MC command id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The kernel forwards the command; `cap_net_admin` gates it on the
    /// capability restool holds as root.
    Accepted {
        /// The matched entry carries the `CAP_NET_ADMIN` flag.
        cap_net_admin: bool,
    },
    /// The kernel refuses the command with `-EACCES`.
    Refused,
}

/// One verb-resolution row: the `<fam> <verb>` key, the command ids it
/// emits, and its verdict text recomputed from the whitelist rows (process
/// rule 6); the generator derives the rendered table independently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerbRow {
    /// The restool `<fam> <verb>` key.
    pub key: String,
    /// The 16-bit command ids the verb emits, empty when it issues none.
    pub cmdids: Vec<u16>,
    /// The verdict text recomputed from the whitelist rows for the row.
    pub verdict: String,
}

impl Whitelist {
    /// Reads the `whitelist` rows of the lx2160a IR export.
    ///
    /// # Panics
    ///
    /// Panics when `json` is not a well-formed whitelist export.
    #[must_use]
    pub fn parse(json: &str) -> Self {
        let ir: Value = serde_json::from_str(json).expect("the whitelist export is JSON");
        let entries = ir["whitelist"]
            .as_array()
            .expect("the IR exports a whitelist")
            .iter()
            .map(|row| Whitelisted {
                name: CommandName::from(row["name"].as_str().expect("a row name")),
                value: word(&row["value"]),
                mask: word(&row["mask"]),
                cap_net_admin: row["cap_net_admin"].as_bool().expect("a cap flag"),
                check_module_id: row["check_module_id"].as_bool().expect("a module flag"),
            })
            .collect();
        Self { entries }
    }

    /// Re-implements `fsl_mc_command_check`: the first entry whose masked
    /// value matches wins; a `CHECK_MODULE_ID` entry matches only when the
    /// command id's module field is in `1..=0x10`. No match is a refusal.
    #[must_use]
    pub fn check(&self, cmdid: u16) -> Verdict {
        for e in &self.entries {
            if (cmdid & e.mask) != e.value {
                continue;
            }
            if e.check_module_id && !(1..=0x10).contains(&((cmdid >> 4) & 0x3f)) {
                continue;
            }
            return Verdict::Accepted {
                cap_net_admin: e.cap_net_admin,
            };
        }
        Verdict::Refused
    }

    /// The verdict text for a verb emitting `cmdids`, recomputed from the
    /// whitelist rows (process rule 6); the generator renders its table
    /// independently.
    #[must_use]
    pub fn verdict_str(&self, cmdids: &[u16]) -> &'static str {
        if cmdids.iter().any(|&c| self.check(c) == Verdict::Refused) {
            "refused EACCES"
        } else if cmdids.iter().any(|&c| {
            matches!(
                self.check(c),
                Verdict::Accepted {
                    cap_net_admin: true
                }
            )
        }) {
            "accepted, CAP_NET_ADMIN"
        } else {
            "accepted"
        }
    }
}

/// Reads the IR's invocations into verb rows: each call's verb resolves to
/// its command word through the `verbs` map, and the verdict is recomputed
/// against `wl`.
///
/// # Panics
///
/// Panics when `json` is not a well-formed verbs export or a call names a
/// verb the export lacks.
#[must_use]
pub fn parse_verbs(json: &str, wl: &Whitelist) -> Vec<VerbRow> {
    let ir: Value = serde_json::from_str(json).expect("the verbs export is JSON");
    ir["invocations"]
        .as_array()
        .expect("the IR exports invocations")
        .iter()
        .map(|inv| {
            let cmdids: Vec<u16> = inv["calls"]
                .as_array()
                .expect("an invocation lists its calls")
                .iter()
                .map(|call| {
                    let verb = call["verb"].as_str().expect("a call names its verb");
                    word(&ir["verbs"][verb]["word"])
                })
                .collect();
            // A verb with no MC call (`dprc sync` writes sysfs) has no verdict
            // to recompute.
            let verdict = if cmdids.is_empty() {
                "not an MC command"
            } else {
                wl.verdict_str(&cmdids)
            };
            VerbRow {
                key: inv["key"].as_str().expect("an invocation key").to_owned(),
                cmdids,
                verdict: verdict.to_owned(),
            }
        })
        .collect()
}

/// Reads the IR's `probes` (raw commands outside the whitelist) into
/// `(command, cmdid)` pairs, so the tests can prove they are refused rather
/// than asserting the list by hand.
///
/// # Panics
///
/// Panics when `json` is not a well-formed verbs export.
#[must_use]
pub fn parse_outside(json: &str) -> Vec<(String, u16)> {
    let ir: Value = serde_json::from_str(json).expect("the verbs export is JSON");
    ir["probes"]
        .as_object()
        .expect("the IR exports probes")
        .iter()
        .map(|(id, probe)| (id.clone(), word(&probe["word"])))
        .collect()
}

/// The `u16` command word an IR number holds.
fn word(v: &Value) -> u16 {
    v.as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .expect("a 16-bit command word")
}

// --- verb catalogues ------------------------------------------------

/// The `<fam> <verb>` keys the batch renderer (`crate::board::generate`)
/// renders for `action`; empty for the actions the board takes on its own
/// (they issue no restool command).
#[must_use]
pub fn verbs_of(action: &ModelAction) -> Vec<String> {
    match action {
        ModelAction::CreateContainer { .. } => vec!["dprc create".into()],
        ModelAction::CreateObject { fam, .. } => vec![format!("{} create", fam.as_str())],
        ModelAction::PreplugMutate { obj } => {
            // Only a DPNI has a restool-expressible pre-plug mutation.
            if obj.fam == Family::Dpni {
                vec!["dpni update".into()]
            } else {
                vec![]
            }
        }
        // The assign primitive moves one tree edge either way; the
        // pre-state picks assign or unassign, so both are possible.
        ModelAction::AssignChild { .. } => vec!["dprc assign".into(), "dprc unassign".into()],
        ModelAction::Plug { .. } | ModelAction::Unplug { .. } => vec!["dprc assign".into()],
        ModelAction::ConnectEdge { .. } => vec!["dprc connect".into()],
        ModelAction::DisconnectEdge { .. } => vec!["dprc disconnect".into()],
        ModelAction::Rescan { .. } => vec!["dprc sync".into()],
        ModelAction::SetLocked { .. } => vec!["dprc set-locked".into()],
        ModelAction::Destroy { obj } => vec![format!("{} destroy", obj.fam.as_str())],
        ModelAction::RecreateBootDpmac { .. } => vec!["dpmac create".into()],
        ModelAction::KernelBind { .. }
        | ModelAction::VfioBind { .. }
        | ModelAction::Unbind { .. }
        | ModelAction::ChildIrqRefresh { .. }
        | ModelAction::Allocate { .. }
        | ModelAction::Free { .. }
        | ModelAction::Enable { .. }
        | ModelAction::Disable { .. }
        | ModelAction::LinkChange { .. } => vec![],
    }
}

/// Every restool invocation the `dpaa2-mc` shim (`restool.rs`) issues.
pub const ADAPTER_VERBS: &[&str] = &[
    "dprc assign",
    "dprc show",
    "dprc connect",
    "dprc disconnect",
    "dprc sync",
    "dpio create",
    "dpmcp create",
    "dpbp create",
    "dpcon create",
    "dpbp destroy",
    "dpmcp destroy",
    "dpcon destroy",
    "dpni create",
    "dpni info",
    "dpni update",
    "dpni destroy",
    "dpmac info",
    // dpsw create/destroy are driven by the shim (dpsw-typestate task 4.1); `dpsw info` is a
    // read, so like `dpseci info` it rides HARNESS_VERBS only.
    "dpsw create",
    "dpsw destroy",
    // dpdmux create/destroy are driven by the shim (dpdmux-typestate task 5.1); `dpdmux info`
    // is a read, so it rides HARNESS_VERBS only.
    "dpdmux create",
    "dpdmux destroy",
];

/// The preamble, post-boot and read-back verbs the suite harness issues
/// (`generate.rs`, `adapter.rs` `readback`/`observe`) beyond a step's own
/// drive command. `<fam> info` is emitted for every observed family; only
/// families with an `info` invocation in the IR export (ADR-0026) appear.
pub const HARNESS_VERBS: &[&str] = &[
    "restool -m",
    "dprc list",
    "dprc show",
    "dprc generate-dpl",
    "dprc info",
    "dpni info",
    "dpmac info",
    "dpbp info",
    "dpio info",
    "dpcon info",
    "dpmcp info",
    "dpseci info",
    "dpsw info",
    "dpdmux info",
    "dpaiop info",
    "dpci info",
    "dpdcei info",
    "dpdmai info",
    "dprtc info",
];

// --- suite-header resolution ----------------------------------------

/// The parsed policy, loaded once from the embedded IR export.
fn policy() -> &'static (Whitelist, Vec<VerbRow>) {
    static P: OnceLock<(Whitelist, Vec<VerbRow>)> = OnceLock::new();
    P.get_or_init(|| {
        let wl = Whitelist::parse(WHITELIST_JSON);
        let verbs = parse_verbs(VERBS_JSON, &wl);
        (wl, verbs)
    })
}

/// The `<fam> <verb>` key a restool argv resolves to (its first two
/// non-flag tokens), or `None` when the argv names no verb.
#[must_use]
pub fn verb_key(argv: &[String]) -> Option<String> {
    let mut it = argv.iter().filter(|a| !a.starts_with("--"));
    Some(format!("{} {}", it.next()?, it.next()?))
}

/// The verdict text of the verb keyed `key`, recomputed from the whitelist
/// rows (process rule 6); `None` when the IR export has no such verb.
#[must_use]
pub fn verb_verdict(key: &str) -> Option<&'static str> {
    policy()
        .1
        .iter()
        .find(|r| r.key == key)
        .map(|r| r.verdict.as_str())
}

/// Whether the verb keyed `key` issues an MC command the kernel gates on
/// `CAP_NET_ADMIN`, resolved through the IR export. Reads and unknown
/// keys are `false`.
#[must_use]
pub fn verb_needs_cap_net_admin(key: &str) -> bool {
    let (wl, verbs) = policy();
    verbs
        .iter()
        .filter(|r| r.key == key)
        .flat_map(|r| &r.cmdids)
        .any(|&c| {
            matches!(
                wl.check(c),
                Verdict::Accepted {
                    cap_net_admin: true
                }
            )
        })
}
