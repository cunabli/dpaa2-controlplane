//! `systemd service` on a kept fake board, a recording udev and a link directory of each test's
//! own (nested-cli task 4.2; nested-cli design D13).

/// Asserts a snapshot kept beside the other `systemd` snapshots, named by its module path.
macro_rules! snapshot {
    ($name:expr, $value:expr) => {
        insta::with_settings!({ snapshot_path => "../snapshots" }, {
            insta::assert_snapshot!($name, $value);
        })
    };
}

mod apply;
mod plan;

use std::fs;
use std::path::PathBuf;

use dpaa2_api::core::model::MacAddr;
use dpaa2_cli::error::exit::Exit;

use crate::common::board::Kept;
use crate::common::{assert_plain_words, intent_file, run_on};

/// A link directory of one test, not made yet and removed with its contents when dropped. The
/// path is relative to the test's working directory, so the reports that name it read the same
/// on every machine.
pub struct Links(PathBuf);

impl Links {
    pub fn new(test: &str) -> Self {
        Self(PathBuf::from(format!(
            "../../target/tmp/dpaa2ctl-links-{test}"
        )))
    }

    pub fn text(&self) -> String {
        self.0.display().to_string()
    }

    pub fn exists(&self) -> bool {
        self.0.exists()
    }

    /// The names of the files in the directory, sorted; none when it does not exist.
    pub fn files(&self) -> Vec<String> {
        let Ok(listing) = fs::read_dir(&self.0) else {
            return Vec::new();
        };
        let mut names: Vec<String> = listing
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    pub fn read(&self, file: &str) -> String {
        fs::read_to_string(self.0.join(file)).unwrap()
    }
}

impl Drop for Links {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Converges `board` to `text` through `intent apply`, which writes no link file.
pub fn converge(board: &Kept, text: &str) {
    let file = intent_file(text);
    let arguments = [
        "dpaa2ctl",
        "intent",
        "apply",
        "--config",
        &file,
        "--allow",
        "disruptive",
    ];
    let (code, _, stderr) = run_on(&arguments, board.clone());
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
}

/// Runs `systemd service <command>` on `board` with `text` as the intent, `links` as the link
/// directory and any further `options`; a table on stdout is checked for plain words.
pub fn service(
    board: &Kept,
    format: &str,
    command: &str,
    text: &str,
    links: &Links,
    options: &[&str],
) -> (Exit, String, String) {
    let file = intent_file(text);
    let directory = links.text();
    let mut arguments = vec![
        "dpaa2ctl",
        "--format",
        format,
        "systemd",
        "service",
        command,
        "--config",
        &file,
        "--link-dir",
        &directory,
    ];
    arguments.extend_from_slice(options);
    let (code, stdout, stderr) = run_on(&arguments, board.clone());
    if format == "table" {
        assert_plain_words(&stdout);
    }
    (code, stdout, stderr)
}

/// The burned-in MAC of dpmac.4 on the fresh board, which its dpni inherits.
pub fn port_mac() -> String {
    MacAddr::new([0x02, 0, 0, 0, 0, 4]).to_string()
}

/// The JSON document a run printed.
pub fn json(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap()
}
