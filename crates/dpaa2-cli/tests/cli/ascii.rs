//! Every committed snapshot of the command tree is printable ASCII
//! (nested-cli task 2.2; nested-cli design D10).

use std::fs;
use std::path::Path;

// The flat commands' snapshots are not held to it; this exemption goes at nested-cli task 5.9.
const EXEMPT: &str = "flat";

/// The snapshot files under `directory`: `.snap`, `.stdout` and `.stderr`.
fn snapshots(directory: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().unwrap() != EXEMPT {
                snapshots(&path, out);
            }
        } else if path.extension().is_some_and(|extension| {
            ["snap", "stdout", "stderr"].contains(&extension.to_str().unwrap())
        }) {
            out.push(path);
        }
    }
}

#[test]
fn committed_snapshots_are_printable_ascii() {
    let mut files = Vec::new();
    snapshots(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests"),
        &mut files,
    );
    assert!(
        files
            .iter()
            .any(|file| file.ends_with("cli__help__root.snap"))
    );
    let mut offending = Vec::new();
    for file in files {
        let bytes = fs::read(&file).unwrap();
        if let Some(line) = bytes
            .split(|b| *b == b'\n')
            .position(|line| !line.iter().all(|b| (b' '..=b'~').contains(b)))
        {
            offending.push(format!("{}:{}", file.display(), line + 1));
        }
    }
    assert!(offending.is_empty(), "not printable ASCII: {offending:#?}");
}
