//! The refusal differential over synthetic tapped pairs, and the errno corpus marks
//! it banks against (tier-c-families task 4.2, design D6). The pairs take the
//! V-FLIP-DPSW-1 dead-open wire shape: a dpsw.open refused with ENAVAIL. Synthetic
//! evidence is named with `@A` placeholders, never a capture line id. The banked S1
//! dpdbg second-create calibration re-proves the same verdict offline (tier-c-families task 6.3),
//! and the banked S2 probe refusals re-prove theirs (tier-c-families task 7.2).

use dpaa2_hal::{Capabilities, McStatus};
use dpaa2_mc::portal_judgment::{HeldCapabilities, Refusal, Transport};
use dpaa2_verify::board::capture::{Corpus, PortalStep};
use dpaa2_verify::board::refusal::{RefusalVerdict, referee_refusal};

const ENXIO: i32 = 6;
const ENAVAIL: i32 = 119;
const HELD: HeldCapabilities = HeldCapabilities {
    effective: Capabilities::NET_ADMIN,
};

/// The dead-open command: dpsw.open (0x8021) with the sender's READY status byte.
fn command() -> Vec<u8> {
    let mut f = vec![0u8; 64];
    f[..8].copy_from_slice(&[0, 0, 1, 0, 0, 0, 0x21, 0x80]);
    f
}

/// A refused step answering [`command`] with `errno`; `status` copies a
/// firmware-written STATUS byte back, `None` leaves the bare echo.
fn refused(errno: i32, status: Option<u8>) -> PortalStep {
    let cmd = command();
    let mut rsp = cmd.clone();
    if let Some(code) = status {
        rsp[0] = 0xd1;
        rsp[2] = code;
    }
    PortalStep {
        fd: 4,
        ret: -i64::from(errno),
        cmd_id: 0x8021,
        token: 0,
        cmd,
        rsp,
        ns: None,
        cpu: None,
        pid: None,
        tid: None,
        comm: None,
    }
}

fn verdict(step: &PortalStep) -> RefusalVerdict {
    referee_refusal(step, Capabilities::NONE, HELD).unwrap()
}

/// The ENAVAIL inference: firmware `NO_RESOURCE` or a kernel refusal.
const NO_RESOURCE_OR_KERNEL: Refusal = Refusal::Ambiguous {
    firmware: Some(McStatus::NoResource),
    transport: Transport::Kernel(ENAVAIL),
};

/// Synthetic `tier-c/contradiction@A1`: ENAVAIL with a copied-back 0x6 fails the
/// inference, never passing on the errno alone.
#[test]
fn a_tap_status_the_inference_does_not_admit_fails_the_inference() {
    assert_eq!(
        verdict(&refused(ENAVAIL, Some(0x6))),
        RefusalVerdict::InferenceFailed {
            witnessed: McStatus::ConfigError,
            inferred: NO_RESOURCE_OR_KERNEL,
        }
    );
}

/// Synthetic `tier-c/agreement@A2`: a copied-back 0x8 with ENAVAIL agrees, the
/// dead-open precedent's direction.
#[test]
fn a_copied_back_no_resource_with_enavail_agrees() {
    assert_eq!(
        verdict(&refused(ENAVAIL, Some(0x8))),
        RefusalVerdict::Agreed {
            witnessed: McStatus::NoResource,
            inferred: NO_RESOURCE_OR_KERNEL,
        }
    );
}

/// Fixpoint: every firmware candidate the inference names, copied back under its
/// own errno, re-admits as agreement.
#[test]
fn every_inferred_firmware_candidate_copied_back_agrees() {
    for errno in [13, 1, 5, ENXIO, ENAVAIL, 12, 524, 19] {
        let inferred = dpaa2_mc::portal_judgment::judge(errno, Capabilities::NONE, HELD);
        let (Refusal::Firmware(status)
        | Refusal::Ambiguous {
            firmware: Some(status),
            ..
        }) = inferred
        else {
            panic!("errno {errno} names no firmware candidate: {inferred:?}");
        };
        assert_eq!(
            verdict(&refused(errno, Some(status.code()))),
            RefusalVerdict::Agreed {
                witnessed: status,
                inferred
            },
            "errno {errno}"
        );
    }
}

/// A firmware status under a transport-only inference fails it too.
#[test]
fn a_firmware_status_under_a_transport_inference_fails_it() {
    assert!(matches!(
        verdict(&refused(16, Some(0xA))),
        RefusalVerdict::InferenceFailed {
            inferred: Refusal::Transport(Transport::Busy),
            ..
        }
    ));
}

/// The dead-open wire as banked: the buffer echoed, no status copied back.
#[test]
fn a_bare_echo_is_unwitnessed() {
    assert_eq!(
        verdict(&refused(ENXIO, None)),
        RefusalVerdict::Unwitnessed {
            errno: ENXIO,
            inferred: Refusal::Ambiguous {
                firmware: Some(McStatus::ConfigError),
                transport: Transport::Kernel(ENXIO),
            },
        }
    );
}

/// An answered step, and a response that differs yet still reads READY, are named
/// errors, never a verdict.
#[test]
fn an_answer_or_a_ready_rewrite_is_no_verdict() {
    let mut answered = refused(ENAVAIL, Some(0x0));
    answered.ret = 0;
    assert_eq!(
        referee_refusal(&answered, Capabilities::NONE, HELD).unwrap_err(),
        "ret 0 is no refusal"
    );
    let mut ready = refused(ENAVAIL, None);
    ready.rsp[0] = 0xd1;
    assert_eq!(
        referee_refusal(&ready, Capabilities::NONE, HELD).unwrap_err(),
        "response differs from its command yet still reads READY"
    );
}

/// The errno row of `case` in the lx2160a export.
fn errno_row(case: &str) -> serde_json::Value {
    let path = format!(
        "{}/../../data/dpaa2/lx2160a/gen/lx2160a.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let ir: serde_json::Value = serde_json::from_str(&text).unwrap();
    ir["error_surface"]["errno"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["case"] == case)
        .unwrap_or_else(|| panic!("no errno row {case}"))
        .clone()
}

/// The evidence rows of an errno row as (file, line).
fn evidence_of(row: &serde_json::Value) -> Vec<(String, u64)> {
    row["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let file = e["file"].as_str().unwrap().to_owned();
            (file, e["line"].as_u64().unwrap())
        })
        .collect()
}

/// The 0x6 mapping carries its V-TIERC-S2-1 witnesses; the 0x8 row keeps its two
/// dead-open evidence rows. Both are pinned by file and line because a quoted
/// evidence id in crate code is harvested as a capture citation.
#[test]
fn the_corpus_cites_the_enxio_witnesses_and_keeps_the_enavail_precedent() {
    let enxio = errno_row("enxio");
    assert!(enxio.get("unwitnessed").is_none());
    let corpus = "models/board/V-TIERC-S2-1/corpus/capture-refusal-probes";
    assert_eq!(
        evidence_of(&enxio),
        [
            (format!("{corpus}-portal-dpaiop-create.mc"), 5),
            (format!("{corpus}-restool-dpaiop-create.mc"), 7),
            (format!("{corpus}-portal-dpaiop-open-absent.mc"), 3),
        ]
    );
    let enavail = errno_row("enavail");
    assert!(enavail.get("unwitnessed").is_none());
    let evidence = evidence_of(&enavail);
    let evidence: Vec<(&str, u64)> = evidence.iter().map(|(f, l)| (f.as_str(), *l)).collect();
    assert_eq!(
        evidence,
        [
            (
                "models/board/V-FLIP-DPSW-1/corpus/capture-deadopen-portal.mc",
                3
            ),
            (
                "models/board/V-FLIP-DPSW-1/verdicts/rev1-transcript.jsonl",
                55
            ),
        ]
    );
}

/// The one refused step of a banked V-TIERC-S1-1 recreate-probe capture.
fn banked_refusal(leg: &str) -> PortalStep {
    let path = format!(
        "{}/../../models/board/V-TIERC-S1-1/corpus/capture-recreate-probe-{leg}.mc",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let refused: Vec<PortalStep> = Corpus::parse(&text)
        .unwrap()
        .steps
        .into_iter()
        .filter(|s| s.ret == -i64::from(ENAVAIL))
        .collect();
    assert_eq!(refused.len(), 1, "{leg}");
    assert_eq!(refused[0].cmd[6..8], [0xf1, 0x90], "{leg}");
    refused[0].clone()
}

/// The dpdbg second-create calibration as banked: the refused pair carries a
/// tap-witnessed 0x8 under ENAVAIL, and the inference admits it.
/// evidence `V-TIERC-S1-1/capture-recreate-probe-portal@L4`.
/// evidence `V-TIERC-S1-1/capture-recreate-probe-portal@L5`.
#[test]
fn the_banked_portal_second_create_refusal_agrees() {
    assert_eq!(
        verdict(&banked_refusal("portal")),
        RefusalVerdict::Agreed {
            witnessed: McStatus::NoResource,
            inferred: NO_RESOURCE_OR_KERNEL,
        }
    );
}

/// The restool leg of the same calibration: the refused pair re-derives the
/// same agreement.
/// evidence `V-TIERC-S1-1/capture-recreate-probe-restool@L6`.
/// evidence `V-TIERC-S1-1/capture-recreate-probe-restool@L7`.
#[test]
fn the_banked_restool_second_create_refusal_agrees() {
    assert_eq!(
        verdict(&banked_refusal("restool")),
        RefusalVerdict::Agreed {
            witnessed: McStatus::NoResource,
            inferred: NO_RESOURCE_OR_KERNEL,
        }
    );
}

use dpaa2_api::core::family::Family;
use dpaa2_mc::ProbeAct;
use dpaa2_verify::board::adapter::{ExpectedStatus, RefusalProbe, probed_family, refusal_probes};
use dpaa2_verify::board::refusal::{ProbeVerdict, referee_probe};

/// The declared S2 probe set parses from the export through its typed constructors, each
/// word the catalogue's (tier-c-families design D3; ruling R-7.1-1 on bead
/// dpaa2-controlplane-lvt1.16).
#[test]
fn the_declared_probes_parse_with_their_legs_and_statuses() {
    let summary: Vec<_> = [Family::Dpaiop, Family::Dprtc]
        .into_iter()
        .flat_map(|f| refusal_probes(f).unwrap())
        .map(|p| (p.id, p.word, p.restool.is_some(), p.expected))
        .collect();
    let status = |code| ExpectedStatus::Status(McStatus::from_code(code));
    assert_eq!(
        summary,
        [
            (
                "dpaiop-api-version-token0".to_owned(),
                0xa0a1,
                false,
                ExpectedStatus::Unknown
            ),
            ("dpaiop-create".to_owned(), 0x90a1, true, status(0x6)),
            (
                "dpaiop-destroy-absent".to_owned(),
                0x98a1,
                false,
                status(0x8)
            ),
            ("dpaiop-open-absent".to_owned(), 0x80a1, false, status(0x6)),
            ("dprtc-create-second".to_owned(), 0x9101, true, status(0x8)),
        ]
    );
    let create = &refusal_probes(Family::Dpaiop).unwrap()[1];
    assert_eq!(
        create.act,
        ProbeAct::CreateDpaiop(dpaa2_hal::DpaiopCreate {
            aiop_id: 0,
            aiop_container_id: 1
        })
    );
}

/// The flag is admitted only for a family the export declares probes for.
#[test]
fn an_undeclared_family_is_refused() {
    assert_eq!(probed_family("dpaiop"), Ok(Family::Dpaiop));
    assert_eq!(probed_family("dprtc"), Ok(Family::Dprtc));
    assert_eq!(
        probed_family("dpni").unwrap_err(),
        "no declared refusal probes for dpni"
    );
    assert!(probed_family("dpbogus").is_err());
}

/// A probe on the banked V-TIERC-S1-1 portal bracket: the dprtc declaration retargeted
/// at the dpdbg create word, which the bracket refused with a witnessed 0x8.
fn banked_probe(word: u16, expected: ExpectedStatus) -> (RefusalProbe, Corpus) {
    let mut probe = refusal_probes(Family::Dprtc).unwrap().remove(0);
    probe.word = word;
    probe.expected = expected;
    let path = format!(
        "{}/../../models/board/V-TIERC-S1-1/corpus/capture-recreate-probe-portal.mc",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    (probe, Corpus::parse(&text).unwrap())
}

/// The declared status witnessed at the tap with the inference agreeing passes; a
/// different declared status fails on the same pair, never on the errno alone.
/// evidence `V-TIERC-S1-1/capture-recreate-probe-portal@L4`.
/// evidence `V-TIERC-S1-1/capture-recreate-probe-portal@L5`.
#[test]
fn a_refused_pair_passes_only_on_its_declared_status() {
    let (probe, bracket) = banked_probe(0x90f1, ExpectedStatus::Status(McStatus::NoResource));
    let verdict = referee_probe(&probe, &bracket, Capabilities::NONE, HELD).unwrap();
    assert_eq!(
        verdict,
        ProbeVerdict::Refereed {
            expected: McStatus::NoResource,
            verdict: RefusalVerdict::Agreed {
                witnessed: McStatus::NoResource,
                inferred: NO_RESOURCE_OR_KERNEL,
            },
        }
    );
    assert_eq!(verdict.pass(), Some(true));
    let (probe, bracket) = banked_probe(0x90f1, ExpectedStatus::Status(McStatus::ConfigError));
    let verdict = referee_probe(&probe, &bracket, Capabilities::NONE, HELD).unwrap();
    assert_eq!(verdict.pass(), Some(false), "{verdict:?}");
}

/// The unknown-expected probe banks the tapped outcome with no pass or fail.
#[test]
fn an_unknown_probe_banks_its_witnessed_outcome() {
    let (probe, bracket) = banked_probe(0x90f1, ExpectedStatus::Unknown);
    let verdict = referee_probe(&probe, &bracket, Capabilities::NONE, HELD).unwrap();
    assert_eq!(
        verdict,
        ProbeVerdict::Banked {
            ret: -i64::from(ENAVAIL),
            status: 0x8
        }
    );
    assert_eq!(verdict.pass(), None);
}

/// An answered frame fails a declared refusal; a bracket without the probe's word is no
/// verdict.
#[test]
fn an_answered_or_missing_probe_frame_is_no_pass() {
    let (probe, bracket) = banked_probe(0x8051, ExpectedStatus::Status(McStatus::NoResource));
    let verdict = referee_probe(&probe, &bracket, Capabilities::NONE, HELD).unwrap();
    assert_eq!(
        verdict,
        ProbeVerdict::Answered {
            expected: McStatus::NoResource
        }
    );
    assert_eq!(verdict.pass(), Some(false));
    let (probe, bracket) = banked_probe(0x9101, ExpectedStatus::Status(McStatus::NoResource));
    assert!(referee_probe(&probe, &bracket, Capabilities::NONE, HELD).is_err());
}

/// The one refused step of a banked V-TIERC-S2-1 probe bracket, on `word`.
fn banked_s2_refusal(bracket: &str, word: u16, errno: i32) -> PortalStep {
    let path = format!(
        "{}/../../models/board/V-TIERC-S2-1/corpus/capture-refusal-probes-{bracket}.mc",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let refused: Vec<PortalStep> = Corpus::parse(&text)
        .unwrap()
        .steps
        .into_iter()
        .filter(|s| s.ret == -i64::from(errno))
        .collect();
    assert_eq!(refused.len(), 1, "{bracket}");
    assert_eq!(refused[0].cmd[6..8], word.to_le_bytes(), "{bracket}");
    refused[0].clone()
}

/// The ENXIO inference: firmware `CONFIG_ERROR` or a kernel refusal.
const CONFIG_ERROR_OR_KERNEL: Refusal = Refusal::Ambiguous {
    firmware: Some(McStatus::ConfigError),
    transport: Transport::Kernel(ENXIO),
};

/// The dpaiop create and the open of the never-created dpaiop.0 as banked: each
/// refused pair carries a tap-witnessed 0x6 under ENXIO, and the inference admits it.
/// evidence `V-TIERC-S2-1/capture-refusal-probes-portal-dpaiop-create@L4`.
/// evidence `V-TIERC-S2-1/capture-refusal-probes-portal-dpaiop-create@L5`.
/// evidence `V-TIERC-S2-1/capture-refusal-probes-restool-dpaiop-create@L6`.
/// evidence `V-TIERC-S2-1/capture-refusal-probes-restool-dpaiop-create@L7`.
/// evidence `V-TIERC-S2-1/capture-refusal-probes-portal-dpaiop-open-absent@L2`.
/// evidence `V-TIERC-S2-1/capture-refusal-probes-portal-dpaiop-open-absent@L3`.
#[test]
fn the_banked_s2_config_error_refusals_agree() {
    for (bracket, word) in [
        ("portal-dpaiop-create", 0x90a1),
        ("restool-dpaiop-create", 0x90a1),
        ("portal-dpaiop-open-absent", 0x80a1),
    ] {
        assert_eq!(
            verdict(&banked_s2_refusal(bracket, word, ENXIO)),
            RefusalVerdict::Agreed {
                witnessed: McStatus::ConfigError,
                inferred: CONFIG_ERROR_OR_KERNEL,
            },
            "{bracket}"
        );
    }
}

/// The absent dpaiop destroy, the token-0 dpaiop API version read, and the dprtc
/// second create as banked: each refused pair carries a tap-witnessed 0x8 under
/// ENAVAIL, and the inference admits it.
/// evidence `V-TIERC-S2-1/capture-refusal-probes-portal-dpaiop-destroy-absent@L4`.
/// evidence `V-TIERC-S2-1/capture-refusal-probes-portal-dpaiop-destroy-absent@L5`.
/// evidence `V-TIERC-S2-1/capture-refusal-probes-portal-dpaiop-api-version-token0@L2`.
/// evidence `V-TIERC-S2-1/capture-refusal-probes-portal-dpaiop-api-version-token0@L3`.
/// evidence `V-TIERC-S2-1/capture-refusal-probes-portal-dprtc-create-second@L4`.
/// evidence `V-TIERC-S2-1/capture-refusal-probes-portal-dprtc-create-second@L5`.
/// evidence `V-TIERC-S2-1/capture-refusal-probes-restool-dprtc-create-second@L6`.
/// evidence `V-TIERC-S2-1/capture-refusal-probes-restool-dprtc-create-second@L7`.
#[test]
fn the_banked_s2_no_resource_refusals_agree() {
    for (bracket, word) in [
        ("portal-dpaiop-destroy-absent", 0x98a1),
        ("portal-dpaiop-api-version-token0", 0xa0a1),
        ("portal-dprtc-create-second", 0x9101),
        ("restool-dprtc-create-second", 0x9101),
    ] {
        assert_eq!(
            verdict(&banked_s2_refusal(bracket, word, ENAVAIL)),
            RefusalVerdict::Agreed {
                witnessed: McStatus::NoResource,
                inferred: NO_RESOURCE_OR_KERNEL,
            },
            "{bracket}"
        );
    }
}

/// Every declared S2 probe, refereed at the tap over its banked brackets: each
/// declared status is the witnessed one, and the token-0 read banks its 0x8.
#[test]
fn the_declared_probes_pass_on_their_banked_brackets() {
    for probe in [Family::Dpaiop, Family::Dprtc]
        .into_iter()
        .flat_map(|f| refusal_probes(f).unwrap())
    {
        let legs: &[&str] = if probe.restool.is_some() {
            &["portal", "restool"]
        } else {
            &["portal"]
        };
        for leg in legs {
            let path = format!(
                "{}/../../models/board/V-TIERC-S2-1/corpus/capture-refusal-probes-{leg}-{}.mc",
                env!("CARGO_MANIFEST_DIR"),
                probe.id
            );
            let text =
                std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
            let bracket = Corpus::parse(&text).unwrap();
            let verdict = referee_probe(&probe, &bracket, Capabilities::NONE, HELD).unwrap();
            match probe.expected {
                ExpectedStatus::Status(_) => assert_eq!(verdict.pass(), Some(true), "{path}"),
                ExpectedStatus::Unknown => assert_eq!(
                    verdict,
                    ProbeVerdict::Banked {
                        ret: -i64::from(ENAVAIL),
                        status: 0x8
                    },
                    "{path}"
                ),
            }
        }
    }
}
