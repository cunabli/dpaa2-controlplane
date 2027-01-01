//! The journal→action lift (ADR-0025 §1/§2): a recorded portal run's journal becomes a trace
//! over the lifecycle (core machine) action alphabet, each step's emitted verbs resolved
//! against the ioctl-policy module in the same pass.
//!
//! The lift maps only what the journal carries. Objects keep their MC-observed ids as model
//! ids (the identity binding `Binding::seed` gives boot objects); an entry whose operand the
//! journal under-determines stops the lift rather than defaulting it
//! (trace-consolidation design D7).

use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::plan::rollback::{ActuationRecord, RunJournal};

use crate::board::adapter::{EndpointRef, Family, ModelAction, ObjRef, ROOT_CONTAINER};
use crate::board::ioctlpolicy::{verb_verdict, verbs_of};

/// One lifted step: the model action a journal entry maps to and its emitted verbs, each
/// with the verdict text recomputed from the whitelist (ADR-0025 §1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiftedStep {
    /// The core-machine action with its operands.
    pub action: ModelAction,
    /// The `<fam> <verb>` keys `verbs_of` resolves for the action, beside their verdicts.
    pub verbs: Vec<(String, &'static str)>,
}

/// The journal entry the lift stopped at: its position, its record, why the alphabet or the
/// policy cannot carry it, and the steps lifted before it (trace-consolidation design D7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiftFinding {
    /// The steps lifted before the stopping entry.
    pub steps: Vec<LiftedStep>,
    /// The entry's position in the journal.
    pub index: usize,
    /// The unliftable record.
    pub record: ActuationRecord,
    /// The verb or operand the alphabet or the policy cannot express.
    pub cause: LiftCause,
}

/// Why an entry does not lift, naming the operand or verb at fault
/// (trace-consolidation design D7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiftCause {
    /// A `dprc` create whose parent container the journal does not record.
    UnjournaledParent {
        /// The created child container.
        dprc: DprcId,
    },
    /// A `dprc` bind whose flavor (vfio or kernel) the journal does not record.
    UnjournaledBindFlavor {
        /// The bound child container.
        dprc: DprcId,
    },
    /// An edge issued at an ancestor the root-only model cannot express.
    NonRootAncestor {
        /// The issuing ancestor.
        ancestor: DprcId,
    },
    /// A multi-port peer whose port the journal does not record.
    PortlessPeer {
        /// The peer object.
        peer: ObjectRef,
    },
    /// A verb the policy refuses.
    RefusedVerb {
        /// The `<fam> <verb>` key.
        key: String,
        /// The policy verdict.
        verdict: &'static str,
    },
    /// A verb with no policy row.
    NoPolicyRow {
        /// The `<fam> <verb>` key.
        key: String,
    },
}

impl std::fmt::Display for LiftCause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnjournaledParent { dprc } => {
                write!(
                    f,
                    "the journal does not record the parent container of {dprc}"
                )
            }
            Self::UnjournaledBindFlavor { dprc } => write!(
                f,
                "the journal does not record whether the bind of {dprc} was vfio or kernel"
            ),
            Self::NonRootAncestor { ancestor } => {
                write!(f, "the edge was issued at {ancestor}, not the root")
            }
            Self::PortlessPeer { peer } => {
                write!(f, "the journal does not record the port on peer {peer}")
            }
            Self::RefusedVerb { key, verdict } => write!(f, "verb `{key}` is {verdict}"),
            Self::NoPolicyRow { key } => write!(f, "verb `{key}` has no policy row"),
        }
    }
}

/// Lifts `journal` entry by entry, stopping at the first entry with no model action or with
/// a verb the policy does not accept (ADR-0025 §1/§2).
///
/// # Errors
///
/// Returns the first unliftable entry as a [`LiftFinding`] carrying the lifted prefix.
pub fn lift(journal: &RunJournal) -> Result<Vec<LiftedStep>, LiftFinding> {
    let mut steps = Vec::with_capacity(journal.len());
    for (index, record) in journal.iter().enumerate() {
        match lift_step(record) {
            Ok(step) => steps.push(step),
            Err(cause) => {
                return Err(LiftFinding {
                    steps,
                    index,
                    record: *record,
                    cause,
                });
            }
        }
    }
    Ok(steps)
}

fn lift_step(record: &ActuationRecord) -> Result<LiftedStep, LiftCause> {
    let action = action_of(record)?;
    let verbs = verbs_of(&action)
        .into_iter()
        .map(|key| match verb_verdict(&key) {
            Some(v) if v.starts_with("accepted") => Ok((key, v)),
            Some(verdict) => Err(LiftCause::RefusedVerb { key, verdict }),
            None => Err(LiftCause::NoPolicyRow { key }),
        })
        .collect::<Result<_, _>>()?;
    Ok(LiftedStep { action, verbs })
}

fn action_of(record: &ActuationRecord) -> Result<ModelAction, LiftCause> {
    let create = |fam, container: Option<DprcId>| ModelAction::CreateObject {
        fam,
        container: dprc(container.unwrap_or(ROOT_CONTAINER)),
    };
    Ok(match *record {
        ActuationRecord::DpniCreated { container, .. } => create(Family::Dpni, container),
        ActuationRecord::PoolObjectCreated { object, container }
        | ActuationRecord::DpseciCreated { object, container }
        | ActuationRecord::DpswCreated { object, container }
        | ActuationRecord::DpdmuxCreated { object, container } => {
            create(object.family(), container)
        }
        ActuationRecord::DprcCreated { dprc } => {
            return Err(LiftCause::UnjournaledParent { dprc });
        }
        ActuationRecord::Connected {
            ancestor,
            dpni,
            peer,
        } => {
            root_ancestor(ancestor)?;
            ModelAction::ConnectEdge {
                a: EndpointRef {
                    obj: obj(ObjectRef::new(Family::Dpni, dpni.into_inner())),
                    port: 0,
                },
                b: single_port(peer)?,
            }
        }
        ActuationRecord::SwitchPortConnected {
            ancestor,
            dpsw,
            ifx,
            peer,
        } => {
            root_ancestor(ancestor)?;
            ModelAction::ConnectEdge {
                a: EndpointRef {
                    obj: obj(dpsw),
                    port: ifx,
                },
                b: single_port(peer)?,
            }
        }
        ActuationRecord::DpniBound { dpni } => ModelAction::KernelBind {
            obj: obj(ObjectRef::new(Family::Dpni, dpni.into_inner())),
        },
        ActuationRecord::DprcBound { dprc } => {
            return Err(LiftCause::UnjournaledBindFlavor { dprc });
        }
    })
}

fn obj(o: ObjectRef) -> ObjRef {
    ObjRef {
        fam: o.family(),
        num: o.ordinal(),
    }
}

fn dprc(d: DprcId) -> ObjRef {
    obj(ObjectRef::new(Family::Dprc, d.into_inner()))
}

/// The model connects at the root only; another ancestor is an operand it cannot express.
fn root_ancestor(ancestor: DprcId) -> Result<(), LiftCause> {
    if ancestor == ROOT_CONTAINER {
        Ok(())
    } else {
        Err(LiftCause::NonRootAncestor { ancestor })
    }
}

/// A journaled peer carries no port, so only a single-port peer lifts to an endpoint.
fn single_port(peer: ObjectRef) -> Result<EndpointRef, LiftCause> {
    if matches!(peer.family(), Family::Dpsw | Family::Dpdmux) {
        return Err(LiftCause::PortlessPeer { peer });
    }
    Ok(EndpointRef {
        obj: obj(peer),
        port: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn journal(records: &[ActuationRecord]) -> RunJournal {
        let mut j = RunJournal::new();
        for r in records {
            j.append(*r, Vec::new());
        }
        j
    }

    #[test]
    fn a_switch_port_edge_lifts_with_its_interface() {
        let dpsw = ObjectRef::new(Family::Dpsw, 2);
        let peer = ObjectRef::new(Family::Dpmac, 5);
        let steps = lift(&journal(&[ActuationRecord::SwitchPortConnected {
            ancestor: ROOT_CONTAINER,
            dpsw,
            ifx: 3,
            peer,
        }]))
        .unwrap();
        assert_eq!(
            steps[0].action,
            ModelAction::ConnectEdge {
                a: EndpointRef {
                    obj: obj(dpsw),
                    port: 3
                },
                b: EndpointRef {
                    obj: obj(peer),
                    port: 0
                },
            }
        );
        assert_eq!(steps[0].verbs[0].0, "dprc connect");
    }

    #[test]
    fn an_under_determined_entry_stops_the_lift_at_its_index() {
        let dpni = dpaa2_api::core::model::DpniId::new(4);
        let records = [
            ActuationRecord::DpniBound { dpni },
            ActuationRecord::Connected {
                ancestor: ROOT_CONTAINER,
                dpni,
                peer: ObjectRef::new(Family::Dpsw, 1),
            },
            ActuationRecord::DprcCreated {
                dprc: DprcId::new(2),
            },
        ];
        let err = lift(&journal(&records)).unwrap_err();
        assert_eq!((err.index, err.record), (1, records[1]));
        assert_eq!(
            err.cause,
            LiftCause::PortlessPeer {
                peer: ObjectRef::new(Family::Dpsw, 1)
            }
        );
        assert_eq!(
            err.steps,
            lift(&journal(&records[..1])).unwrap(),
            "the prefix before the stop survives"
        );
        let err = lift(&journal(&records[2..])).unwrap_err();
        assert_eq!(err.index, 0);
        assert_eq!(err.steps, vec![]);
        assert_eq!(
            err.cause,
            LiftCause::UnjournaledParent {
                dprc: DprcId::new(2)
            }
        );
    }

    #[test]
    fn a_non_root_ancestor_is_named_in_the_finding() {
        let ancestor = DprcId::new(3);
        let err = lift(&journal(&[ActuationRecord::SwitchPortConnected {
            ancestor,
            dpsw: ObjectRef::new(Family::Dpsw, 2),
            ifx: 0,
            peer: ObjectRef::new(Family::Dpmac, 5),
        }]))
        .unwrap_err();
        assert_eq!(err.cause, LiftCause::NonRootAncestor { ancestor });
        assert_eq!(
            err.cause.to_string(),
            format!("the edge was issued at {ancestor}, not the root")
        );
    }
}
