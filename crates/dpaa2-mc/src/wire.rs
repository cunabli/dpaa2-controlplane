//! The restool leg of the wire-primitive port (mc-portal-backend design D16).
//!
//! One [`Primitive`] is one restool invocation (the portal-open retry aside), rendered
//! through the same argv builders the intent verbs use, so restool ergonomics stay
//! single-sourced. The arms are hand-authored: restool's per-family quirks (dpdbg's
//! argument-free create and destroy) stay visible here rather than generated away.

use std::collections::BTreeMap;

use dpaa2_api::contract::{
    Actuated, Applied, CreateShape, DpdmuxDetail, DpswIfFace, Evidence, PortFace, PortReadout,
    Primitive, Probe, Readback, WireControl, WireRead,
};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::families::dpdcei::Engine;
use dpaa2_api::families::dpsw::IfLinkState;

use crate::restool::{
    DPDMUX_COUNTERS, RestoolMc, SYNC_ARGV, assemble_dpdmux_detail, assemble_dpsw_detail,
    assign_argv, classify_if_counters, connect_argv, created_ref, destroy_argv, disconnect_argv,
    set_label_argv, set_locked_argv, set_mac_argv, unassign_argv,
};
use crate::runner::Runner;

/// The restool create flags a family takes when a suite states none, beyond the
/// container. Empty means a bare create on MC defaults (the V-*-1 bare-create probes rely
/// on that). The batch-script renderer reads the same table, so committed suites and the
/// online driver issue identical creates.
#[must_use]
pub fn default_create_flags(family: Family) -> &'static [&'static str] {
    match family {
        // dpio.md / ls-addni: local channel, 8 priorities.
        Family::Dpio => &["--channel-mode=DPIO_LOCAL_CHANNEL", "--num-priorities=8"],
        // dpcon.md / ls-addni: 2 priorities.
        Family::Dpcon => &["--num-priorities=2"],
        // restool has no bare dpseci create either: dpseci_commands.c
        // rejects a create that sets neither queue count nor priorities,
        // and the two must agree in length. These are restool's own
        // documented example values.
        Family::Dpseci => &["--num-queues=2", "--priorities=2,4"],
        // restool has no bare dpdcei create: dpdcei_commands.c rejects a
        // create that omits either flag, so these are mandatory, not a
        // recipe. Engine and priority are ours; the rest stays MC default.
        Family::Dpdcei => &["--engine=DPDCEI_ENGINE_DECOMPRESSION", "--priority=1"],
        // restool accepts a bare dpsw create, but the kernel then refuses
        // the object: dpaa2_switch_supports_cpu_traffic (dpaa2-switch.h)
        // demands the control interface enabled and both the flooding and
        // broadcast domains scoped per FDB, and restool's silent defaults
        // are the other value in each case (dpsw_commands.c leaves both
        // configs 0 = PER_VLAN / PER_OBJECT). num-ifs is pinned to the
        // model's endpointPorts rather than restool's undefaulted 4.
        Family::Dpsw => &[
            "--num-ifs=2",
            "--flooding-cfg=DPSW_FLOODING_PER_FDB",
            "--broadcast-cfg=DPSW_BROADCAST_PER_FDB",
        ],
        // restool mandates --num-ifs for a dpdmux (dpdmux_commands.c),
        // and the count excludes the uplink: 1 downlink plus interface 0
        // is the model's 2 endpoint ports. Demux method is left to
        // restool's C_VLAN_MAC default, which the evb driver accepts.
        Family::Dpdmux => &["--num-ifs=1"],
        _ => &[],
    }
}

/// restool's dpdbg create, which takes no container and no id (`restool/dpdbg_commands.c`
/// `cmd_dpdbg_create`).
const DPDBG_CREATE_ARGV: [&str; 3] = ["--script", "dpdbg", "create"];

/// The typed refusal of a create that states both restool flags and a shape
/// (portal-carried-surface ruling R2 on bead dpaa2-controlplane-teb.8).
pub(crate) fn both_flags_and_shape() -> Error {
    Error::Config("a create states restool flags or a shape, never both".to_owned())
}

/// The typed refusal of a create whose shape belongs to another family than `family`.
pub(crate) fn foreign_shape(family: Family) -> Error {
    Error::Config(format!(
        "a {} create carries another family's shape",
        family.as_str()
    ))
}

/// The typed refusal of a dpmac create whose flags are not exactly `--mac-id=<id>`
/// (`restool/dpmac_commands.c`:79-110).
pub(crate) fn dpmac_create_flags(got: &[String]) -> Error {
    Error::Config(format!(
        "a dpmac create carries exactly --mac-id=<id>; got {got:?}"
    ))
}

/// Splits a restool error into the nested outcome: spawn, signal, and portal-busy
/// failures decided nothing and ride the outer `Err`; everything else is a refusal.
pub(crate) fn nest(r: Result<Applied, Error>) -> Result<Result<Applied, Error>, Error> {
    match r {
        Err(e @ (Error::Backend(_) | Error::Io(_) | Error::PortalBusy { .. })) => Err(e),
        other => Ok(other),
    }
}

impl<R: Runner> RestoolMc<R> {
    fn wire_run(&self, argv: &[String], evidence: &mut Vec<Evidence>) -> Result<String, Error> {
        let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
        self.run_verb_into(&arg_refs, evidence)
    }

    /// A shaped create's argv. A dpni create names its container only outside the shim's
    /// own; restool's dpsw, dpdmux, dpseci, and pool creates always name it, as their
    /// composites render them.
    fn shape_argv(
        &self,
        shape: &CreateShape,
        container: dpaa2_api::core::model::DprcId,
    ) -> Vec<String> {
        let name = container.to_string();
        match shape {
            CreateShape::Dpni(cfg) => self.dpni_create_argv(cfg, container),
            CreateShape::Dpsw(cfg) => crate::restool::build_dpsw_create_args(cfg, &name),
            CreateShape::Dpdmux(cfg) => crate::restool::build_dpdmux_create_args(cfg, &name),
            CreateShape::Dpseci(cfg) => crate::restool::dpseci_create_args(cfg, &name),
            CreateShape::Dpbp => crate::restool::script_create_argv(Family::Dpbp, &[], &name),
            CreateShape::Dpmcp => crate::restool::script_create_argv(Family::Dpmcp, &[], &name),
            CreateShape::Dpcon(priorities) => {
                let prio = format!("--num-priorities={}", priorities.get());
                crate::restool::script_create_argv(Family::Dpcon, &[&prio], &name)
            }
            CreateShape::Dpio(cfg) => crate::restool::dpio_create_argv(*cfg, &name),
            // Every operand rides its own flag; dpci never emits `--options` (DPCI-I2).
            CreateShape::Dpci(priorities) => {
                let prio = format!("--num-priorities={}", priorities.get());
                crate::restool::script_create_argv(Family::Dpci, &[&prio], &name)
            }
            CreateShape::Dpdcei(cfg) => {
                let engine = match cfg.engine {
                    Engine::Compression => "--engine=DPDCEI_ENGINE_COMPRESSION",
                    Engine::Decompression => "--engine=DPDCEI_ENGINE_DECOMPRESSION",
                };
                let prio = format!("--priority={}", cfg.priority.get());
                crate::restool::script_create_argv(Family::Dpdcei, &[engine, &prio], &name)
            }
            CreateShape::Dpdmai(cfg) => {
                let queues = format!("--num-queues={}", cfg.num_queues.get());
                let [p1, p2] = cfg
                    .priorities
                    .map(dpaa2_api::families::dpdmai::Priority::get);
                let prio = format!("--priorities={p1},{p2}");
                crate::restool::script_create_argv(Family::Dpdmai, &[&queues, &prio], &name)
            }
            CreateShape::Dprtc => crate::restool::script_create_argv(Family::Dprtc, &[], &name),
            CreateShape::Dpdbg => DPDBG_CREATE_ARGV.map(str::to_owned).to_vec(),
        }
    }

    fn take(&self, step: &Primitive, evidence: &mut Vec<Evidence>) -> Result<Applied, Error> {
        let flags_or = |flags: &Option<_>, family| -> Vec<String> {
            match flags {
                Some(f) => dpaa2_api::contract::RestoolCreateFlags::as_slice(f).to_vec(),
                None => default_create_flags(family)
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect(),
            }
        };
        let argv = match step {
            Primitive::CreateContainer { parent, flags } => {
                // The create output names the pool-assigned child; restool cannot pin it.
                let mut argv: Vec<String> =
                    ["--script", "dprc", "create"].map(str::to_owned).to_vec();
                argv.push(parent.to_string());
                argv.extend(flags_or(flags, Family::Dprc));
                let out = self.wire_run(&argv, evidence)?;
                return created_ref(Family::Dprc, &out).map(Applied::Created);
            }
            // restool's dpdbg create takes no arguments at all: it pins the
            // container to the root and the id to 0 itself (dpdbg_commands.c,
            // cmd_dpdbg_create) and rejects --container as an unrecognized
            // option. `--script` still applies — it is a restool-global flag,
            // and print_new_obj honors it — so the output stays the bare name.
            // A shaped dpdbg create takes the shaped path, which refuses a foreign shape.
            Primitive::Create {
                family: Family::Dpdbg,
                flags,
                shape: None,
                ..
            } => {
                let mut argv: Vec<String> = DPDBG_CREATE_ARGV.map(str::to_owned).to_vec();
                if let Some(f) = flags {
                    argv.extend(f.as_slice().iter().cloned());
                }
                let out = self.wire_run(&argv, evidence)?;
                return created_ref(Family::Dpdbg, &out).map(Applied::Created);
            }
            Primitive::Create {
                flags: Some(_),
                shape: Some(_),
                ..
            } => return Err(both_flags_and_shape()),
            Primitive::Create {
                family,
                container,
                shape: Some(shape),
                ..
            } if shape.family() == *family => {
                let argv = self.shape_argv(shape, *container);
                let out = self.wire_run(&argv, evidence)?;
                return created_ref(*family, &out).map(Applied::Created);
            }
            Primitive::Create {
                family,
                shape: Some(_),
                ..
            } => return Err(foreign_shape(*family)),
            Primitive::Create {
                family,
                container,
                flags,
                shape: None,
            } => {
                let flags = flags_or(flags, *family);
                let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
                let argv = crate::restool::script_create_argv(*family, &flags, container);
                let out = self.wire_run(&argv, evidence)?;
                return created_ref(*family, &out).map(Applied::Created);
            }
            Primitive::SetMac { dpni, mac } => set_mac_argv(*dpni, *mac),
            Primitive::Assign {
                parent,
                object,
                child,
            } => assign_argv(parent, object, Some(*child), None),
            Primitive::Unassign {
                parent,
                object,
                child,
            } => unassign_argv(*parent, *child, *object),
            Primitive::SetPlugged {
                container,
                object,
                plugged,
            } => assign_argv(container, object, None, Some(*plugged)),
            Primitive::Connect { ancestor, a, b } => connect_argv(ancestor, a, b),
            Primitive::Disconnect { ancestor, endpoint } => disconnect_argv(ancestor, endpoint),
            // The verify oracle's `dprc sync`; production rescans by bus write (ruling R-3.7-2).
            Primitive::Rescan => SYNC_ARGV.map(str::to_owned).to_vec(),
            Primitive::SetLocked { container, locked } => set_locked_argv(*container, *locked),
            Primitive::SetLabel { object, label, .. } => set_label_argv(object, label),
            // Same restool law on the way out: dpdbg destroy names no object,
            // because restool destroys id 0 by definition and refuses an
            // argument (dpdbg_commands.c, cmd_dpdbg_destroy).
            Primitive::Destroy { object } if object.family() == Family::Dpdbg => {
                vec!["dpdbg".to_owned(), "destroy".to_owned()]
            }
            Primitive::Destroy { object } => destroy_argv(object.family(), object),
        };
        self.wire_run(&argv, evidence)?;
        Ok(Applied::Done)
    }
}

/// The far end of each of the first `interfaces` interfaces, from the face and link `port`
/// reads for an index; an index it lacks is unobservable.
fn port_faces<'a>(
    interfaces: u32,
    port: impl Fn(u32) -> Option<(&'a DpswIfFace, Option<IfLinkState>)>,
) -> BTreeMap<u32, PortFace> {
    (0..interfaces)
        .map(|k| {
            let read = port(k);
            let face = PortFace {
                face: read.map_or(DpswIfFace::Unobservable, |(face, _)| face.clone()),
                link: read.and_then(|(_, link)| link),
            };
            (k, face)
        })
        .collect()
}

/// restool has no standalone dprc read for an endpoint's far end: `dpdmux info` is the one
/// verb that reads a dpdmux's ports, so each probe projects its half of that one spawn, and the
/// halves recompose restool's own assembly field for field (portal-carried-surface design D4).
/// The tier-C families follow the same law: one `info` spawn per family, each probe
/// projecting its part (tier-c-families design D8).
impl<R: Runner> WireRead for RestoolMc<R> {
    fn read(&self, probe: &Probe) -> Result<Readback, Error> {
        let dpdmux =
            |object| Ok::<_, Error>(assemble_dpdmux_detail(&self.observe_dpdmux_info(object)?));
        Ok(match probe {
            Probe::DpdmuxAttributes { dpdmux: object } => {
                Readback::DpdmuxAttributes(DpdmuxDetail {
                    plugged: None,
                    ifaces: BTreeMap::new(),
                    ..dpdmux(object)?
                })
            }
            // A switch's facts project its own `dpsw info` spawn; it prints no plugged bit.
            Probe::DprcFacts { object, interfaces } if object.family() == Family::Dpsw => {
                let detail = assemble_dpsw_detail(&self.observe_dpsw_info(object)?);
                Readback::DprcFacts {
                    plugged: None,
                    ports: port_faces(*interfaces, |k| {
                        detail.ifaces.get(&k).map(|p| (&p.face, p.link))
                    }),
                }
            }
            Probe::DprcFacts { object, .. } if object.family() != Family::Dpdmux => {
                return Err(Error::NotCarried {
                    method: "wire read dprc facts",
                });
            }
            Probe::DprcFacts { object, interfaces } => {
                let detail = dpdmux(object)?;
                Readback::DprcFacts {
                    plugged: detail.plugged,
                    ports: port_faces(*interfaces, |k| {
                        detail.ifaces.get(&k).map(|p| (&p.face, p.link))
                    }),
                }
            }
            Probe::DpdmuxPorts {
                dpdmux: object,
                interfaces,
                ..
            } => {
                let detail = dpdmux(object)?;
                Readback::DpdmuxPorts(
                    (0..*interfaces)
                        .map(|k| {
                            let port = detail.ifaces.get(&k);
                            let readout = PortReadout {
                                max_frame_length: port.and_then(|p| p.max_frame_length),
                                counters: port.map_or_else(
                                    || classify_if_counters(&DPDMUX_COUNTERS, &[]),
                                    |p| p.counters.clone(),
                                ),
                            };
                            (k, readout)
                        })
                        .collect(),
                )
            }
            Probe::DpciAttributes { dpci } => {
                Readback::DpciAttributes(self.observe_dpci_info(dpci)?.attributes)
            }
            Probe::DpciPeer { dpci } => Readback::DpciPeer(self.observe_dpci_info(dpci)?.peer),
            Probe::DpciLinkState { dpci } => {
                Readback::DpciLinkState(self.observe_dpci_info(dpci)?.up)
            }
            Probe::DpdceiAttributes { dpdcei } => {
                Readback::DpdceiAttributes(self.observe_dpdcei_info(dpdcei)?)
            }
            Probe::DpdmaiAttributes { dpdmai } => {
                Readback::DpdmaiAttributes(self.observe_dpdmai_info(dpdmai)?)
            }
            Probe::DprtcAttributes { dprtc } => {
                Readback::DprtcAttributes(self.observe_dprtc_info(dprtc)?)
            }
        })
    }
}

impl<R: Runner> WireControl for RestoolMc<R> {
    fn actuate(&self, step: &Primitive) -> Actuated {
        let mut evidence = Vec::new();
        let outcome = nest(self.take(step, &mut evidence));
        Actuated { outcome, evidence }
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use std::cell::RefCell;

    use dpaa2_api::contract::{Act, Applied, McControl, RestoolCreateFlags, RestoolInvocation};
    use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, Endpoint, MacAddr, ObjectRef};
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::families::dpdmux::KERNEL_CFG;
    use dpaa2_api::families::dpio::Priorities;
    use dpaa2_api::families::dpni::DpniCfg;
    use dpaa2_api::families::verbs::{
        self, DpdmuxCreate, DpniConnect, DpniCreate, DpswCreate, LegacyDpbpCreate,
        LegacyDpconCreate, LegacyDpioCreate, LegacyDpmcpCreate, LegacyDpseciCreate,
    };

    use super::*;
    use crate::runner::RunOutcome;

    /// Answers every invocation with exit 0, naming a `--script` create's object
    /// `<family>.7`, and keeps every argv.
    #[derive(Default)]
    struct Echo {
        calls: RefCell<Vec<Vec<String>>>,
        stderr: &'static str,
        code: Option<i32>,
    }

    impl Echo {
        fn ok() -> Self {
            Self {
                code: Some(0),
                ..Self::default()
            }
        }

        fn take(&self) -> Vec<Vec<String>> {
            std::mem::take(&mut *self.calls.borrow_mut())
        }
    }

    impl Runner for Echo {
        fn run(&self, args: &[&str]) -> Result<String, Error> {
            Ok(self.run_capture(args)?.stdout)
        }

        fn run_capture(&self, args: &[&str]) -> Result<RunOutcome, Error> {
            self.calls
                .borrow_mut()
                .push(args.iter().map(|s| (*s).to_owned()).collect());
            let stdout = if args.first() == Some(&"--script") {
                format!("{}.7\n", args[1])
            } else {
                String::new()
            };
            Ok(RunOutcome {
                stdout,
                stderr: self.stderr.to_owned(),
                code: self.code,
            })
        }
    }

    fn mc(runner: Echo) -> RestoolMc<Echo> {
        RestoolMc::with_runner(runner, DprcId::new(1))
    }

    fn dpni(n: u32) -> ObjectRef {
        ObjectRef::new(Family::Dpni, n)
    }

    /// One of every primitive shape, the gap families included.
    fn every_primitive() -> Vec<Primitive> {
        let root = FakeBackend::DEFAULT_ROOT;
        let mut steps = vec![
            Primitive::CreateContainer {
                parent: root,
                flags: None,
            },
            Primitive::SetMac {
                dpni: DpniId::new(5),
                mac: MacAddr::new([2, 0, 0, 0, 0, 1]),
            },
            Primitive::Assign {
                parent: root,
                object: dpni(5),
                child: DprcId::new(2),
            },
            Primitive::Unassign {
                parent: root,
                object: dpni(5),
                child: DprcId::new(2),
            },
            Primitive::SetPlugged {
                container: root,
                object: dpni(5),
                plugged: true,
            },
            Primitive::Connect {
                ancestor: root,
                a: Endpoint::new(ObjectRef::new(Family::Dpsw, 0), Some(1)),
                b: Endpoint::new(ObjectRef::new(Family::Dpmac, 4), None),
            },
            Primitive::Disconnect {
                ancestor: root,
                endpoint: Endpoint::new(ObjectRef::new(Family::Dpci, 0), None),
            },
            Primitive::Rescan,
            Primitive::SetLocked {
                container: DprcId::new(2),
                locked: true,
            },
            Primitive::SetLabel {
                container: root,
                object: dpni(5),
                label: ConstructName::from("t"),
            },
        ];
        steps.push(Primitive::Create {
            family: Family::Dpni,
            container: root,
            flags: None,
            shape: Some(CreateShape::Dpni(DpniCfg::defaults())),
        });
        steps.push(Primitive::Create {
            family: Family::Dpsw,
            container: root,
            flags: None,
            shape: Some(CreateShape::Dpsw(dpsw_cfg())),
        });
        steps.push(Primitive::Create {
            family: Family::Dpdmux,
            container: root,
            flags: None,
            shape: Some(CreateShape::Dpdmux(KERNEL_CFG)),
        });
        steps.push(Primitive::Create {
            family: Family::Dpseci,
            container: root,
            flags: None,
            shape: Some(CreateShape::Dpseci(dpseci_cfg())),
        });
        for shape in pool_shapes().into_iter().chain(tier_c_shapes()) {
            steps.push(Primitive::Create {
                family: shape.family(),
                container: root,
                flags: None,
                shape: Some(shape),
            });
        }
        for family in dpaa2_api::core::family::ALL_FAMILIES {
            steps.push(Primitive::Create {
                family,
                container: root,
                flags: None,
                shape: None,
            });
            steps.push(Primitive::Destroy {
                object: ObjectRef::new(family, 3),
            });
        }
        steps
    }

    /// Restool carries every primitive shape: nothing lands on a not-carried refusal, and
    /// each step leaves its raw run as evidence.
    #[test]
    fn restool_carries_every_primitive_with_evidence() {
        let mc = mc(Echo::ok());
        for step in every_primitive() {
            let a = mc.actuate(&step);
            assert!(matches!(a.outcome, Ok(Ok(_))), "{step:?}: {:?}", a.outcome);
            assert_eq!(a.evidence.len(), 1, "{step:?} is one restool invocation");
        }
    }

    /// The dpdbg quirks live here now: create takes no argument, destroy names no
    /// object; the other root singleton (dprtc) keeps both.
    #[test]
    fn dpdbg_create_and_destroy_render_bare() {
        let mc = mc(Echo::ok());
        let run = |step: Primitive| {
            mc.actuate(&step);
            mc.runner().take().remove(0)
        };
        assert_eq!(
            run(Primitive::Create {
                family: Family::Dpdbg,
                container: FakeBackend::DEFAULT_ROOT,
                flags: None,
                shape: None,
            }),
            ["--script", "dpdbg", "create"]
        );
        assert_eq!(
            run(Primitive::Destroy {
                object: ObjectRef::new(Family::Dpdbg, 0),
            }),
            ["dpdbg", "destroy"]
        );
        assert_eq!(
            run(Primitive::Create {
                family: Family::Dprtc,
                container: FakeBackend::DEFAULT_ROOT,
                flags: None,
                shape: None,
            }),
            ["--script", "dprtc", "create", "--container=dprc.1"]
        );
        assert_eq!(
            run(Primitive::Destroy {
                object: ObjectRef::new(Family::Dprtc, 0),
            }),
            ["dprtc", "destroy", "dprtc.0"]
        );
    }

    /// A plan's raw flags replace the default table verbatim; a create with none takes the
    /// table, and the created object comes back typed.
    #[test]
    fn create_flags_pass_through_unchanged() {
        let mc = mc(Echo::ok());
        let a = mc.actuate(&Primitive::Create {
            family: Family::Dpio,
            container: FakeBackend::DEFAULT_ROOT,
            flags: Some(RestoolCreateFlags::new(vec![
                "--channel-mode=DPIO_NO_CHANNEL".to_owned(),
                "--num-priorities=8".to_owned(),
            ])),
            shape: None,
        });
        assert_eq!(
            a.outcome.unwrap().unwrap(),
            Applied::Created(ObjectRef::new(Family::Dpio, 7))
        );
        mc.actuate(&Primitive::Create {
            family: Family::Dpio,
            container: FakeBackend::DEFAULT_ROOT,
            flags: None,
            shape: None,
        });
        assert_eq!(
            mc.runner().take(),
            vec![
                vec![
                    "--script",
                    "dpio",
                    "create",
                    "--channel-mode=DPIO_NO_CHANNEL",
                    "--num-priorities=8",
                    "--container=dprc.1",
                ],
                vec![
                    "--script",
                    "dpio",
                    "create",
                    "--channel-mode=DPIO_LOCAL_CHANNEL",
                    "--num-priorities=8",
                    "--container=dprc.1",
                ],
            ]
        );
    }

    /// A dpni shape renders restool's dpni create, naming the container only when it is not
    /// the shim's own; a shape beside flags, or on another family, refuses typed before any
    /// run (rulings R2, R6 on bead dpaa2-controlplane-teb.8).
    #[test]
    fn a_dpni_shape_renders_the_dpni_create() {
        let mc = mc(Echo::ok());
        let shape = || Some(CreateShape::Dpni(DpniCfg::defaults()));
        let create = |container, flags, family| Primitive::Create {
            family,
            container,
            flags,
            shape: shape(),
        };
        let a = mc.actuate(&create(FakeBackend::DEFAULT_ROOT, None, Family::Dpni));
        assert_eq!(
            a.outcome.unwrap().unwrap(),
            Applied::Created(ObjectRef::new(Family::Dpni, 7))
        );
        mc.actuate(&create(DprcId::new(2), None, Family::Dpni));
        let calls = mc.runner().take();
        assert_eq!(calls[0][..3], ["--script", "dpni", "create"]);
        assert!(calls[0][3].starts_with("--num-queues="), "{:?}", calls[0]);
        assert!(!calls[0].iter().any(|a| a.starts_with("--container")));
        assert_eq!(calls[1][..calls[1].len() - 1], calls[0][..]);
        assert_eq!(calls[1].last().unwrap(), "--container=dprc.2");

        let flags = Some(RestoolCreateFlags::new(vec!["--x".to_owned()]));
        for step in [
            create(FakeBackend::DEFAULT_ROOT, flags, Family::Dpni),
            create(FakeBackend::DEFAULT_ROOT, None, Family::Dpbp),
        ] {
            let a = mc.actuate(&step);
            assert!(matches!(a.outcome, Ok(Err(Error::Config(_)))), "{step:?}");
        }
        assert_eq!(mc.runner().take(), Vec::<Vec<String>>::new());
    }

    // A dpmac create's mac id rides restool's own flag, before the container.
    #[test]
    fn a_dpmac_create_renders_its_mac_id_flag() {
        let mc = mc(Echo::ok());
        mc.actuate(&Primitive::Create {
            family: Family::Dpmac,
            container: FakeBackend::DEFAULT_ROOT,
            flags: Some(RestoolCreateFlags::new(vec!["--mac-id=5".to_owned()])),
            shape: None,
        });
        assert_eq!(
            mc.runner().take(),
            vec![vec![
                "--script",
                "dpmac",
                "create",
                "--mac-id=5",
                "--container=dprc.1",
            ]]
        );
    }

    /// A kernel-bindable two-port dpsw block, as the planner compiles one.
    fn dpsw_cfg() -> dpaa2_api::families::dpsw::DpswCfg {
        dpaa2_api::plan::dpsw::cfg_from_attributes(&dpaa2_api::intent::compiled::Attributes::Dpsw {
            num_ifs: 2,
            max_fdbs: 2,
            max_fdb_entries: 1024,
            per_fdb_flooding: true,
            per_fdb_broadcast: true,
            ctrl_if: true,
        })
        .expect("bindable")
    }

    /// A dpsw shape renders restool's dpsw create, which always names its container
    /// (ruling R2 on bead dpaa2-controlplane-teb.8, applied on bead dpaa2-controlplane-teb.9).
    #[test]
    fn a_dpsw_shape_renders_the_dpsw_create() {
        let mc = mc(Echo::ok());
        let a = mc.actuate(&Primitive::Create {
            family: Family::Dpsw,
            container: DprcId::new(2),
            flags: None,
            shape: Some(CreateShape::Dpsw(dpsw_cfg())),
        });
        assert_eq!(
            a.outcome.unwrap().unwrap(),
            Applied::Created(ObjectRef::new(Family::Dpsw, 7))
        );
        assert_eq!(
            mc.runner().take(),
            [crate::restool::build_dpsw_create_args(
                &dpsw_cfg(),
                "dprc.2"
            )]
        );
    }

    /// A dpdmux shape renders restool's dpdmux create, which always names its container
    /// (ruling R2 on bead dpaa2-controlplane-teb.8, applied on bead dpaa2-controlplane-teb.10).
    #[test]
    fn a_dpdmux_shape_renders_the_dpdmux_create() {
        let mc = mc(Echo::ok());
        let a = mc.actuate(&Primitive::Create {
            family: Family::Dpdmux,
            container: DprcId::new(2),
            flags: None,
            shape: Some(CreateShape::Dpdmux(KERNEL_CFG)),
        });
        assert_eq!(
            a.outcome.unwrap().unwrap(),
            Applied::Created(ObjectRef::new(Family::Dpdmux, 7))
        );
        assert_eq!(
            mc.runner().take(),
            [crate::restool::build_dpdmux_create_args(
                &KERNEL_CFG,
                "dprc.2"
            )]
        );
    }

    /// A three-queue dpseci block at the deployed priorities, no options.
    fn dpseci_cfg() -> dpaa2_api::families::dpseci::DpseciCfg {
        use dpaa2_api::families::dpseci::{DpseciCfg, OptionMask};
        DpseciCfg::new(OptionMask::empty(), 3, vec![2, 2, 2]).expect("in envelope")
    }

    /// A dpseci shape renders restool's dpseci create, which always names its container
    /// (ruling R2 on bead dpaa2-controlplane-teb.8, applied on bead dpaa2-controlplane-teb.11).
    #[test]
    fn a_dpseci_shape_renders_the_dpseci_create() {
        let mc = mc(Echo::ok());
        let a = mc.actuate(&Primitive::Create {
            family: Family::Dpseci,
            container: DprcId::new(2),
            flags: None,
            shape: Some(CreateShape::Dpseci(dpseci_cfg())),
        });
        assert_eq!(
            a.outcome.unwrap().unwrap(),
            Applied::Created(ObjectRef::new(Family::Dpseci, 7))
        );
        assert_eq!(
            mc.runner().take(),
            [crate::restool::dpseci_create_args(&dpseci_cfg(), "dprc.2")]
        );
    }

    /// The four pool shapes, dpcon and dpio at a non-default priority count, dpio without a
    /// channel.
    fn pool_shapes() -> [CreateShape; 4] {
        use dpaa2_api::families::dpio::{ChannelMode, DpioCfg, Priorities};
        let priorities = Priorities::new(5).expect("in range");
        [
            CreateShape::Dpbp,
            CreateShape::Dpmcp,
            CreateShape::Dpcon(priorities),
            CreateShape::Dpio(DpioCfg {
                mode: ChannelMode::NoChannel,
                priorities,
            }),
        ]
    }

    /// A pool shape renders the shim's own pool create, dpcon's priority count carried
    /// whole (rulings R-3.6-1 and R-3.6-2 on bead dpaa2-controlplane-teb.12).
    #[test]
    fn a_pool_shape_renders_the_pool_create() {
        let mc = mc(Echo::ok());
        let rendered = [
            vec!["--script", "dpbp", "create", "--container=dprc.2"],
            vec!["--script", "dpmcp", "create", "--container=dprc.2"],
            vec![
                "--script",
                "dpcon",
                "create",
                "--num-priorities=5",
                "--container=dprc.2",
            ],
            vec![
                "--script",
                "dpio",
                "create",
                "--channel-mode=DPIO_NO_CHANNEL",
                "--container=dprc.2",
                "--num-priorities=5",
            ],
        ];
        for (shape, argv) in pool_shapes().into_iter().zip(rendered) {
            let family = shape.family();
            let a = mc.actuate(&Primitive::Create {
                family,
                container: DprcId::new(2),
                flags: None,
                shape: Some(shape),
            });
            assert_eq!(
                a.outcome.unwrap().unwrap(),
                Applied::Created(ObjectRef::new(family, 7))
            );
            assert_eq!(mc.runner().take(), [argv]);
        }
    }

    /// One of each tier-C shape, every operand off its default; dpdcei in both engines.
    fn tier_c_shapes() -> [CreateShape; 6] {
        use dpaa2_api::families::{dpci, dpdcei, dpdmai};
        let dpdcei = |engine| {
            CreateShape::Dpdcei(dpdcei::DpdceiCfg {
                engine,
                priority: dpdcei::Priority::new(3).expect("in range"),
            })
        };
        let prio = |v| dpdmai::Priority::new(v).expect("in range");
        [
            CreateShape::Dpci(dpci::Priorities::new(2).expect("in range")),
            dpdcei(dpdcei::Engine::Compression),
            dpdcei(dpdcei::Engine::Decompression),
            CreateShape::Dpdmai(dpdmai::DpdmaiCfg {
                priorities: [prio(2), prio(4)],
                num_queues: dpdmai::NumQueues::new(5).expect("in range"),
            }),
            CreateShape::Dprtc,
            CreateShape::Dpdbg,
        ]
    }

    /// A tier-C shape renders every operand as an explicit flag, so no create reaches an
    /// MC default; dpci never emits `--options` (DPCI-I2, DPDMAI-I5;
    /// tier-c-families design D4). dprtc is bare, and dpdbg keeps restool's argument-free
    /// create.
    #[test]
    fn a_tier_c_shape_renders_every_operand() {
        let mc = mc(Echo::ok());
        let rendered = [
            vec![
                "--script",
                "dpci",
                "create",
                "--num-priorities=2",
                "--container=dprc.2",
            ],
            vec![
                "--script",
                "dpdcei",
                "create",
                "--engine=DPDCEI_ENGINE_COMPRESSION",
                "--priority=3",
                "--container=dprc.2",
            ],
            vec![
                "--script",
                "dpdcei",
                "create",
                "--engine=DPDCEI_ENGINE_DECOMPRESSION",
                "--priority=3",
                "--container=dprc.2",
            ],
            vec![
                "--script",
                "dpdmai",
                "create",
                "--num-queues=5",
                "--priorities=2,4",
                "--container=dprc.2",
            ],
            vec!["--script", "dprtc", "create", "--container=dprc.2"],
            vec!["--script", "dpdbg", "create"],
        ];
        for (shape, argv) in tier_c_shapes().into_iter().zip(rendered) {
            let family = shape.family();
            let a = mc.actuate(&Primitive::Create {
                family,
                container: DprcId::new(2),
                flags: None,
                shape: Some(shape),
            });
            assert_eq!(
                a.outcome.unwrap().unwrap(),
                Applied::Created(ObjectRef::new(family, 7))
            );
            let calls = mc.runner().take();
            assert!(!calls[0].iter().any(|a| a.starts_with("--options")));
            assert_eq!(calls, [argv]);
        }
    }

    /// A dpdbg create carrying another family's shape, or a shape beside flags, refuses
    /// typed before any run.
    #[test]
    fn a_dpdbg_create_refuses_a_foreign_shape() {
        let mc = mc(Echo::ok());
        for (flags, shape) in [
            (None, CreateShape::Dprtc),
            (
                Some(RestoolCreateFlags::new(vec!["--x".to_owned()])),
                CreateShape::Dpdbg,
            ),
        ] {
            let a = mc.actuate(&Primitive::Create {
                family: Family::Dpdbg,
                container: FakeBackend::DEFAULT_ROOT,
                flags,
                shape: Some(shape),
            });
            assert!(matches!(a.outcome, Ok(Err(Error::Config(_)))), "{a:?}");
        }
        assert_eq!(mc.runner().take(), Vec::<Vec<String>>::new());
    }

    /// A refusal is an inner `Err` with restool's own text beside it; a signal death
    /// decided nothing and is the outer `Err`.
    #[test]
    fn refusal_text_rides_the_evidence_and_transport_nests_outside() {
        let mc = mc(Echo {
            stderr: "MC error: No privilege (status 0x4)\n",
            code: Some(1),
            ..Echo::default()
        });
        let a = mc.actuate(&Primitive::Rescan);
        assert!(matches!(
            a.outcome,
            Ok(Err(Error::McStatus { status: 0x4 }))
        ));
        assert_eq!(
            a.evidence,
            vec![Evidence::Restool(RestoolInvocation {
                argv: vec!["dprc".to_owned(), "sync".to_owned()],
                stdout: String::new(),
                stderr: "MC error: No privilege (status 0x4)\n".to_owned(),
                code: Some(1),
            })]
        );

        let mc = mc_signal();
        let a = mc.actuate(&Primitive::Rescan);
        assert!(
            matches!(a.outcome, Err(Error::Backend(_))),
            "{:?}",
            a.outcome
        );
        assert_eq!(a.evidence.len(), 1);
    }

    /// An ambiguous portal refusal was decided, so it nests inner, never on the
    /// transport channel (mc-portal-backend design D9).
    #[test]
    fn nest_keeps_an_ambiguous_portal_refusal_inner() {
        let out = nest(Err(Error::PortalAmbiguous {
            errno: 19,
            status: Some(0x0c),
        }));
        assert!(
            matches!(out, Ok(Err(Error::PortalAmbiguous { errno: 19, .. }))),
            "{out:?}"
        );
    }

    fn mc_signal() -> RestoolMc<Echo> {
        mc(Echo {
            code: None,
            ..Echo::default()
        })
    }

    /// The sole invocation a primitive issues.
    fn prim(mc: &RestoolMc<Echo>, step: &Primitive) -> Vec<String> {
        mc.actuate(step);
        let mut calls = mc.runner().take();
        assert_eq!(calls.len(), 1, "{step:?}");
        calls.remove(0)
    }

    /// Every invocation a composite issues, in order.
    fn comp(mc: &RestoolMc<Echo>, f: &dyn Fn() -> Result<(), Error>) -> Vec<Vec<String>> {
        f().expect("composite");
        mc.runner().take()
    }

    /// The primitive a shaped create sends to `container`.
    fn shaped(family: Family, container: DprcId, shape: CreateShape) -> Primitive {
        Primitive::Create {
            family,
            container,
            flags: None,
            shape: Some(shape),
        }
    }

    /// The plug of `object` in `container`, as the verbs and the composites send it.
    fn plug_in(container: DprcId, object: ObjectRef) -> Primitive {
        Primitive::SetPlugged {
            container,
            object,
            plugged: true,
        }
    }

    /// The label stamp of `object` in `container`.
    fn label_in(container: DprcId, object: ObjectRef, label: &ConstructName) -> Primitive {
        Primitive::SetLabel {
            container,
            object,
            label: label.clone(),
        }
    }

    /// The acts a verb yields, in the order it yields them. A create makes `<family>.7`,
    /// the object `Echo` names.
    fn acts(verb: impl verbs::Issue) -> Vec<Primitive> {
        let carried = RefCell::new(Vec::new());
        verbs::issue(verb, |act: &Act| {
            carried.borrow_mut().push(act.as_command()?.clone());
            Ok(match act {
                Act::Command(Primitive::Create { family, .. }) => {
                    Applied::Created(ObjectRef::new(*family, 7))
                }
                _ => Applied::Done,
            })
        })
        .expect("the verb lands");
        carried.into_inner()
    }

    /// The pool, switch and demux creates: each restool method sends its verb's acts in the
    /// order the row states.
    fn pool_and_switch_creates_render_their_verb_rows(mc: &RestoolMc<Echo>) {
        let child = DprcId::new(2);
        let label = ConstructName::from("t");
        let prim = |step: Primitive| prim(mc, &step);
        let comp = |f: &dyn Fn() -> Result<(), Error>| comp(mc, f);
        let same = |c: Vec<Vec<String>>, expect: Vec<Primitive>| {
            let rendered: Vec<Vec<String>> = expect.into_iter().map(prim).collect();
            assert_eq!(c, rendered);
        };

        // The pool families plug, then label, on restool (the legacy rows).
        let pool = ObjectRef::new(Family::Dpbp, 7);
        let c = comp(&|| mc.dpbp_create(Some(child), &label).map(drop));
        let expect = vec![
            shaped(Family::Dpbp, child, CreateShape::Dpbp),
            plug_in(child, pool),
            label_in(child, pool, &label),
        ];
        same(c, expect.clone());
        assert_eq!(acts(LegacyDpbpCreate::new(child, &label)), expect);

        let pool = ObjectRef::new(Family::Dpmcp, 7);
        let c = comp(&|| mc.dpmcp_create(Some(child), &label).map(drop));
        let expect = vec![
            shaped(Family::Dpmcp, child, CreateShape::Dpmcp),
            plug_in(child, pool),
            label_in(child, pool, &label),
        ];
        same(c, expect.clone());
        assert_eq!(acts(LegacyDpmcpCreate::new(child, &label)), expect);

        let priorities = Priorities::new(5).expect("in range");
        let pool = ObjectRef::new(Family::Dpcon, 7);
        let c = comp(&|| mc.dpcon_create(Some(child), priorities, &label).map(drop));
        let expect = vec![
            shaped(Family::Dpcon, child, CreateShape::Dpcon(priorities)),
            plug_in(child, pool),
            label_in(child, pool, &label),
        ];
        same(c, expect.clone());
        assert_eq!(
            acts(LegacyDpconCreate::new(child, &label, priorities)),
            expect
        );

        let dpio_cfg = dpaa2_api::families::dpio::default_dpio_cfg();
        let pool = ObjectRef::new(Family::Dpio, 7);
        let c = comp(&|| mc.dpio_create(Some(child), dpio_cfg, &label).map(drop));
        let expect = vec![
            shaped(Family::Dpio, child, CreateShape::Dpio(dpio_cfg)),
            plug_in(child, pool),
            label_in(child, pool, &label),
        ];
        same(c, expect.clone());
        assert_eq!(acts(LegacyDpioCreate::new(child, &label, dpio_cfg)), expect);

        let seci_cfg = dpseci_cfg();
        let pool = ObjectRef::new(Family::Dpseci, 7);
        let c = comp(&|| {
            mc.create_dpseci_in(Some(child), &seci_cfg, &label)
                .map(drop)
        });
        let expect = vec![
            shaped(Family::Dpseci, child, CreateShape::Dpseci(seci_cfg.clone())),
            plug_in(child, pool),
            label_in(child, pool, &label),
        ];
        same(c, expect.clone());
        assert_eq!(
            acts(LegacyDpseciCreate::new(child, &label, seci_cfg.clone())),
            expect
        );

        // A switch and a demux are labelled, never plugged.
        let sw_cfg = dpsw_cfg();
        let sw = ObjectRef::new(Family::Dpsw, 7);
        let c = comp(&|| mc.create_dpsw_in(Some(child), &sw_cfg, &label).map(drop));
        let expect = vec![
            shaped(Family::Dpsw, child, CreateShape::Dpsw(sw_cfg.clone())),
            label_in(child, sw, &label),
        ];
        same(c, expect.clone());
        assert_eq!(acts(DpswCreate::new(child, &label, sw_cfg.clone())), expect);

        let c = comp(&|| {
            mc.create_dpdmux_in(Some(child), &KERNEL_CFG, &label)
                .map(drop)
        });
        let demux = ObjectRef::new(Family::Dpdmux, 7);
        let expect = vec![
            shaped(Family::Dpdmux, child, CreateShape::Dpdmux(KERNEL_CFG)),
            label_in(child, demux, &label),
        ];
        same(c, expect.clone());
        assert_eq!(acts(DpdmuxCreate::new(child, &label, KERNEL_CFG)), expect);
    }

    /// The topology, container and destroy verbs each render their one primitive.
    fn topology_and_destroy_render_one_primitive_each(mc: &RestoolMc<Echo>) {
        let root = FakeBackend::DEFAULT_ROOT;
        let child = DprcId::new(2);
        let dpni = |n: u32| ObjectRef::new(Family::Dpni, n);
        let prim = |step: Primitive| prim(mc, &step);
        let comp = |f: &dyn Fn() -> Result<(), Error>| comp(mc, f);

        let c = comp(&|| mc.dprc_connect(root, DpniId::new(5), ObjectRef::new(Family::Dpmac, 4)));
        assert_eq!(
            c[0],
            prim(Primitive::Connect {
                ancestor: root,
                a: Endpoint::new(dpni(5), None),
                b: Endpoint::new(ObjectRef::new(Family::Dpmac, 4), None),
            })
        );
        assert_eq!(c[1], prim(Primitive::Rescan));

        let sw = ObjectRef::new(Family::Dpsw, 0);
        let c = comp(&|| mc.connect_switch_port(root, sw, 1, ObjectRef::new(Family::Dpmac, 4)));
        assert_eq!(
            c[0],
            prim(Primitive::Connect {
                ancestor: root,
                a: Endpoint::new(sw, Some(1)),
                b: Endpoint::new(ObjectRef::new(Family::Dpmac, 4), None),
            })
        );

        let c = comp(&|| mc.dprc_disconnect(root, DpniId::new(5)));
        assert_eq!(
            c[0],
            prim(Primitive::Disconnect {
                ancestor: root,
                endpoint: Endpoint::new(dpni(5), None),
            })
        );

        let mac = MacAddr::new([2, 0, 0, 0, 0, 1]);
        let c = comp(&|| mc.set_mac(DpniId::new(5), mac));
        assert_eq!(
            c[0],
            prim(Primitive::SetMac {
                dpni: DpniId::new(5),
                mac
            })
        );

        let c = comp(&|| mc.dprc_assign(root, dpni(5), Some(child), None));
        assert_eq!(
            c[0],
            prim(Primitive::Assign {
                parent: root,
                object: dpni(5),
                child,
            })
        );
        let c = comp(&|| mc.dprc_assign(child, dpni(5), None, Some(false)));
        assert_eq!(
            c[0],
            prim(Primitive::SetPlugged {
                container: child,
                object: dpni(5),
                plugged: false,
            })
        );
        let c = comp(&|| mc.dprc_unassign(root, child, dpni(5)));
        assert_eq!(
            c[0],
            prim(Primitive::Unassign {
                parent: root,
                object: dpni(5),
                child,
            })
        );
        let c = comp(&|| mc.dprc_set_locked(child, true));
        assert_eq!(
            c[0],
            prim(Primitive::SetLocked {
                container: child,
                locked: true,
            })
        );

        let c = comp(&|| mc.destroy(DpniId::new(5)));
        assert_eq!(c[0], prim(Primitive::Destroy { object: dpni(5) }));
        let c = comp(&|| mc.dprc_destroy(child));
        assert_eq!(
            c[0],
            prim(Primitive::Destroy {
                object: ObjectRef::new(Family::Dprc, 2),
            })
        );
        let pool = ObjectRef::new(Family::Dpbp, 3);
        let c = comp(&|| mc.pool_destroy(&pool));
        assert_eq!(c[0], prim(Primitive::Destroy { object: pool }));
    }

    /// The verb table against the restool wire (change typed-orchestration, stage 2). Each
    /// family's create and the dpni connect carry their acts in the order written here, and
    /// the restool method sends the same invocations in that order. The topology, container
    /// and destroy verbs each render their one primitive.
    #[test]
    fn the_verb_table_renders_the_restool_steps() {
        let mc = mc(Echo::ok());
        let (root, child) = (FakeBackend::DEFAULT_ROOT, DprcId::new(2));
        let label = ConstructName::from("t");
        let prim = |step: Primitive| prim(&mc, &step);
        let comp = |f: &dyn Fn() -> Result<(), Error>| comp(&mc, f);
        // Each case: the invocations the restool method sends, then the verb's acts rendered.
        let same = |c: Vec<Vec<String>>, expect: Vec<Primitive>| {
            let rendered: Vec<Vec<String>> = expect.into_iter().map(prim).collect();
            assert_eq!(c, rendered);
        };

        // dpni: the root create labels only; a child create labels, then plugs.
        let cfg = DpniCfg::defaults();
        let made = ObjectRef::new(Family::Dpni, 7);
        let dpni_create =
            |container| shaped(Family::Dpni, container, CreateShape::Dpni(cfg.clone()));
        let c = comp(&|| mc.create_dpni(&label, &cfg).map(drop));
        let expect = vec![dpni_create(root), label_in(root, made, &label)];
        same(c, expect.clone());
        assert_eq!(
            acts(DpniCreate::new(root, &label, cfg.clone(), false)),
            expect
        );
        let c = comp(&|| mc.create_dpni_in(child, &cfg, &label).map(drop));
        let expect = vec![
            dpni_create(child),
            label_in(child, made, &label),
            plug_in(child, made),
        ];
        same(c, expect.clone());
        assert_eq!(
            acts(DpniCreate::new(child, &label, cfg.clone(), true)),
            expect
        );

        pool_and_switch_creates_render_their_verb_rows(&mc);

        // The dpni connect plugs the dpni in the root, then connects it; the restool
        // method then runs the bus sync, which is restool's own named exception.
        let link = ObjectRef::new(Family::Dpmac, 4);
        let c = comp(&|| mc.connect(DpniId::new(5), DpmacId::new(4)));
        let expect = vec![
            plug_in(root, ObjectRef::new(Family::Dpni, 5)),
            Primitive::Connect {
                ancestor: root,
                a: Endpoint::new(ObjectRef::new(Family::Dpni, 5), None),
                b: Endpoint::new(link, None),
            },
        ];
        assert_eq!(
            acts(DpniConnect::new(
                root,
                ObjectRef::new(Family::Dpni, 5),
                link
            )),
            expect
        );
        assert_eq!(
            c,
            [
                prim(expect[0].clone()),
                prim(expect[1].clone()),
                prim(Primitive::Rescan)
            ]
        );

        topology_and_destroy_render_one_primitive_each(&mc);
    }
}
