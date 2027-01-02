//! Each intent refusal in plain words: its detail names only the slots its row offers, and
//! a refusal set becomes one error report (nested-cli task 3.1.2).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::{fs, process};

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, ObjectRef};
use dpaa2_api::families::dpdmux::IllegalEdge;
use dpaa2_api::families::dpio::{SeatCeilingExceeded, SeatRegime};
use dpaa2_api::families::dpni::{ObservationDiff, Unrepresentable};
use dpaa2_api::families::pool_lifecycle::{PoolFamily, ShrinkBelowDraw};
use dpaa2_api::intent::refuse::{REFUSAL_VARIANTS, Referrer, Refusal};
use dpaa2_api::intent::{Dataplane, Member};
use dpaa2_api::plan::Class;
use dpaa2_api::plan::RebuildRefusal;
use dpaa2_api::plan::admission::AdmissionRefusal;
use dpaa2_api::plan::connect::{ChildDeferredVisibility, WireEnd, WireHeldRefusal};
use dpaa2_api::plan::dpdmux::MuxRefusal;
use dpaa2_api::plan::dprc::{Attribution, OptionBit};
use dpaa2_api::plan::dpsw::PortOverflow;
use dpaa2_api::plan::rollback_exec::FailureDisposition;
use dpaa2_cli::error::exit::Exit;
use dpaa2_cli::error::mapping::{
    BOARD_NOT_ACCESSIBLE, Code, Coded, Codes, HOST_NAMING_FAILED, OBJECT_NOT_FOUND,
};
use dpaa2_cli::error::refusal::{
    self, BoardNotAccessible, Detailed, Halted, NameKept, ObjectNotFound, ReadNotSupported, Row,
};
use dpaa2_cli::error::report::Failure;
use dpaa2_cli::report::Format;
use dpaa2_tools::orchestration::passes::{
    ContainerOutcome, DemuxOutcome, DriftCause, FamilyPruneOutcome, LinkOutcome, Outcome,
    PoolOutcome, PopulationOutcome, PruneOutcome, ReifyRefusal, RootDpniPruneOutcome,
    SwitchOutcome,
};

/// The slot names `template` holds, in order.
fn slots(template: &str) -> Vec<&str> {
    template
        .split('{')
        .skip(1)
        .filter_map(|part| part.split_once('}').map(|(name, _)| name))
        .collect()
}

/// What is wrong between `detail` and `row`: a slot it names that the row does not offer,
/// an offered slot it leaves out, an unused field it names or that has no reason.
fn problems(detail: &str, row: &Row) -> Vec<String> {
    let named = slots(detail);
    let mut out = Vec::new();
    for slot in named
        .iter()
        .chain(&row.object.map(slots).unwrap_or_default())
    {
        if !row.slots.contains(slot) {
            out.push(format!(
                "{}: names slot {slot} it does not offer",
                row.variant
            ));
        }
    }
    for slot in row.slots {
        if !named.contains(slot) {
            out.push(format!(
                "{}: field {slot} is unused with no reason",
                row.variant
            ));
        }
    }
    for (field, reason) in row.unused {
        if named.contains(field) || reason.is_empty() {
            out.push(format!(
                "{}: unused field {field} is named or has no reason",
                row.variant
            ));
        }
    }
    out
}

/// One sample of every variant, and every referrer and member kind.
#[allow(clippy::too_many_lines)] // one literal per variant
fn samples() -> Vec<Refusal> {
    let tenant = || "red".into();
    let fabric = || "core".into();
    let port = || "wan0".into();
    let uplink = || "trunk".into();
    let referrers = [
        Referrer::Port(port()),
        Referrer::LinkEnd("red-blue".into()),
        Referrer::Fabric(fabric()),
        Referrer::Crypto(tenant()),
        Referrer::Extra(tenant()),
        Referrer::Pool(tenant()),
    ];
    let mut out: Vec<Refusal> = referrers
        .into_iter()
        .map(|referrer| Refusal::TenantAbsent {
            referrer,
            tenant: "ghost".into(),
        })
        .collect();
    out.extend([
        Refusal::MemberUnresolved {
            fabric: fabric(),
            member: Member::Port(port()),
        },
        Refusal::MemberUnresolved {
            fabric: fabric(),
            member: Member::Tenant(tenant()),
        },
        Refusal::SelfMember {
            fabric: fabric(),
            member: Member::Fabric(fabric()),
        },
        Refusal::CoLocatedConstruct {
            construct: "lan".into(),
            tenants: vec![tenant(), "blue".into()],
        },
        Refusal::Unanchored {
            port: port(),
            dpmac: DpmacId::from(17),
        },
        Refusal::Reserved {
            port: port(),
            dpmac: DpmacId::from(1),
            why: "it carries dpni.0, the board's management interface".into(),
        },
        Refusal::Foreign {
            port: port(),
            dpmac: DpmacId::from(3),
            owner: "dpni.0".into(),
        },
        Refusal::DoubleClaimed {
            dpmac: DpmacId::from(7),
            constructs: vec![port(), "wan1".into()],
        },
        Refusal::OverRate {
            port: port(),
            rate: 25000,
            max_rate: 10000,
        },
        Refusal::FabricNotKernelForwarded {
            fabric: fabric(),
            forwarded_by: tenant(),
        },
        Refusal::PortTenantMismatch {
            fabric: fabric(),
            port: port(),
            tenant: tenant(),
        },
        Refusal::UnsupportedEdge {
            fabric: fabric(),
            member: "edge".into(),
        },
        Refusal::MacTableOverflow {
            fabric: fabric(),
            num_ifs: 16,
            mac_table_size: 8192,
            bound: 65535,
        },
        Refusal::FabricMemberOverflow {
            fabric: fabric(),
            num_ifs: 256,
            bound: 255,
        },
        Refusal::MacTableOnSoftwareFabric { fabric: fabric() },
        Refusal::EmptyFabric { fabric: fabric() },
        Refusal::UnknownRateClass {
            tenant: tenant(),
            rates: vec![10000, 2500],
        },
        Refusal::CoreBudgetExceeded {
            tenant: tenant(),
            t: 6,
            max_cores: 4,
        },
        Refusal::QueueEnvelopeExceeded {
            tenant: tenant(),
            num_queues: 40,
            hi: 32,
        },
        Refusal::ExtraNotCompanion {
            tenant: tenant(),
            family: Family::Dpsw,
        },
        Refusal::ExtraNotPositive {
            tenant: tenant(),
            family: Family::Dpio,
            count: 0,
        },
        Refusal::CryptoFlowsNotPositive {
            tenant: tenant(),
            ordinal: 1,
            flows: 0,
        },
        Refusal::CryptoFlowsOverDevice {
            tenant: tenant(),
            ordinal: 2,
            flows: 64,
            max_flows: 16,
        },
        Refusal::Infeasible {
            family: Family::Dpbp,
            needed: 70,
            available: 64,
        },
        Refusal::UnpricedDataplane {
            tenant: tenant(),
            dataplane: Dataplane::UserspaceEvent,
        },
        Refusal::HolderNotPublic {
            tenant: tenant(),
            holder: "blue".into(),
        },
        Refusal::PoolChain {
            tenant: tenant(),
            holder: "blue".into(),
        },
        Refusal::PoolDataplaneMismatch {
            tenant: tenant(),
            drawer: Dataplane::UserspacePoll,
            holder: Dataplane::KernelNetlink,
        },
        Refusal::LinkSelfLoop {
            link: "red-red".into(),
        },
        Refusal::RenameDoubleClaim {
            construct: "lan".into(),
            from: "wan1".into(),
        },
        Refusal::KernelDeclared,
        Refusal::SteeringTenantUnresolved {
            shared_uplink: uplink(),
            tenant: "ghost".into(),
        },
        Refusal::UplinkUnresolved {
            shared_uplink: uplink(),
            port: "wan9".into(),
        },
        Refusal::ConsumerUnresolved {
            shared_uplink: uplink(),
            tenant: "ghost".into(),
        },
        Refusal::EmptySharedUplink {
            shared_uplink: uplink(),
        },
        Refusal::DuplicateConsumer {
            shared_uplink: uplink(),
            tenant: tenant(),
        },
        Refusal::ConsumerOverflow {
            shared_uplink: uplink(),
            num_ifs: 65536,
            bound: 65535,
        },
        Refusal::UplinkTenantMismatch {
            shared_uplink: uplink(),
            port: port(),
            tenant: tenant(),
            steered_by: "blue".into(),
        },
    ]);
    out
}

#[test]
fn the_samples_cover_every_variant() {
    let names: BTreeSet<&str> = samples().iter().map(Refusal::name).collect();
    assert_eq!(names, BTreeSet::from(REFUSAL_VARIANTS));
}

#[test]
fn every_detail_names_only_the_slots_its_row_offers() {
    for sample in samples() {
        let row = refusal::row(&sample).unwrap();
        assert_eq!(row.variant, sample.name());
        let detail = sample.code().entry().detail.as_deref().unwrap();
        let found = problems(detail, row);
        assert!(found.is_empty(), "{found:?}");
    }
}

#[test]
fn the_check_names_a_stray_slot_and_an_unexplained_field() {
    let row = Row {
        variant: "Sample",
        slots: &["port", "rate"],
        unused: &[("why", "")],
        object: Some("port '{port}'"),
    };
    assert_eq!(
        problems("port '{port}': {dpmac} {why}", &row),
        [
            "Sample: names slot dpmac it does not offer",
            "Sample: names slot why it does not offer",
            "Sample: field rate is unused with no reason",
            "Sample: unused field why is named or has no reason",
        ]
    );
}

#[test]
fn every_filled_detail_reads_as_plain_words() {
    let mut text = Vec::new();
    for sample in samples() {
        let (detail, object) = refusal::filled(&sample).unwrap();
        for line in [Some(detail), object].into_iter().flatten() {
            assert!(!line.contains(['{', '}']), "{line}");
            assert!(!line.contains("Some("), "{line}");
            assert!(
                !REFUSAL_VARIANTS
                    .iter()
                    .chain(&["ConstructName", "TenantName", "DpmacId"])
                    .any(|name| line.contains(&format!("{name} {{"))
                        || line.contains(&format!("{name}("))),
                "{line}"
            );
            assert!(line.bytes().all(|b| (b' '..=b'~').contains(&b)), "{line}");
            text.push(line);
        }
    }
    let file = std::env::temp_dir().join(format!("dpaa2ctl-refusals-{}.txt", process::id()));
    fs::write(&file, text.join("\n")).unwrap();
    let output = process::Command::new("sh")
        .arg("scripts/checks/process-refs.sh")
        .arg("text")
        .arg(&file)
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .output()
        .unwrap();
    fs::remove_file(&file).unwrap();
    assert!(
        output.status.success(),
        "a refusal detail cites process references:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn an_empty_set_is_no_failure() {
    assert!(Failure::from_refusals(&BTreeSet::new()).is_none());
}

/// The failure of a set of refusals, written in `format`: the exit, stdout, stderr.
fn written(format: Format) -> (Exit, String, String) {
    let set: BTreeSet<Refusal> = samples()
        .into_iter()
        .filter(|sample| {
            matches!(
                sample,
                Refusal::TenantAbsent {
                    referrer: Referrer::Crypto(_),
                    ..
                } | Refusal::DoubleClaimed { .. }
                    | Refusal::MacTableOverflow { .. }
                    | Refusal::KernelDeclared
            )
        })
        .collect();
    let failure = Failure::from_refusals(&set).unwrap();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let exit = failure.write(format, false, &mut stdout, &mut stderr);
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (exit, text(stdout), text(stderr))
}

#[test]
fn a_refusal_set_is_one_json_document_with_an_entry_per_refusal() {
    let (exit, stdout, stderr) = written(Format::Json);
    assert_eq!(exit, Exit::Refused);
    assert_eq!(stderr, "");
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "error");
    assert_eq!(document["errors"].as_array().unwrap().len(), 4);
    insta::assert_snapshot!("json", stdout);
}

#[test]
fn a_refusal_set_is_one_table_block_per_refusal() {
    let (exit, stdout, stderr) = written(Format::Table);
    assert_eq!(exit, Exit::Refused);
    assert_eq!(stdout, "");
    insta::assert_snapshot!("table", stderr);
}

/// One run refusal: its code, its row and its filled detail and object.
type RunSample = (Code, Option<&'static Row>, Option<(String, Option<String>)>);

/// One sample of each run refusal whose code's detail the catalogue fills.
fn run_samples() -> Vec<RunSample> {
    fn sample(code: Code, failure: &impl Detailed) -> RunSample {
        (
            code,
            refusal::row(failure),
            refusal::detailed(code, failure),
        )
    }
    let admissions = [
        AdmissionRefusal::Pool {
            family: Family::Dpcon,
            draw: 32,
            headroom: 10,
        },
        AdmissionRefusal::GlobalPool {
            family: Family::Dpbp,
            draw: 2,
            headroom: 1,
        },
        AdmissionRefusal::Fdb {
            draw: 4,
            headroom: 3,
        },
    ];
    let held = |planned_peer| WireHeldRefusal {
        end: WireEnd {
            dpni: DpniId::new(3),
            container: FakeBackend::DEFAULT_ROOT,
        },
        observed_peer: ObjectRef::new(Family::Dpni, 9),
        planned_peer,
    };
    let rebuild = RebuildRefusal {
        port: DpmacId::new(4),
        dpni: DpniId::new(1),
        diff: vec![ObservationDiff {
            field: "num_queues",
            desired: "16".to_owned(),
            observed: "1".to_owned(),
        }],
    };
    let drift = PopulationOutcome::DriftRefused {
        label: "router".into(),
        cause: DriftCause::RebindDeclined,
        residue: ChildDeferredVisibility::new("router".into(), DprcId::new(2)),
    };
    let unobservable = DemuxOutcome::Unobservable {
        labels: vec!["up0".into()],
    };
    let mut out: Vec<_> = admissions.iter().map(|a| sample(a.code(), a)).collect();
    for wire in [held(Some(ObjectRef::new(Family::Dpni, 4))), held(None)] {
        out.push(sample(wire.code(), &wire));
    }
    out.push(sample(rebuild.code(), &rebuild));
    out.push(sample(drift.codes()[0], &drift));
    out.push(sample(unobservable.codes()[0], &unobservable));
    let kept = NameKept {
        port: "lan0".into(),
        interface: "eth1".to_owned(),
    };
    out.push(sample(HOST_NAMING_FAILED, &kept));
    let absent = ObjectNotFound {
        object: ObjectRef::new(Family::Dprc, 7),
        container: "dprc.1".to_owned(),
    };
    out.push(sample(OBJECT_NOT_FOUND, &absent));
    let refused = BoardNotAccessible {
        object: ObjectRef::new(Family::Dpseci, 0).to_string(),
        reason: "opening /dev/dprc.1 failed: Permission denied".to_owned(),
    };
    out.push(sample(BOARD_NOT_ACCESSIBLE, &refused));
    let bind = Error::KernelBind {
        dprc: DprcId::new(2),
        path: "/sys/bus/fsl-mc/devices/dprc.2/driver_override".into(),
        source: std::io::Error::from_raw_os_error(2),
    };
    out.push(sample(bind.code(), &bind));
    let halted = Halted {
        step: "creating the containers".to_owned(),
        reason: "the container lacks the spawn permission".to_owned(),
    };
    let aborted = FailureDisposition::Aborted { prefix: Vec::new() };
    out.push(sample(aborted.code(), &halted));
    out.extend(library_samples());
    out.extend(wrapped_samples());
    out.extend(disruption_samples());
    out
}

/// One sample of each library error, and each container denial, whose code's detail carries
/// its values (nested-cli task 6.3.1).
fn library_samples() -> Vec<RunSample> {
    let errors = [
        Error::Io(std::io::Error::from_raw_os_error(13)),
        Error::Backend("udevadm trigger for eth1 did not succeed".into()),
        Error::Config("port eth0 names tenant router, which is not declared".into()),
        Error::RestoolGuard {
            detail: "dpni.3 does not exist".into(),
        },
        Error::PortalBusy {
            attempts: 5,
            detail: "open() failed : Invalid argument".into(),
        },
    ];
    let denials = [
        Attribution::PermissionGap {
            bit: OptionBit::TopologyChanges,
        },
        Attribution::RestoolClientGuard {
            detail: "dprc.2 cannot be moved while plugged".into(),
        },
    ];
    let mut out: Vec<RunSample> = errors.iter().map(sample_of).collect();
    out.extend(denials.iter().map(sample_of));
    out
}

/// One sample of each failure that gained its catalogue detail with the rewording.
fn wrapped_samples() -> Vec<RunSample> {
    fn sample(code: Code, failure: &impl Detailed) -> RunSample {
        (
            code,
            refusal::row(failure),
            refusal::detailed(code, failure),
        )
    }
    let unsupported = ReadNotSupported {
        family: Family::Dprtc,
    };
    let reify = ReifyRefusal {
        label: "crypto".into(),
        family: Family::Dpseci,
        trigger: "a later change",
    };
    let overflow = PortOverflow {
        num_ifs: 4,
        offending: [4, 5].into(),
    };
    let dead = Unrepresentable::NumRxTcs.refuse();
    let edge = MuxRefusal::IllegalEdge(IllegalEdge {
        interface: 0,
        peer: ObjectRef::new(Family::Dpni, 3),
    });
    let uplink = MuxRefusal::UplinkHeld {
        observed: ObjectRef::new(Family::Dpmac, 5),
    };
    let seats = SeatCeilingExceeded {
        regime: SeatRegime::KernelSeat,
        count: 8,
        ceiling: 8,
    };
    let shrink = ShrinkBelowDraw {
        family: PoolFamily::Dpbp,
        requirement: 2,
        drawn: 3,
    };
    let vfio = PopulationOutcome::DriftRefused {
        label: "router".into(),
        cause: DriftCause::KernelChildBoundToVfio,
        residue: ChildDeferredVisibility::new("router".into(), DprcId::new(2)),
    };
    let late = Outcome::DeadlineExceeded {
        unconverged: vec![DpmacId::new(4)],
    };
    vec![
        sample(Error::NotCarried { method: "a read" }.code(), &unsupported),
        sample(reify.code(), &reify),
        sample(overflow.code(), &overflow),
        sample(dead.code(), &dead),
        sample(edge.code(), &edge),
        sample(uplink.code(), &uplink),
        sample(seats.code(), &seats),
        sample(shrink.code(), &shrink),
        sample_of(&vfio),
        sample_of(&late),
    ]
}

/// The disruption refusal of every pass, needing disruptive where the run allows hitless.
fn disruption_samples() -> Vec<RunSample> {
    let (headline, allowed) = (Class::Disruptive, Class::Hitless);
    vec![
        sample_of(&PoolOutcome::DisruptionRefused { headline, allowed }),
        sample_of(&Outcome::DisruptionRefused { headline, allowed }),
        sample_of(&ContainerOutcome::DisruptionRefused { headline, allowed }),
        sample_of(&PopulationOutcome::DisruptionRefused { headline, allowed }),
        sample_of(&LinkOutcome::DisruptionRefused { headline, allowed }),
        sample_of(&SwitchOutcome::DisruptionRefused { headline, allowed }),
        sample_of(&DemuxOutcome::DisruptionRefused { headline, allowed }),
        sample_of(&PruneOutcome::DisruptionRefused {
            headline,
            allowed,
            items: BTreeMap::new(),
        }),
        sample_of(&FamilyPruneOutcome::DisruptionRefused {
            family: Family::Dpsw,
            headline,
            allowed,
            candidates: vec![ObjectRef::new(Family::Dpsw, 2)],
        }),
        sample_of(&RootDpniPruneOutcome::DisruptionRefused {
            headline,
            allowed,
            candidates: vec![DpniId::new(5)],
        }),
    ]
}

/// The sample of a failure whose first code is its refusal's.
fn sample_of<F: Codes + Detailed>(failure: &F) -> RunSample {
    let code = failure.codes()[0];
    (
        code,
        refusal::row(failure),
        refusal::detailed(code, failure),
    )
}

#[test]
fn every_run_refusal_detail_names_only_its_slots_in_plain_words() {
    let mut codes = BTreeSet::new();
    for (code, row, filled) in run_samples() {
        let row = row.unwrap();
        let detail = code.entry().detail.as_deref().unwrap();
        let found = problems(detail, row);
        assert!(found.is_empty(), "{found:?}");
        let (detail, object) = filled.unwrap();
        for line in [Some(detail), object].into_iter().flatten() {
            assert!(!line.contains(['{', '}', '(', ')']), "{line}");
            assert!(line.bytes().all(|b| (b' '..=b'~').contains(&b)), "{line}");
        }
        codes.insert(code.to_string());
    }
    let expected = [
        "E0002", "E0003", "E0005", "E0100", "E0139", "E0142", "E0146", "E0147", "E0200", "E0201",
        "E0202", "E0203", "E0204", "E0300", "E0301", "E0401", "E0402", "E0404", "E0410", "E0411",
        "E0413", "E0414", "E0415", "E0416", "E0502", "E0503", "E0504", "E0505",
    ];
    assert_eq!(codes, BTreeSet::from(expected.map(String::from)));
}

#[test]
fn a_run_refusal_reads_its_catalogue_sentence() {
    let filled: Vec<String> = run_samples()
        .into_iter()
        .map(|(_, _, filled)| filled.unwrap().0)
        .collect();
    assert_eq!(
        filled,
        [
            "the dpcon pool of the container has 10 free, and the run needs 32",
            "the board-wide dpbp pool has 1 free, and the run needs 2",
            "the board has 3 switch forwarding tables free, and the run needs 4",
            "dpni.3 is connected to dpni.9, but the intent wires it to dpni.4",
            "dpni.3 is connected to dpni.9, but the intent wires it to a peer not yet created",
            "dpni.1 on dpmac.4 read back different from the plan in num_queues: planned 16, read 1",
            "container dprc.2 holds objects added after it was handed to its consumer; they \
             stay hidden until a rebind, which --allow=disruptive allows",
            "shared uplink up0 could not be read back, so the run judged nothing for it",
            "the interface of port 'lan0' is still named eth1",
            "dprc.7 is not held by dprc.1",
            "dpseci.0 could not be read: opening /dev/dprc.1 failed: Permission denied",
            "the host refused the read or write: No such file or directory",
            "while creating the containers: the container lacks the spawn permission",
            "the host refused the read or write: Permission denied",
            "the command failed: udevadm trigger for eth1 did not succeed",
            "port eth0 names tenant router, which is not declared",
            "the backend refused it by its own check: dpni.3 does not exist",
            "the portal was still busy after 5 attempts",
            "the container lacks the topology-changes permission",
            "the backend refused it by its own check: dprc.2 cannot be moved while plugged",
            "reading dprtc attributes is not supported yet",
            "'crypto': the tool cannot create a dpseci yet, and building the rest would leave it \
             out.",
            "the switch was created with 4 interfaces, numbered from 0, and that count cannot \
             change; asked for: 4, 5",
            "option num_rx_tcs cannot be set when a network interface is created.",
            "demux interface 0 would connect to dpni.3, but interface 0 takes only a dpmac and the \
             others only a dpni.",
            "the demux uplink is connected to dpmac.5, not the dpmac the intent names, and the \
             tool does not move a connected uplink",
            "the kernel dpio seats hold 8, at their ceiling of 8, so one more cannot be created",
            "the intent needs 2 dpbp, but live consumers hold 3, and the tool removes only free \
             ones",
            "container dprc.2 is bound to the userspace driver, so the kernel does not see its \
             interfaces",
            "the port on dpmac.4 still differed from the intent when the deadline passed",
        ]
        .into_iter()
        .chain(std::iter::repeat_n(
            "the plan needs class disruptive, but the run allows only up to hitless; \
             --allow=disruptive allows it",
            10
        ))
        .collect::<Vec<_>>()
    );
}
