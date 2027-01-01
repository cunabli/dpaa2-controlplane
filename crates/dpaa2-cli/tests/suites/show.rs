//! Suite V-SHOW-1, the read-only show probes (nested-cli task 5.10): its census and its shows
//! of the boot dprtc and dpseci run on a fake board holding those two objects, each step's
//! greps checked against what the command printed.

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{DpseciDetail, DpseciPortalReadout};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::ObjectRef;
use dpaa2_api::families::dpseci::OptionMask;
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_cli::error::exit::Exit;

use super::assert_step;
use crate::common::{BoardOf, run_on};

const SUITE: &str = include_str!("../../../../models/board/V-SHOW-1/V-SHOW-1.sh");

/// The suite's step greps, each checked below against its command's output.
const PREFLIGHT_GREPS: [(u32, &str); 18] = [
    (1, "^id: dprtc[.]0$"),
    (1, "^container: dprc[.]1$"),
    (1, "^label: -$"),
    (1, "^plugged: yes$"),
    (1, "^version: [0-9]+[.][0-9]+$"),
    (2, "^  \"kind\": \"dprtc\",$"),
    (2, "^  \"schema_version\": 1,$"),
    (3, "^id: dpseci[.]0$"),
    (3, "^container: dprc[.]1$"),
    (3, "^label: -$"),
    (3, "^plugged: yes$"),
    (3, "^num_tx_queues: [0-9]+$"),
    (3, "^num_rx_queues: [0-9]+$"),
    (3, "^tx_priorities: [0-9]+(,[0-9]+)*$"),
    (3, "^options: [-a-z0-9_,]+$"),
    (3, "^api_version: [0-9]+[.][0-9]+$"),
    (4, "^  \"kind\": \"dpseci\",$"),
    (4, "^  \"schema_version\": 1,$"),
];

/// The boot objects as the reference board holds them: dprtc.0 and dpseci.0 in the root,
/// unlabelled and plugged, the dpseci read with no option set, as the boot one reads.
fn board() -> FakeBackend {
    let detail = DpseciDetail {
        num_tx_queues: Some(16),
        num_rx_queues: Some(16),
        tx_priorities: vec![1; 16],
        portal: DpseciPortalReadout::Observed {
            options: OptionMask::empty(),
            api_major: 5,
            api_minor: 4,
        },
    };
    [Family::Dprtc, Family::Dpseci]
        .into_iter()
        .fold(FakeBackend::new(), |board, family| {
            board.with_pool_object(
                FakeBackend::DEFAULT_ROOT,
                ObservedPoolObject {
                    object: ObjectRef::new(family, 0),
                    label: RawLabel::from(""),
                    plugged: true,
                    drawn: false,
                },
            )
        })
        .with_dpseci_detail(ObjectRef::new(Family::Dpseci, 0), detail)
}

/// Runs `arguments` on the board, asserting the suite runs them as written in `line`.
fn step(line: &str, arguments: &[&str]) -> String {
    assert!(SUITE.contains(line), "the suite runs {line:?}");
    let (code, stdout, stderr) = run_on(arguments, BoardOf(board));
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{line}");
    stdout
}

#[test]
fn every_show_prints_its_step_greps() {
    let shows: [(u32, &str, &[&str]); 4] = [
        (
            1,
            "run 1 \"$DPAA2CTL\" object dprtc show dprtc.0\n",
            &["dpaa2ctl", "object", "dprtc", "show", "dprtc.0"],
        ),
        (
            2,
            "run 2 \"$DPAA2CTL\" --format json object dprtc show dprtc.0\n",
            &[
                "dpaa2ctl", "--format", "json", "object", "dprtc", "show", "dprtc.0",
            ],
        ),
        (
            3,
            "run 3 \"$DPAA2CTL\" object dpseci show dpseci.0\n",
            &["dpaa2ctl", "object", "dpseci", "show", "dpseci.0"],
        ),
        (
            4,
            "run 4 \"$DPAA2CTL\" --format json object dpseci show dpseci.0\n",
            &[
                "dpaa2ctl", "--format", "json", "object", "dpseci", "show", "dpseci.0",
            ],
        ),
    ];
    for (n, line, arguments) in shows {
        assert_step(SUITE, &PREFLIGHT_GREPS, n, &step(line, arguments));
    }
}

/// The two censuses read the same board alike, so the closing comparison holds when nothing
/// changed.
#[test]
fn the_census_reads_the_same_board_alike() {
    let before = step(
        "run 0 \"$DPAA2CTL\" mc objects\n",
        &["dpaa2ctl", "mc", "objects"],
    );
    let after = step(
        "run 5 \"$DPAA2CTL\" mc objects\n",
        &["dpaa2ctl", "mc", "objects"],
    );
    assert!(
        before.contains("dprtc.0") && before.contains("dpseci.0"),
        "{before}"
    );
    assert_eq!(before, after);
    assert!(
        SUITE.contains(
            "cmp -s \"$RESULTS/step-0-out.txt\" \"$RESULTS/step-5-out.txt\"; verdict 5 $?"
        )
    );
}
