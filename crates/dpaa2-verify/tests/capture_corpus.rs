//! Every banked capture under `models/board/` parses under rule R3 (bead
//! dpaa2-controlplane-lah.21), and the corpus totals stay pinned.

use std::path::PathBuf;

use dpaa2_verify::board::capture::Corpus;

/// Every `*.mc` under `models/board/`, the per-suite `corpus/` files and the
/// loose hand-banked fixtures alike.
fn capture_files() -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../models/board"
    ))];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("board dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "mc") {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

#[test]
fn every_banked_capture_parses_and_the_totals_hold() {
    let files = capture_files();
    let commands: usize = files
        .iter()
        .map(|path| {
            let text = std::fs::read_to_string(path).expect("read banked capture");
            Corpus::parse(&text)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
                .steps
                .len()
        })
        .sum();
    // These totals are the conservation baseline for rounds R2/R3: a later
    // round must decode the same files to the same command count
    // (mc-portal-backend 6.1 D7).
    assert_eq!(files.len(), 34, "banked capture files");
    assert_eq!(commands, 99_114, "banked MC commands");
}
