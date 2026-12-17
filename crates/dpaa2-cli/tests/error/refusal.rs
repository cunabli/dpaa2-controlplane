//! Each intent refusal in plain words: its detail names only the slots its row offers, and
//! a refusal set becomes one error report (nested-cli task 3.1.2).

use std::collections::BTreeSet;
use std::path::Path;
use std::{fs, process};

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DpmacId;
use dpaa2_api::intent::refuse::{REFUSAL_VARIANTS, Referrer, Refusal};
use dpaa2_api::intent::{Dataplane, Member};
use dpaa2_cli::error::exit::Exit;
use dpaa2_cli::error::mapping::Coded;
use dpaa2_cli::error::refusal::{self, Row};
use dpaa2_cli::error::report::Failure;
use dpaa2_cli::report::Format;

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
    for slot in named.iter().chain(&row.object.map_or_default(slots)) {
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
            why: "the management plane holds it".into(),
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
