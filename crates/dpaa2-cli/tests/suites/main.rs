//! Offline preflights of the board suites that drive `dpaa2ctl` (nested-cli task 5.10): each
//! runs the suite's own commands in-process on a fake board and checks the suite's greps against
//! what they print, so a drift in a command or its output fails here instead of on the board
//! (models/board/README.md "Sitting vacuity"). The engine halves of the same suites live in
//! crates/dpaa2-verify/tests; the board-wide vacuity lint there reads these files' consts.

#[path = "../common/mod.rs"]
mod common;

mod admit;
mod dpdmux;
mod dpmac;
mod dprc;
mod dpsw;
mod hal;
mod mvp;
mod object;
mod pool;
mod rollback;
mod show;
mod staging;

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A file of the repository, by its path from the root.
fn repository(path: &str) -> String {
    format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"))
}

/// Whether the system `grep -qE pattern` finds a line of `text`, as the suite runs it.
fn grep(pattern: &str, text: &str) -> bool {
    let mut child = Command::new("grep")
        .args(["-qE", "--", pattern])
        .stdin(Stdio::piped())
        .spawn()
        .expect("grep runs");
    child
        .stdin
        .take()
        .expect("grep's stdin")
        .write_all(text.as_bytes())
        .expect("feed grep");
    child.wait().expect("grep ends").success()
}

/// Asserts that `suite` runs each of `greps` for `step` as `grep -qE '<pattern>'`, and that each
/// pattern finds a line of `text`.
fn assert_step(suite: &str, greps: &[(u32, &str)], step: u32, text: &str) {
    let mut seen = 0;
    for (_, pattern) in greps.iter().filter(|(s, _)| *s == step) {
        assert!(
            suite.contains(&format!("grep -qE '{pattern}' \"$RESULTS/step-{step}-")),
            "step {step}: the suite does not run grep -qE '{pattern}'"
        );
        assert!(
            grep(pattern, text),
            "step {step}: {pattern:?} misses:\n{text}"
        );
        seen += 1;
    }
    assert_ne!(seen, 0, "step {step} has no preflighted grep");
}

/// Asserts that `suite` runs each live-only grep as `grep -qE` against its step's output.
fn assert_live_only(suite: &str, live: &[(u32, &str, &str)]) {
    for (step, pattern, _) in live {
        let target = format!(" \"$RESULTS/step-{step}-");
        assert!(
            suite.contains(&format!("grep -qE '{pattern}'{target}"))
                || suite.contains(&format!("grep -qE \"{pattern}\"{target}")),
            "step {step}: the suite does not run grep -qE {pattern:?}"
        );
    }
}

/// The value the suite's assignment line `<name>="$(...)"`, at any indent, gives over a results
/// directory holding `files`, run by `sh` as the suite runs it.
fn shell_value(suite: &str, name: &str, files: &[(&str, &str)]) -> String {
    let prefix = format!("{name}=\"$(");
    let line = suite_line(suite, &prefix);
    run_sh(name, &format!("{line}\nprintf %s \"${name}\""), files)
}

/// What the suite's one-line function `<name>() { ... }` prints when `sh` runs `call` over a
/// results directory holding `files`, as the suite runs it.
fn shell_function(suite: &str, name: &str, call: &str, files: &[(&str, &str)]) -> String {
    let line = suite_line(suite, &format!("{name}() {{ "));
    run_sh(name, &format!("{line}\n{call}"), files)
}

/// The suite's line that starts with `prefix` at any indent, trimmed.
fn suite_line<'a>(suite: &'a str, prefix: &str) -> &'a str {
    suite
        .lines()
        .map(str::trim_start)
        .find(|line| line.starts_with(prefix))
        .unwrap_or_else(|| panic!("the suite has a line starting {prefix:?}"))
}

/// What `sh -c script` prints over a results directory holding `files`.
fn run_sh(name: &str, script: &str, files: &[(&str, &str)]) -> String {
    // Two tests reading a same-named value run at once, so each call has a directory of its own.
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let results = std::env::temp_dir().join(format!(
        "dpaa2ctl-suites-{}-{name}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&results).expect("a results directory");
    for (file, text) in files {
        std::fs::write(results.join(file), text).expect("write a step file");
    }
    let output = Command::new("sh")
        .arg("-c")
        .arg(script)
        .env("RESULTS", &results)
        .output()
        .expect("sh runs");
    std::fs::remove_dir_all(&results).expect("remove the results directory");
    String::from_utf8(output.stdout).expect("utf-8")
}
