//! Suite V-OBJECT-1, the object verbs on the board (object-mutations task 4.1.1): every
//! `dpaa2ctl` line of the suite runs in the suite's order on one kept fake board that holds what
//! the boot board holds for them, and each step's greps are checked against the file the suite
//! reads them from. The walk reads the suite's own lines, so each command it runs is one the
//! suite holds as written.

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, LinkType, MacAddr, ObjectRef};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawDriver, RawLabel};

use super::{assert_live_only, assert_step, grep, repository, shell_function};
use crate::common::board::{Kept, fresh};
use crate::common::run_on;

const SUITE: &str = include_str!("../../../../models/board/V-OBJECT-1/V-OBJECT-1.sh");

/// The tier-C families the suite creates, each with its recorded vacuity ruling.
const FAMILIES: [&str; 5] = ["dpci", "dpdcei", "dpdmai", "dprtc", "dpdbg"];

/// Step 1602: a child dprc in the closing census's added set, a surviving container.
const CHILD_DPRC: &str = "^dprc[.]";

/// The reason of each RECORD grep the fake does not take.
const OTHER_WAY: &str = "the board may answer the other way";

/// The reason of each grep of the branch the fake skips: it destroys the plugged dpbp at 1402.
const NOT_REACHED: &str = "the fake destroys the plugged dpbp at step 1402, so it never asks this";

/// The suite's step greps, each checked below against the file the suite reads.
const PREFLIGHT_GREPS: [(u32, &str); 110] = [
    (101, "^label: vobj1$"),
    (201, "^label: vobj1-bp$"),
    (201, "^plugged: yes$"),
    (202, "^label: vobj1-con$"),
    (202, "^plugged: yes$"),
    (203, "^label: vobj1-io$"),
    (203, "^plugged: yes$"),
    (204, "^label: vobj1-sec$"),
    (204, "^plugged: yes$"),
    (205, "^label: vobj1-dce$"),
    (205, "^plugged: yes$"),
    (206, "^label: vobj1-dma$"),
    (206, "^plugged: yes$"),
    (301, "^plugged: no$"),
    (302, "^plugged: yes$"),
    (401, "^label: vobj1-io2$"),
    (401, "^plugged: yes$"),
    (501, "^label: vobj1-ni$"),
    (501, "^plugged: no$"),
    (502, "^label: vobj1-ni$"),
    (601, "^label: vobj1-ci1$"),
    (602, "^label: vobj1-ci2$"),
    (603, "^connection: connected$"),
    (604, "^connection: disconnected$"),
    (606, r"^error\[E0429\]: "),
    (606, "^connection: disconnected$"),
    (701, r"^error\[E0415\]: "),
    (702, r"^error\[E0415\]: "),
    (703, r"^error\[E0415\]: "),
    (704, r"^error\[E0415\]: "),
    (705, r"^error\[E0415\]: "),
    (706, r"^error\[E0415\]: "),
    (707, r"^error\[E0415\]: "),
    (708, r"^error\[E0415\]: "),
    (709, r"^error\[E0415\]: "),
    (710, r"^error\[E0415\]: "),
    (711, r"^error\[E0415\]: "),
    (712, r"^error\[E0415\]: "),
    (713, r"^error\[E0415\]: "),
    (801, "^label: vobj1-c2$"),
    (802, "^plugged: no$"),
    (804, "^container: dprc[.]1$"),
    (806, "^driver: vfio-fsl-mc$"),
    (807, "^driver: -$"),
    (808, "^driver: fsl_mc_dprc$"),
    (809, "^driver: -$"),
    (810, r"^error\[E0415\]: "),
    (811, r"^error\[E0415\]: "),
    (901, r"^error\[E0430\]: "),
    (902, r"^error\[E0430\]: "),
    (903, "^plugged: no$"),
    (904, r"^error\[E0430\]: "),
    (904, "^plugged: no$"),
    (905, r"^error\[E0415\]: "),
    (1001, "^label: vobj1-rni$"),
    (1002, "^peer: dpmac[.]6$"),
    (1003, "^driver: -$"),
    (1004, "^mac: 00:00:5e:00:53:02$"),
    (1005, "^connection: disconnected$"),
    (1006, "^driver: -$"),
    (1007, r"^error\[E0415\]: "),
    (1101, "^label: vobj1-sw$"),
    (1101, "^plugged: no$"),
    (1102, "^label: vobj1-swni$"),
    (1103, "^  dpsw[.][0-9]+[.]0 +dpmac[.]5 "),
    (1104, "^plugged: no$"),
    (1105, "^  dpsw[.][0-9]+[.]0 +dpmac[.]5 "),
    (1105, "^  dpsw[.][0-9]+[.]1 +dpni[.][0-9]+ "),
    (1106, "^  dpsw[.][0-9]+[.]0 +- "),
    (1107, "^  dpsw[.][0-9]+[.]1 +- "),
    (1108, "^plugged: yes$"),
    (1109, "^driver: fsl_dpaa2_switch$"),
    (1110, r"^error\[E0401\]: "),
    (1110, "^plugged: yes$"),
    (1111, "^driver: -$"),
    (1112, r"^error\[E0415\]: "),
    (1113, r"^error\[E0415\]: "),
    (1201, "^label: vobj1-mux$"),
    (1202, "^label: vobj1-muxni$"),
    (1203, "^  dpdmux[.][0-9]+[.]0 +dpmac[.]4 "),
    (1204, "^  dpdmux[.][0-9]+[.]1 +dpni[.][0-9]+ "),
    (1205, "^error: interface 0 of a demux takes only a dpmac"),
    (1205, "^  dpdmux[.][0-9]+[.]0 +dpmac[.]4 "),
    (1206, r"^error\[E0427\]: "),
    (1206, "^  dpdmux[.][0-9]+[.]1 +dpni[.][0-9]+ "),
    (1207, "^  dpdmux[.][0-9]+[.]0 +- "),
    (1208, "^plugged: yes$"),
    (1209, "^driver: dpaa2_evb"),
    (1210, "^driver: -$"),
    (1211, r"^error\[E0415\]: "),
    (1212, r"^error\[E0415\]: "),
    (1302, "^label: vobj1-dbg$"),
    (1302, "^plugged: yes$"),
    (1303, r"^error\[E0428\]: "),
    (1303, "^label: vobj1-dbg$"),
    (1304, r"^error\[E0415\]: "),
    (1401, "^label: vobj1-rbp$"),
    (1401, "^plugged: yes$"),
    (1402, r"^error\[E0415\]: "),
    (1405, "^label: vobj1-mcp$"),
    (1406, r"^error\[E0415\]: "),
    (1501, r"^error\[E0428\]: "),
    (1501, "^label: -$"),
    (1502, "^label: vobj1-rtc$"),
    (1503, "^driver: -$"),
    (1504, r"^error\[E0415\]: "),
    (1505, "^dprtc[.][0-9]+ +vobj1-rtc +"),
    (1506, "^label: vobj1-rtc$"),
    (1506, "^plugged: yes$"),
    (1602, CHILD_DPRC),
];

/// The suite's greps no fake can feed: each RECORD step's other answer, and the steps of the
/// branch the fake skips.
const LIVE_ONLY: [(u32, &str, &str); 14] = [
    (502, "^label: vobj1-ni2$", OTHER_WAY),
    (604, "^connection: connected$", OTHER_WAY),
    (1003, "^driver: fsl_dpaa2_eth$", OTHER_WAY),
    (1106, "^  dpsw[.][0-9]+[.]0 +dpmac[.]5 ", OTHER_WAY),
    (1107, "^  dpsw[.][0-9]+[.]1 +dpni[.][0-9]+ ", OTHER_WAY),
    (1109, "^driver: -$", OTHER_WAY),
    (1207, "^  dpdmux[.][0-9]+[.]0 +dpmac[.]4 ", OTHER_WAY),
    (1209, "^driver: -$", OTHER_WAY),
    (1402, "^label: vobj1-rbp$", OTHER_WAY),
    (1403, "^plugged: no$", NOT_REACHED),
    (1403, "^plugged: yes$", NOT_REACHED),
    (1404, r"^error\[E0415\]: ", NOT_REACHED),
    (1404, "^label: vobj1-rbp$", NOT_REACHED),
    (1505, "^dprtc[.][0-9]+ ", OTHER_WAY),
];

/// Each RECORD step's exit on the fake, which picks the answer its preflighted grep reads: the
/// fake refuses the config of a child dpni and the bind of a dpni whose container has no free
/// companions, and takes the rest, the destroy of a plugged dpbp among them.
const FAKE_RECORDS: [(u32, u8); 10] = [
    (502, 3),
    (604, 0),
    (1003, 3),
    (1106, 0),
    (1107, 0),
    (1109, 0),
    (1207, 0),
    (1209, 0),
    (1402, 0),
    (1505, 0),
];

/// The suite's other guards, which the walk passes through on both sides. Those around the binary
/// and the closing verdict hold no step. The fake binds the switch and the demux, fails no step and
/// creates the clock, so the side each remaining guard takes on it is the side holding the steps;
/// the other side holds only an echo.
const GUARDS: [&str; 8] = [
    "if [ -z \"${DPAA2CTL:-}\" ]; then",
    "if [ -x target/release/dpaa2ctl ]; then",
    "if [ -n \"$SW_DRIVER\" ]; then",
    "if [ -n \"$MUX_DRIVER\" ]; then",
    "if [ \"$failed\" != 0 ]; then",
    "if [ -n \"${CLOCK:-}\" ]; then",
    "if [ -s \"$RESULTS/step-1602-added.txt\" ]; then",
    "if [ \"$failed\" = 0 ]; then",
];

/// The switch the suite's create mints on the fake. The fake binds it from the start, where the
/// board's kernel binds it on its plug, a bus event the fake does not raise.
const SWITCH: u32 = 158;
/// The demux the suite's create mints on the fake, bound from the start as the switch is.
const DEMUX: u32 = 159;

/// The boot board the suite meets: the unwired dpmac.4 to dpmac.6, and in the root the boot
/// clock, crypto interface and I/O portal, each plugged and held by its kernel driver.
fn board() -> FakeBackend {
    let root = FakeBackend::DEFAULT_ROOT;
    let boot = |board: FakeBackend, family, driver: &str| {
        let object = ObjectRef::new(family, 0);
        let row = ObservedPoolObject {
            object,
            label: RawLabel::from(""),
            plugged: true,
            drawn: false,
        };
        board
            .with_pool_object(root, row)
            .with_bound_object(object, RawDriver::from(driver))
    };
    let port = MacAddr::new([0x02, 0, 0, 0, 0, 6]);
    let board = fresh().with_dpmac(DpmacId::new(6), LinkType::Phy, port);
    let board = boot(board, Family::Dprtc, "fsl_dpaa2_ptp");
    let board = boot(board, Family::Dpseci, "dpaa2_caam");
    boot(board, Family::Dpio, "fsl_mc_dpio")
        .with_bound_object(
            ObjectRef::new(Family::Dpsw, SWITCH),
            RawDriver::from("fsl_dpaa2_switch"),
        )
        .with_bound_object(
            ObjectRef::new(Family::Dpdmux, DEMUX),
            RawDriver::from("dpaa2_evb"),
        )
}

/// What the walk left: each results file by name, each step's exit, and each id the suite
/// named.
struct Walk {
    files: BTreeMap<String, String>,
    exits: BTreeMap<u32, u8>,
    names: BTreeMap<String, String>,
}

/// A suite word as `sh` passes it: its quotes dropped and a leading `$NAME` replaced.
fn expand(word: &str, names: &BTreeMap<String, String>) -> String {
    let word = word.trim_matches('"');
    let Some(reference) = word.strip_prefix('$') else {
        return word.to_owned();
    };
    let end = reference
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(reference.len());
    let value = names
        .get(&reference[..end])
        .unwrap_or_else(|| panic!("{word} is named before the walk reaches it"));
    format!("{value}{}", &reference[end..])
}

/// Runs `dpaa2ctl` with `arguments` on `board`: the exit, stdout and stderr.
fn dpaa2ctl(board: &Kept, arguments: &[String]) -> (u8, String, String) {
    let mut command = vec!["dpaa2ctl"];
    command.extend(arguments.iter().map(String::as_str));
    let (code, stdout, stderr) = run_on(&command, board.clone());
    (code as u8, stdout, stderr)
}

/// Walks the suite's lines in order on one kept board: each `run` of `dpaa2ctl`, each `show` and
/// `list` read-back, each id taken by `created`, each `expect` of an exit, and each `reads` of a
/// value. A branch on a step's exit, `if [ "$(code N)" = 0 ]; then`, takes the side the fake's exit
/// picks, as `sh` does; its `else` and `fi` are the lines at its own indent. Every other `if` must
/// be one of [`GUARDS`], which the walk passes through.
fn walk() -> Walk {
    let board = Kept::new(board());
    let mut walk = Walk {
        files: BTreeMap::new(),
        exits: BTreeMap::new(),
        names: BTreeMap::new(),
    };
    // Each open branch on an exit: its indent, and whether its `then` side was taken.
    let mut open: Vec<(&str, bool)> = Vec::new();
    let mut skipping = false;
    for raw in SUITE.lines() {
        let line = raw.trim_start();
        let indent = &raw[..raw.len() - line.len()];
        if let Some(&(_, taken)) = open.last().filter(|(at, _)| *at == indent) {
            match line {
                "else" => {
                    skipping = taken;
                    continue;
                }
                "fi" => {
                    open.pop();
                    skipping = false;
                    continue;
                }
                _ => {}
            }
        }
        if skipping {
            continue;
        }
        let branch = line
            .strip_prefix("if [ \"$(code ")
            .and_then(|rest| rest.strip_suffix(")\" = 0 ]; then"));
        if let Some(step) = branch {
            let taken = walk.exits[&step.parse().unwrap()] == 0;
            open.push((indent, taken));
            skipping = !taken;
            continue;
        }
        assert!(
            !line.starts_with("if ") || GUARDS.contains(&line),
            "the walk does not know the guard {line:?}; teach it which side the fake takes"
        );
        if let Some((name, rest)) = line.split_once("=\"$(created ") {
            let step = &rest[..rest.find(')').unwrap()];
            let file = format!("step-{step}-out.txt");
            let files = [(file.as_str(), walk.files[&file].as_str())];
            let id = shell_function(SUITE, "created", &format!("created {step}"), &files);
            walk.names.insert(name.to_owned(), id.trim_end().to_owned());
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["run", step, "\"$DPAA2CTL\"", arguments @ ..] => {
                let arguments: Vec<String> =
                    arguments.iter().map(|w| expand(w, &walk.names)).collect();
                let (code, stdout, stderr) = dpaa2ctl(&board, &arguments);
                walk.exits.insert(step.parse().unwrap(), code);
                walk.files.insert(format!("step-{step}-out.txt"), stdout);
                walk.files.insert(format!("step-{step}-err.txt"), stderr);
            }
            ["show", step, family, object] => {
                let show = ["object", family, "show", &expand(object, &walk.names)];
                let (_, stdout, stderr) = dpaa2ctl(&board, &show.map(str::to_owned));
                let file = format!("step-{step}-show.txt");
                walk.files.insert(file, stdout + &stderr);
            }
            ["list", step, family, tag] => {
                let listing = ["object", family, "list"].map(str::to_owned);
                let (_, stdout, stderr) = dpaa2ctl(&board, &listing);
                walk.files
                    .insert(format!("step-{step}-{tag}.txt"), stdout + &stderr);
            }
            // Steps 3 and 1602 are the sysfs censuses, which the fake has none of.
            ["expect", step, code, ..] if !["3", "1602"].contains(step) => {
                let step: u32 = step.parse().unwrap();
                assert_eq!(walk.exits[&step].to_string(), *code, "step {step}");
            }
            ["reads", step, key, value, ..] => {
                let file = format!("step-{step}-show.txt");
                let value = expand(value.trim_end_matches(';'), &walk.names);
                let call = format!("reads {step} {key} {value} && echo yes");
                let files = [(file.as_str(), walk.files[&file].as_str())];
                let read = shell_function(SUITE, "reads", &call, &files);
                assert_eq!(read, "yes\n", "step {step}: {key} {value}");
            }
            _ => {}
        }
    }
    walk
}

/// Every step the suite judges on the board prints what the suite's greps read on the fake, in
/// the file each grep reads, and every RECORD step takes the answer its preflighted grep names.
#[test]
fn the_walk_prints_every_step_grep() {
    let walk = walk();
    for (step, pattern) in PREFLIGHT_GREPS.iter().filter(|(step, _)| *step != 1602) {
        let opening = format!("grep -qE '{pattern}' \"$RESULTS/");
        let files: Vec<&str> = SUITE
            .match_indices(&opening)
            .filter_map(|(at, _)| SUITE[at + opening.len()..].split('"').next())
            .filter(|file| file.starts_with(&format!("step-{step}-")))
            .collect();
        assert_ne!(files, Vec::<&str>::new(), "step {step}: {pattern}");
        for file in files {
            let text = walk
                .files
                .get(file)
                .unwrap_or_else(|| panic!("the walk wrote no {file}"));
            assert_step(SUITE, &[(*step, pattern)], *step, text);
        }
    }
    for (step, code) in FAKE_RECORDS {
        assert_eq!(walk.exits[&step], code, "step {step}");
    }
    // The fake destroys the plugged dpbp at 1402, so the walk skips the branch that follows.
    assert!(!walk.exits.contains_key(&1403) && !walk.exits.contains_key(&1404));
    assert!(walk.exits.contains_key(&1405));
    for step in [901, 902] {
        let [before, after] =
            ["before", "after"].map(|tag| &walk.files[&format!("step-{step}-{tag}.txt")]);
        assert_eq!(before, after, "step {step}");
    }
    assert_eq!(walk.names["SW"], format!("dpsw.{SWITCH}"));
    assert_eq!(walk.names["MUX"], format!("dpdmux.{DEMUX}"));
}

/// The clock's unbind, destroy and create are the suite's one destructive block: each sits on the
/// else side of the gate a failed step closes, the clock's destroy is the suite's last destroy,
/// and no `dpaa2ctl` step follows the block (models/board/README.md "Sitting vacuity").
#[test]
fn the_clock_block_is_gated_and_last() {
    let lines: Vec<&str> = SUITE.lines().collect();
    let at = |wanted: &str, from: usize| {
        from + lines[from..]
            .iter()
            .position(|line| *line == wanted)
            .unwrap_or_else(|| panic!("the suite has {wanted:?}"))
    };
    let gate = at("if [ \"$failed\" != 0 ]; then", 0);
    let (otherwise, close) = (at("else", gate), at("fi", gate));
    for step in 1503..=1506 {
        let run = lines
            .iter()
            .position(|line| line.trim_start().starts_with(&format!("run {step} ")))
            .unwrap();
        assert!(
            otherwise < run && run < close,
            "step {step} sits in the gate"
        );
    }
    let last = lines
        .iter()
        .rposition(|line| line.contains("\"$DPAA2CTL\"") && line.contains(" destroy "))
        .unwrap();
    assert_eq!(
        lines[last].trim_start(),
        "run 1504 \"$DPAA2CTL\" object dprtc destroy dprtc.0"
    );
    assert!(
        !lines[close..]
            .iter()
            .any(|line| line.trim_start().starts_with("run ")
                && line.contains("\"$DPAA2CTL\" object ")),
        "no object step follows the clock block"
    );
}

/// The clock's exemption from the residents check removes its exact row of `REF_DRIVERS`, as
/// models/board/residents.sh writes it (ADR-0003 section 6).
#[test]
fn the_clock_exemption_names_the_residents_row() {
    let pair = "dprtc.0 fsl_dpaa2_ptp";
    let residents = std::fs::read_to_string(repository("models/board/residents.sh")).unwrap();
    assert!(
        residents.contains(&format!("  {pair} ")),
        "residents.sh holds {pair:?}"
    );
    assert!(SUITE.contains("sed 's/dprtc[.]0 fsl_dpaa2_ptp//'"));
}

/// The step-1602 survivor grep reads a `ls` row of the added set: a leftover child dprc hits, the
/// residue the root takes back does not.
#[test]
fn the_closing_census_grep_finds_only_a_surviving_container() {
    assert!(SUITE.contains("! grep -qE '^dprc[.]' \"$RESULTS/step-1602-added.txt\""));
    assert!(grep(CHILD_DPRC, "dpbp.9\ndprc.2\n"));
    assert!(!grep(CHILD_DPRC, "dpbp.9\ndprtc.1\n"));
}

/// Each declared tier-C family is one the suite creates.
#[test]
fn every_declared_family_is_created() {
    for family in FAMILIES {
        assert!(
            SUITE.contains(&format!("object {family} create --label ")),
            "{family}"
        );
    }
}

/// Each RECORD step's other answer stays a grep the suite runs.
#[test]
fn the_live_only_greps_are_the_suites() {
    assert_live_only(SUITE, &LIVE_ONLY);
}
