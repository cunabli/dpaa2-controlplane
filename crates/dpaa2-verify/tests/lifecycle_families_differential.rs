//! Every diffable tier-C verb re-renders byte-equal over an authored corpus
//! (tier-c-families task 4.1; mc-portal-backend design D15). No tier-C capture
//! is banked yet, so the frames are written by hand from restool's
//! `mc_v10/fsl_*_cmd.h` layouts, never by the hal encoders, wrapped in
//! restool-shaped sessions, and fed through `Corpus::parse` and `diff`.

use std::collections::BTreeSet;
use std::fmt::Write;

use dpaa2_verify::board::capture::Corpus;
use dpaa2_verify::board::differential::{Summary, Verdict, diff};

/// The tier-C ledger ids the authored corpus covers: the tier-C rows of the
/// capture-corpus `UNCOVERED` list. open, close, and `get_api_version` are
/// chatter, never diffed.
const TIER_C: [(&str, &str); 21] = [
    ("dpaiop", "create"),
    ("dpaiop", "destroy"),
    ("dpaiop", "get_attr"),
    ("dpaiop", "get_sl_version"),
    ("dpaiop", "get_state"),
    ("dpci", "create"),
    ("dpci", "destroy"),
    ("dpci", "get_attr"),
    ("dpci", "get_link_state"),
    ("dpci", "get_peer_attr"),
    ("dpdcei", "create"),
    ("dpdcei", "destroy"),
    ("dpdcei", "get_attr"),
    ("dpdmai", "create"),
    ("dpdmai", "destroy"),
    ("dpdmai", "get_attr"),
    ("dprtc", "create"),
    ("dprtc", "destroy"),
    ("dprtc", "get_attr"),
    ("dpdbg", "create"),
    ("dpdbg", "destroy"),
];

/// The root dprc token every create and destroy rides, as restool sends them
/// on the parent container's token.
const DPRC_TOKEN: u16 = 0x01d8;

/// A 64-byte frame: `bytes` (header, then params) zero-padded. Header bytes
/// are `[0, 0, status READY, flags 0, token le16, command word le16]`
/// (`fsl_mc_cmd.h` `mc_encode_cmd_header`); params start at frame byte 8.
const fn frame(bytes: &[u8]) -> [u8; 64] {
    let mut out = [0u8; 64];
    let mut i = 0;
    while i < bytes.len() {
        out[i] = bytes[i];
        i += 1;
    }
    out
}

/// dpaiop create 0x90a1: `struct dpaiop_cmd_create` `aiop_id` 2,
/// `aiop_container_id` 1 (`fsl_dpaiop_cmd.h`).
const DPAIOP_CREATE: [u8; 64] =
    frame(&[0, 0, 1, 0, 0xd8, 0x01, 0xa1, 0x90, 2, 0, 0, 0, 1, 0, 0, 0]);

/// dpaiop destroy 0x98a1: `struct dpaiop_cmd_destroy` id 3 (`fsl_dpaiop_cmd.h`).
const DPAIOP_DESTROY: [u8; 64] = frame(&[0, 0, 1, 0, 0xd8, 0x01, 0xa1, 0x98, 3, 0, 0, 0]);

/// dpci create `DPCI_CMD_V2` 0x9072: `struct dpci_cmd_create`
/// `num_of_priorities` 2, pad[15], options 0 at params 16 (`fsl_dpci_cmd.h`).
/// The zero options word is the assertion (DPCI-I2).
const DPCI_CREATE: [u8; 64] = frame(&[
    0, 0, 1, 0, 0xd8, 0x01, 0x72, 0x90, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
]);

/// dpci destroy 0x9871: `struct dpci_cmd_destroy` `dpci_id` 5 (`fsl_dpci_cmd.h`).
const DPCI_DESTROY: [u8; 64] = frame(&[0, 0, 1, 0, 0xd8, 0x01, 0x71, 0x98, 5, 0, 0, 0]);

/// dpdcei create 0x90d1: `struct dpdcei_cmd_create` pad, engine 1
/// (decompression), priority 3 (`fsl_dpdcei_cmd.h`).
const DPDCEI_CREATE: [u8; 64] = frame(&[0, 0, 1, 0, 0xd8, 0x01, 0xd1, 0x90, 0, 1, 3]);

/// dpdcei destroy 0x98d1: `struct dpdcei_cmd_destroy` `dpdcei_id` 6 (`fsl_dpdcei_cmd.h`).
const DPDCEI_DESTROY: [u8; 64] = frame(&[0, 0, 1, 0, 0xd8, 0x01, 0xd1, 0x98, 6, 0, 0, 0]);

/// dpdmai create `DPDMAI_CMD_V3` 0x90e3: `struct dpdmai_cmd_create`
/// `num_queues` 2, priorities {4, 5}, pad, options 0 (`fsl_dpdmai_cmd.h`).
const DPDMAI_CREATE: [u8; 64] =
    frame(&[0, 0, 1, 0, 0xd8, 0x01, 0xe3, 0x90, 2, 4, 5, 0, 0, 0, 0, 0]);

/// dpdmai destroy 0x98e1: `struct dpdmai_cmd_destroy` `dpdmai_id` 7 (`fsl_dpdmai_cmd.h`).
const DPDMAI_DESTROY: [u8; 64] = frame(&[0, 0, 1, 0, 0xd8, 0x01, 0xe1, 0x98, 7, 0, 0, 0]);

/// dprtc create 0x9101: no params (`fsl_dprtc_cmd.h`; `dprtc_create_v10`).
const DPRTC_CREATE: [u8; 64] = frame(&[0, 0, 1, 0, 0xd8, 0x01, 0x01, 0x91]);

/// dprtc destroy 0x9901: `struct dprtc_cmd_destroy` `object_id` 8 (`fsl_dprtc_cmd.h`).
const DPRTC_DESTROY: [u8; 64] = frame(&[0, 0, 1, 0, 0xd8, 0x01, 0x01, 0x99, 8, 0, 0, 0]);

/// dpdbg create 0x90f1: `struct dpdbg_cmd_create` `dpdbg_id` 0,
/// `dpdbg_container_id` 1, the root, as `cmd_dpdbg_create` fills it
/// (`fsl_dpdbg_cmd.h`; `dpdbg_commands.c`).
const DPDBG_CREATE: [u8; 64] = frame(&[0, 0, 1, 0, 0xd8, 0x01, 0xf1, 0x90, 0, 0, 0, 0, 1, 0, 0, 0]);

/// dpdbg destroy 0x98f1: `struct dpdbg_cmd_destroy` `dpdbg_id` 9 (`fsl_dpdbg_cmd.h`).
const DPDBG_DESTROY: [u8; 64] = frame(&[0, 0, 1, 0, 0xd8, 0x01, 0xf1, 0x98, 9, 0, 0, 0]);

/// dpaiop reads under OPEN 0x80a1 (`fsl_dpaiop_cmd.h`): `GET_ATTR` 0x0041,
/// `GET_SL_VERSION` 0x2821, `GET_STATE` 0x2831.
const DPAIOP_READS: [[u8; 64]; 3] = [
    frame(&[0, 0, 1, 0, 0x01, 0x02, 0x41, 0x00]),
    frame(&[0, 0, 1, 0, 0x01, 0x02, 0x21, 0x28]),
    frame(&[0, 0, 1, 0, 0x01, 0x02, 0x31, 0x28]),
];

/// dpci reads under OPEN 0x8071 (`fsl_dpci_cmd.h`): `GET_ATTR` 0x0041,
/// `GET_PEER_ATTR` 0x0e21, `GET_LINK_STATE` 0x0e11.
const DPCI_READS: [[u8; 64]; 3] = [
    frame(&[0, 0, 1, 0, 0x02, 0x02, 0x41, 0x00]),
    frame(&[0, 0, 1, 0, 0x02, 0x02, 0x21, 0x0e]),
    frame(&[0, 0, 1, 0, 0x02, 0x02, 0x11, 0x0e]),
];

/// dpdcei read under OPEN 0x80d1: `GET_ATTR` `DPDCEI_CMD_V2` 0x0042 (`fsl_dpdcei_cmd.h`).
const DPDCEI_READS: [[u8; 64]; 1] = [frame(&[0, 0, 1, 0, 0x03, 0x02, 0x42, 0x00])];

/// dpdmai read under OPEN 0x80e1: `GET_ATTR` `DPDMAI_CMD_V3` 0x0043 (`fsl_dpdmai_cmd.h`).
const DPDMAI_READS: [[u8; 64]; 1] = [frame(&[0, 0, 1, 0, 0x04, 0x02, 0x43, 0x00])];

/// dprtc read under OPEN 0x8101: `GET_ATTR` 0x0041 (`fsl_dprtc_cmd.h`).
const DPRTC_READS: [[u8; 64]; 1] = [frame(&[0, 0, 1, 0, 0x05, 0x02, 0x41, 0x00])];

/// One `.mc` line: every byte as a `\xHH` run.
fn line(head: &str, bytes: &[u8; 64]) -> String {
    let mut out = format!("{head} ");
    for b in bytes {
        write!(out, "\\x{b:02x}").unwrap();
    }
    out.push('\n');
    out
}

/// One restool invocation: `DPMNG_CMDID_GET_VERSION` (0x8311), the family
/// OPEN of `id` (word `open`) answered with `token`, the `verbs`, and
/// `*_CMDID_CLOSE` (0x8001). Every answer but OPEN's is a zero frame.
fn session(out: &mut String, open: u16, id: u8, token: u16, verbs: &[[u8; 64]]) {
    let [tl, th] = token.to_le_bytes();
    let [ol, oh] = open.to_le_bytes();
    let zero = [0u8; 64];
    out.push_str(&line("CMD fd=3", &frame(&[0, 0, 1, 0, 0, 0, 0x11, 0x83])));
    out.push_str(&line("RSP ret=0", &zero));
    out.push_str(&line("CMD fd=3", &frame(&[0, 0, 1, 0, 0, 0, ol, oh, id])));
    out.push_str(&line("RSP ret=0", &frame(&[0, 0, 0, 0, tl, th, ol, oh])));
    for verb in verbs {
        out.push_str(&line("CMD fd=3", verb));
        out.push_str(&line("RSP ret=0", &zero));
    }
    out.push_str(&line("CMD fd=3", &frame(&[0, 0, 1, 0, tl, th, 0x01, 0x80])));
    out.push_str(&line("RSP ret=0", &zero));
}

/// The authored corpus text and its frame count. The token reads ride their
/// own family's OPEN; none carries params.
fn authored() -> (String, usize) {
    let creates_and_destroys = [
        DPAIOP_CREATE,
        DPAIOP_DESTROY,
        DPCI_CREATE,
        DPCI_DESTROY,
        DPDCEI_CREATE,
        DPDCEI_DESTROY,
        DPDMAI_CREATE,
        DPDMAI_DESTROY,
        DPRTC_CREATE,
        DPRTC_DESTROY,
        DPDBG_CREATE,
        DPDBG_DESTROY,
    ];
    let mut text = String::new();
    let mut frames = 0;
    // Each create or destroy is its own restool invocation on dprc.1 (OPEN
    // 0x8051); CLOSE retires the token, so the next OPEN may mint it again.
    for verb in creates_and_destroys {
        session(&mut text, 0x8051, 1, DPRC_TOKEN, &[verb]);
        frames += 4;
    }
    let reads: [(u16, u8, u16, &[[u8; 64]]); 5] = [
        (0x80a1, 3, 0x0201, &DPAIOP_READS),
        (0x8071, 5, 0x0202, &DPCI_READS),
        (0x80d1, 6, 0x0203, &DPDCEI_READS),
        (0x80e1, 7, 0x0204, &DPDMAI_READS),
        (0x8101, 8, 0x0205, &DPRTC_READS),
    ];
    for (open, id, token, verbs) in reads {
        session(&mut text, open, id, token, verbs);
        frames += 3 + verbs.len();
    }
    (text, frames)
}

#[test]
fn every_tier_c_verb_rerenders_byte_equal() {
    let (text, total) = authored();
    let reports = diff(&Corpus::parse(&text).expect("parses")).expect("token-coherent");
    assert_eq!(reports.len(), total);
    for report in reports.iter().filter(|r| r.verb.is_some()) {
        assert_eq!(report.verdict, Verdict::Clean, "{report:?}");
    }
    let mut summary = Summary::default();
    summary.add(&reports);
    assert_eq!(summary.clean, TIER_C.len());
    assert_eq!(summary.undecodable, 0);
    summary.check(total).expect("conservation laws");
    let matched: BTreeSet<_> = reports.iter().filter_map(|r| r.verb).collect();
    assert_eq!(matched, TIER_C.into_iter().collect());
}

/// A flipped pad byte in the dpci create frame diverges at its index. A
/// flipped declared operand would decode to another value and re-render
/// equal, so the seed goes into `struct dpci_cmd_create` pad[0], params 1.
#[test]
fn a_flipped_create_byte_diverges_at_that_byte() {
    let (text, _) = authored();
    let mut corpus = Corpus::parse(&text).expect("parses");
    let at = diff(&corpus)
        .expect("token-coherent")
        .iter()
        .position(|r| r.verb == Some(("dpci", "create")))
        .expect("a dpci create frame");
    corpus.steps[at].cmd[9] ^= 0x01;
    let row = diff(&corpus).expect("still coherent")[at];
    assert_eq!(row.verb, Some(("dpci", "create")));
    assert_eq!(row.verdict, Verdict::Diverged { byte: 9 });
}
