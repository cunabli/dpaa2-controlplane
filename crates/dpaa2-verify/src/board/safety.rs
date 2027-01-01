//! The coded port safety envelope (ADR-0003 §4–§5, design D6).
//!
//! The port matrix and traffic classes are data here, and every path to
//! the board passes through them twice, independently:
//!
//! - **generation** — [`check_trace`] walks a model trace's referenced
//!   objects before any script is emitted (boot-born model ids name the
//!   real objects; runtime creates are board-named later and covered by
//!   the second layer);
//! - **execution** — the online driver screens every typed step
//!   ([`check_primitive`], [`check_sysfs`]) immediately before it runs, and
//!   [`check_cmd`] scans a batch script's rendered commands, so a forbidden
//!   reference refuses even if it appears in a hand-edited or foreign
//!   script (mc-portal-backend design D16).
//!
//! Port safety survives model bugs and prompt mistakes alike because it
//! is enforced where scripts are generated *and* where they execute —
//! never by care (ADR-0003 §4).

use std::fmt;

use dpaa2_api::contract::Primitive;

use crate::board::adapter::{MbtTrace, ObjRef, SysfsWrite};
use crate::board::generate::Cmd;

/// ADR-0003 §5: every scenario declares exactly one traffic class.
///
/// Deserialized with the CLI's `--class` spellings, so a hand-authored
/// probe plan declares its class the same way an operator does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrafficClass {
    /// MC-bus mutations and queries only, no link semantics.
    #[serde(rename = "lifecycle")]
    ObjectLifecycleOnly,
    /// Asserts or observes link state, no frames.
    LinkSignaling,
    /// Frames emitted; explicitly flagged, allowed ports only.
    TrafficBearing,
}

impl fmt::Display for TrafficClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ObjectLifecycleOnly => "object-lifecycle-only",
            Self::LinkSignaling => "link-signaling",
            Self::TrafficBearing => "traffic-bearing",
        })
    }
}

/// The declared class of one run, with its explicit per-run flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunClass {
    /// The scenario's declared traffic class.
    pub class: TrafficClass,
    /// The explicit per-run flag ADR-0003 §4 requires for any use of the
    /// wired 10G pair.
    pub flagged: bool,
}

/// A named safety violation. Refusal messages carry the offending
/// reference so generation "fails with the violation named"
/// (mbt-harness spec).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation(String);

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Violation {}

/// ADR-0003 §4 total-deny rows: the peer that must never see traffic
/// (dpmac.3) and the management plane (dpmac.17, dpni.0). Unreferenceable
/// in any scenario class, including read-only probes.
const TOTAL_DENY: [&str; 3] = ["dpmac.3", "dpmac.17", "dpni.0"];

/// The total-deny option: `dpdbg set --uart <n>` moves the MC console to
/// another UART, and getting it wrong loses the console with no way back
/// (traffic-inventory.md §4, dpdbg.md unknown 3). Denied as a flag rather
/// than as an object reference, since that is how it is spelled.
const TOTAL_DENY_FLAG: &str = "--uart";

/// The wired 10G pair: link-signaling and traffic-bearing run here only,
/// each run explicitly flagged. Every other dpmac is lifecycle-only —
/// the named unwired set (4–6, 8, 10) and any id outside the matrix
/// (phantom creates) alike.
const FLAGGED_DPMACS: [u32; 2] = [7, 9];

/// Object-reference tokens of a text: maximal runs of `[a-z0-9_.]`,
/// stripped of surrounding dots — so `--endpoint2=dpmac.7,` yields
/// `dpmac.7` and `dpmac.31` never matches `dpmac.3`.
fn tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_'))
        .map(|t| t.trim_matches('.'))
        .filter(|t| !t.is_empty())
}

/// Whether `token` references `obj` — exactly, or as an endpoint with a
/// port suffix (`dpmac.3.0`).
fn references(token: &str, obj: &str) -> bool {
    token == obj
        || token
            .strip_prefix(obj)
            .and_then(|rest| rest.strip_prefix('.'))
            .is_some_and(|port| port.bytes().all(|b| b.is_ascii_digit()))
}

/// The dpmac id a token references, if any (`dpmac.7` / `dpmac.7.0`).
fn dpmac_id(token: &str) -> Option<u32> {
    let rest = token.strip_prefix("dpmac.")?;
    let id = rest.split('.').next()?;
    id.parse().ok()
}

/// Scans free text for total-deny references (spec: dpmac.3, dpmac.17,
/// dpni.0 are unreferenceable in any scenario class) and for the
/// total-deny UART reroute option.
///
/// # Errors
///
/// Returns the named violation on the first forbidden reference.
pub fn scan_text(text: &str) -> Result<(), Violation> {
    for arg in text.split_whitespace() {
        if arg.starts_with(TOTAL_DENY_FLAG) {
            return Err(Violation(format!(
                "`{TOTAL_DENY_FLAG}` reroutes the MC console (dpdbg set --uart) and is total-deny \
                 (traffic-inventory.md §4): console loss is potentially unrecoverable"
            )));
        }
    }
    for token in tokens(text) {
        for deny in TOTAL_DENY {
            if references(token, deny) {
                return Err(Violation(format!(
                    "`{deny}` is total-deny (ADR-0003 §4) and may not be referenced in any scenario class"
                )));
            }
        }
    }
    Ok(())
}

/// Checks free text against the full envelope: total-deny references and
/// the class-vs-ports ceiling (a lifecycle run must stay off the wired
/// pair; a link/traffic run may name dpmac.7/9 only and must be flagged).
///
/// # Errors
///
/// Returns the named violation on the first breach.
pub fn check_text(run: RunClass, text: &str) -> Result<(), Violation> {
    check_declared(run)?;
    scan_text(text)?;
    for token in tokens(text) {
        let Some(id) = dpmac_id(token) else { continue };
        match run.class {
            TrafficClass::ObjectLifecycleOnly => {
                if FLAGGED_DPMACS.contains(&id) {
                    return Err(Violation(format!(
                        "object-lifecycle-only run names dpmac.{id}: the wired pair carries link-signaling and traffic-bearing runs only (ADR-0003 §4)"
                    )));
                }
            }
            TrafficClass::LinkSignaling | TrafficClass::TrafficBearing => {
                if !FLAGGED_DPMACS.contains(&id) {
                    return Err(Violation(format!(
                        "{} run names dpmac.{id}: physical-port instances run on the flagged wired pair only (ADR-0003 §5)",
                        run.class
                    )));
                }
            }
        }
    }
    Ok(())
}

/// The declaration itself must be coherent: link-signaling and
/// traffic-bearing runs are refused unflagged (mbt-harness spec,
/// "Class must match ports").
fn check_declared(run: RunClass) -> Result<(), Violation> {
    if run.class != TrafficClass::ObjectLifecycleOnly && !run.flagged {
        return Err(Violation(format!(
            "unflagged run declares {}: every such run is explicitly flagged (ADR-0003 §5)",
            run.class
        )));
    }
    Ok(())
}

/// The execution-side wrapper: checks one rendered command — restool
/// argv, sysfs path and value alike — immediately before it runs.
///
/// # Errors
///
/// Returns the named violation on the first breach.
pub fn check_cmd(run: RunClass, cmd: &Cmd) -> Result<(), Violation> {
    match cmd {
        Cmd::Restool(argv) => check_text(run, &argv.join(" ")),
        Cmd::SysfsWrite { path, value } => {
            check_text(run, path)?;
            check_text(run, value)
        }
    }
}

/// The online execution-side wrapper at typed-step granularity: checks
/// every object and endpoint a wire primitive names, and any verbatim
/// create flags it carries, immediately before it runs
/// (mc-portal-backend design D16).
///
/// # Errors
///
/// Returns the named violation on the first breach.
pub fn check_primitive(run: RunClass, step: &Primitive) -> Result<(), Violation> {
    let mut refs: Vec<String> = Vec::new();
    let mut flags: &[String] = &[];
    match step {
        Primitive::CreateContainer { parent, flags: f } => {
            refs.push(parent.to_string());
            flags = f.as_ref().map_or(&[], |f| f.as_slice());
        }
        Primitive::Create {
            container,
            flags: f,
            ..
        } => {
            refs.push(container.to_string());
            flags = f.as_ref().map_or(&[], |f| f.as_slice());
        }
        Primitive::SetMac { dpni, .. } => refs.push(dpni.to_string()),
        Primitive::Assign {
            parent,
            object,
            child,
        }
        | Primitive::Unassign {
            parent,
            object,
            child,
        } => refs.extend([parent.to_string(), object.to_string(), child.to_string()]),
        Primitive::SetPlugged {
            container, object, ..
        }
        | Primitive::SetLabel {
            container, object, ..
        } => refs.extend([container.to_string(), object.to_string()]),
        Primitive::Connect { ancestor, a, b } => {
            refs.extend([ancestor.to_string(), a.to_string(), b.to_string()]);
        }
        Primitive::Disconnect { ancestor, endpoint } => {
            refs.extend([ancestor.to_string(), endpoint.to_string()]);
        }
        Primitive::Rescan => {}
        Primitive::SetLocked { container, .. } => refs.push(container.to_string()),
        Primitive::Destroy { object } => refs.push(object.to_string()),
    }
    refs.extend(flags.iter().cloned());
    check_text(run, &refs.join(" "))
}

/// The online execution-side wrapper for the kernel-side leg: checks one
/// sysfs write's path and value.
///
/// # Errors
///
/// Returns the named violation on the first breach.
pub fn check_sysfs(run: RunClass, write: &SysfsWrite) -> Result<(), Violation> {
    check_text(run, &write.path)?;
    check_text(run, &write.value)
}

/// The generation-side gate: checks every object a model trace
/// references before any script is emitted. Only boot-born ids (present
/// in the trace's initial state) are screened: those name the real
/// board objects literally, so the total-deny and class ceilings apply
/// directly. Runtime-created model ids are symbolic — the model's
/// counters can mint e.g. a model `dpni.0` that the board will name
/// differently — and are board-named only at execution, where
/// [`check_cmd`] independently covers every rendered command.
///
/// # Errors
///
/// Returns the named violation on the first breaching step.
pub fn check_trace(run: RunClass, trace: &MbtTrace) -> Result<(), Violation> {
    check_declared(run)?;
    for (i, step) in trace.steps.iter().enumerate() {
        let text = step
            .action
            .refs()
            .iter()
            .filter(|r| trace.init.objs.contains_key(r))
            .map(ObjRef::to_string)
            .collect::<Vec<_>>()
            .join(" ");
        check_text(run, &text).map_err(|Violation(v)| {
            Violation(format!("trace step {i} ({:?}): {v}", step.action))
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::adapter::{
        EndpointRef, Family, MachineView, MbtStep, ModelAction, ROOT_CONTAINER,
    };

    const LIFECYCLE: RunClass = RunClass {
        class: TrafficClass::ObjectLifecycleOnly,
        flagged: false,
    };
    const LINK_FLAGGED: RunClass = RunClass {
        class: TrafficClass::LinkSignaling,
        flagged: true,
    };

    fn dpmac(num: u32) -> ObjRef {
        ObjRef {
            fam: Family::Dpmac,
            num,
        }
    }

    /// A trace whose init state carries the boot population every real
    /// trace has (root container and DPC-born dpmacs) — trace screening
    /// applies to boot-born ids only.
    fn trace_of(actions: &[ModelAction]) -> MbtTrace {
        let mut init = MachineView::default();
        let boot = std::iter::once(ObjRef {
            fam: Family::Dprc,
            num: 1,
        })
        .chain([3, 4, 7, 9, 17].map(dpmac));
        for o in boot {
            init.objs.insert(
                o,
                crate::board::adapter::ObjView {
                    parent: None,
                    plugged: true,
                    bus_visible: true,
                    bind: crate::board::adapter::BindView::Unbound,
                    link_up: false,
                },
            );
        }
        MbtTrace {
            init,
            steps: actions
                .iter()
                .map(|a| MbtStep {
                    action: a.clone(),
                    post: MachineView::default(),
                })
                .collect(),
        }
    }

    #[test]
    fn runtime_created_model_ids_pass_trace_screening() {
        // The model's counters mint dpni.0 for the first runtime-created
        // dpni; it is symbolic (the board names creates itself), so the
        // trace screen must not confuse it with the board's management
        // dpni.0. The execution-side scan still covers rendered names.
        let created = ObjRef {
            fam: Family::Dpni,
            num: 0,
        };
        let trace = trace_of(&[ModelAction::Plug { obj: created }]);
        assert!(check_trace(LIFECYCLE, &trace).is_ok());
    }

    #[test]
    fn total_deny_never_reaches_a_script() {
        // Generation: a trace touching dpmac.17 is refused with the
        // violation named.
        let trace = trace_of(&[ModelAction::VfioBind { obj: dpmac(17) }]);
        let err = check_trace(LIFECYCLE, &trace).unwrap_err();
        assert!(err.to_string().contains("dpmac.17"), "{err}");

        // Execution: the wrapper independently refuses such a step even
        // if one appears in a script.
        let cmd = Cmd::Restool(
            [
                "dprc",
                "connect",
                "dprc.1",
                "--endpoint1=dpni.5",
                "--endpoint2=dpmac.3",
            ]
            .map(str::to_owned)
            .to_vec(),
        );
        let err = check_cmd(LIFECYCLE, &cmd).unwrap_err();
        assert!(err.to_string().contains("dpmac.3"), "{err}");

        // dpni.0 is unreferenceable, sysfs paths included.
        let cmd = Cmd::SysfsWrite {
            path: "/sys/bus/fsl-mc/devices/dpni.0/driver_override".to_owned(),
            value: "vfio-fsl-mc".to_owned(),
        };
        assert!(check_cmd(LIFECYCLE, &cmd).is_err());

        // Port-suffixed endpoint references are still caught.
        assert!(scan_text("--endpoint1=dpmac.3.0").is_err());
    }

    /// The typed online screen sees the same references the argv scan did:
    /// a connect naming total-deny dpmac.3 refuses, port-suffixed endpoints
    /// included, and a smuggled `--uart` flag refuses too.
    #[test]
    fn typed_steps_are_screened_like_rendered_commands() {
        use dpaa2_api::contract::RestoolCreateFlags;
        use dpaa2_api::core::model::{Endpoint, ObjectRef};

        let connect = |peer: Endpoint| Primitive::Connect {
            ancestor: ROOT_CONTAINER,
            a: Endpoint::new(ObjectRef::new(Family::Dpni, 5), None),
            b: peer,
        };
        let dpmac3 = ObjectRef::new(Family::Dpmac, 3);
        let err = check_primitive(LIFECYCLE, &connect(Endpoint::new(dpmac3, None))).unwrap_err();
        assert!(err.to_string().contains("dpmac.3"), "{err}");
        assert!(check_primitive(LIFECYCLE, &connect(Endpoint::new(dpmac3, Some(0)))).is_err());
        let dpmac7 = Endpoint::new(ObjectRef::new(Family::Dpmac, 7), None);
        assert!(check_primitive(LIFECYCLE, &connect(dpmac7)).is_err());
        assert!(check_primitive(LINK_FLAGGED, &connect(dpmac7)).is_ok());

        let create = Primitive::Create {
            family: Family::Dpdbg,
            container: ROOT_CONTAINER,
            flags: Some(RestoolCreateFlags::new(vec!["--uart=1".to_owned()])),
            shape: None,
        };
        assert!(check_primitive(LIFECYCLE, &create).is_err());

        let write = SysfsWrite {
            path: "/sys/bus/fsl-mc/devices/dpni.0/driver_override".to_owned(),
            value: "vfio-fsl-mc".to_owned(),
        };
        assert!(check_sysfs(LIFECYCLE, &write).is_err());
    }

    #[test]
    fn deny_matching_is_exact_not_prefix() {
        // dpmac.31 is not dpmac.3; dpni.10 is not dpni.0.
        assert!(scan_text("dpmac.31 dpni.10 dpmac.170").is_ok());
    }

    #[test]
    fn class_must_match_ports() {
        // A lifecycle-only trace naming the wired pair is refused.
        let trace = trace_of(&[ModelAction::ConnectEdge {
            a: EndpointRef {
                obj: ObjRef {
                    fam: Family::Dpni,
                    num: 100,
                },
                port: 0,
            },
            b: EndpointRef {
                obj: dpmac(7),
                port: 0,
            },
        }]);
        let err = check_trace(LIFECYCLE, &trace).unwrap_err();
        assert!(err.to_string().contains("dpmac.7"), "{err}");

        // The same trace under a flagged link-signaling run passes.
        assert!(check_trace(LINK_FLAGGED, &trace).is_ok());

        // The V-LINK setup shape: a flagged link run rewiring dpmac.7
        // away from the boot dpni.1. dpni.1 is a consumer object, not the
        // management NIC — only dpni.0 is total-deny — so it passes.
        assert!(
            check_text(
                LINK_FLAGGED,
                "restool dprc disconnect dprc.1 --endpoint=dpni.1\n\
                 restool dprc connect dprc.1 --endpoint1=dpni.1 --endpoint2=dpmac.7"
            )
            .is_ok()
        );

        // A link run touching the unwired set exceeds its ports.
        let unwired = trace_of(&[ModelAction::LinkChange { obj: dpmac(4) }]);
        assert!(check_trace(LINK_FLAGGED, &unwired).is_err());
        // The identical actions are fine as lifecycle churn.
        assert!(check_trace(LIFECYCLE, &unwired).is_ok());
    }

    #[test]
    fn uart_reroute_is_total_deny() {
        // traffic-inventory.md §4: the dpdbg console reroute is out of
        // the envelope in every class, valued or bare.
        let cmd = Cmd::Restool(
            ["dpdbg", "set", "dpdbg.0", "--uart=1"]
                .map(str::to_owned)
                .to_vec(),
        );
        let err = check_cmd(LIFECYCLE, &cmd).unwrap_err();
        assert!(err.to_string().contains("--uart"), "{err}");
        assert!(scan_text("dpdbg set dpdbg.0 --uart 1").is_err());
        // The word alone is not the option.
        assert!(scan_text("capture the uart output").is_ok());
    }

    #[test]
    fn unflagged_link_or_traffic_runs_are_refused() {
        let unflagged = RunClass {
            class: TrafficClass::TrafficBearing,
            flagged: false,
        };
        let err = check_trace(unflagged, &trace_of(&[])).unwrap_err();
        assert!(err.to_string().contains("unflagged"), "{err}");
        assert!(check_text(unflagged, "").is_err());
    }
}
