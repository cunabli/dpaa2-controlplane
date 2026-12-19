//! The run function `dpaa2ctl` delegates to, driven on the fake board (nested-cli task 1.4).

use dpaa2_cli::error::exit::Exit;
use dpaa2_cli::report::color::TerminalFacts;

use crate::common::{FakeBoard, NoBoard, Shared, only_basic_styles, run_on, run_with};

#[test]
fn help_goes_to_stdout_without_a_board() {
    let (mut stdout, stderr) = (Vec::new(), Shared::default());
    let code = dpaa2_cli::run(
        ["dpaa2ctl", "--help"],
        &TerminalFacts::default(),
        NoBoard,
        &mut stdout,
        stderr.clone(),
    );
    assert_eq!(code, Exit::Done);
    assert_ne!(stdout, b"");
    assert_eq!(stderr.text(), "");
}

#[test]
fn a_usage_error_goes_to_stderr_without_a_board() {
    let (mut stdout, stderr) = (Vec::new(), Shared::default());
    let code = dpaa2_cli::run(
        ["dpaa2ctl", "no-such-command"],
        &TerminalFacts::default(),
        NoBoard,
        &mut stdout,
        stderr.clone(),
    );
    assert_eq!(code, Exit::Usage);
    assert_eq!(stdout, b"");
    assert_ne!(stderr.text(), "");
}

#[test]
fn a_removed_flat_command_is_a_usage_error() {
    for removed in ["scan", "ensure", "dry-run", "status", "wait-ready"] {
        let (mut stdout, stderr) = (Vec::new(), Shared::default());
        // The board panics if asked for, so a usage error reads nothing from it.
        let code = dpaa2_cli::run(
            ["dpaa2ctl", removed],
            &TerminalFacts::default(),
            NoBoard,
            &mut stdout,
            stderr.clone(),
        );
        assert_eq!(code, Exit::Usage, "{removed}");
        assert_eq!(stdout, b"");
        assert!(
            stderr
                .text()
                .contains(&format!("unrecognized subcommand '{removed}'")),
            "{removed}: {}",
            stderr.text()
        );
    }
}

#[test]
fn a_parent_without_a_command_prints_its_help_without_a_board() {
    for parent in ["intent", "object", "mc", "systemd"] {
        let (mut stdout, stderr) = (Vec::new(), Shared::default());
        let code = dpaa2_cli::run(
            ["dpaa2ctl", parent],
            &TerminalFacts::default(),
            NoBoard,
            &mut stdout,
            stderr.clone(),
        );
        assert_eq!(code, Exit::Usage, "{parent}");
        let help = stderr.text();
        assert!(
            help.contains(&format!("Usage: dpaa2ctl {parent} ")),
            "{help}"
        );
    }
}

#[test]
fn a_global_option_after_a_parent_still_ends_in_its_help() {
    let (mut stdout, stderr) = (Vec::new(), Shared::default());
    let bare = dpaa2_cli::run(
        ["dpaa2ctl", "intent"],
        &TerminalFacts::default(),
        NoBoard,
        &mut stdout,
        stderr.clone(),
    );
    let (mut stdout, with_option) = (Vec::new(), Shared::default());
    let code = dpaa2_cli::run(
        ["dpaa2ctl", "intent", "--root", "dprc.1"],
        &TerminalFacts::default(),
        NoBoard,
        &mut stdout,
        with_option.clone(),
    );
    assert_eq!(bare, Exit::Usage);
    assert_eq!(code, Exit::Usage);
    assert_eq!(with_option.text(), stderr.text());
}

#[test]
fn acceptance_wire_level_diagnostics_leave_stdout_one_json_document() {
    let (code, stdout, stderr) = run_on(
        &["dpaa2ctl", "-vvv", "--format", "json", "mc", "wait-ready"],
        FakeBoard,
    );
    assert_eq!(code, Exit::Done);
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "readiness");
    assert_ne!(stderr, "");
    for line in stderr.lines() {
        assert!(!stdout.contains(line.trim()), "{line}");
    }
}

#[test]
fn default_verbosity_leaves_stderr_empty() {
    let (code, _, stderr) = run_on(&["dpaa2ctl", "mc", "wait-ready"], FakeBoard);
    assert_eq!(code, Exit::Done);
    assert_eq!(stderr, "");
}

#[test]
fn quiet_and_verbose_together_are_a_usage_error_without_a_board() {
    let (code, stdout, stderr) = run_on(&["dpaa2ctl", "-q", "-v", "mc", "wait-ready"], NoBoard);
    assert_eq!(code, Exit::Usage);
    assert_eq!(stdout, "");
    assert_ne!(stderr, "");
}

/// A color terminal's facts on both streams, with `variables` set on top.
fn color_terminal(variables: &[(&str, &str)]) -> TerminalFacts {
    let mut facts = TerminalFacts {
        stdout_is_terminal: true,
        stderr_is_terminal: true,
        term: Some("xterm-256color".to_owned()),
        ..TerminalFacts::default()
    };
    for (key, value) in variables {
        let value = Some((*value).to_owned());
        match *key {
            "NO_COLOR" => facts.no_color = value,
            "TERM" => facts.term = value,
            _ => unreachable!("{key}"),
        }
    }
    facts
}

#[test]
fn forced_color_into_a_pipe_emits_only_basic_styles() {
    // The readiness report holds only a plain value and a plain key, so it has nothing to color.
    let (code, stdout, _) = run_on(
        &["dpaa2ctl", "--color", "always", "mc", "wait-ready"],
        FakeBoard,
    );
    assert_eq!(code, Exit::Done);
    assert_eq!(stdout, "ready: yes\n");
    let (code, help, _) = run_on(&["dpaa2ctl", "--color", "always", "--help"], NoBoard);
    assert_eq!(code, Exit::Done);
    assert!(help.contains("\x1b[1m"), "{help:?}");
    assert!(only_basic_styles(&help), "{help:?}");
    let (code, _, error) = run_on(&["dpaa2ctl", "--color=always", "no-such-command"], NoBoard);
    assert_eq!(code, Exit::Usage);
    assert!(error.contains('\x1b'), "{error:?}");
    assert!(only_basic_styles(&error), "{error:?}");
}

#[test]
fn json_is_never_colored() {
    let (code, stdout, _) = run_on(
        &[
            "dpaa2ctl",
            "--color",
            "always",
            "--format",
            "json",
            "mc",
            "wait-ready",
        ],
        FakeBoard,
    );
    assert_eq!(code, Exit::Done);
    assert!(!stdout.contains('\x1b'), "{stdout:?}");
}

#[test]
fn a_plain_serial_terminal_gets_no_escape() {
    let (_, help, _) = run_with(
        &["dpaa2ctl", "--help"],
        &color_terminal(&[("TERM", "vt220")]),
        NoBoard,
    );
    assert!(!help.contains('\x1b'), "{help:?}");
}

#[test]
fn no_color_wins_over_a_color_terminal() {
    let (_, help, _) = run_with(&["dpaa2ctl", "--help"], &color_terminal(&[]), NoBoard);
    assert!(help.contains('\x1b'), "{help:?}");
    let (_, help, _) = run_with(
        &["dpaa2ctl", "--help"],
        &color_terminal(&[("NO_COLOR", "1")]),
        NoBoard,
    );
    assert!(!help.contains('\x1b'), "{help:?}");
}

#[test]
fn a_usage_error_decides_color_from_stderr() {
    let redirected = TerminalFacts {
        stderr_is_terminal: false,
        ..color_terminal(&[])
    };
    let (code, _, error) = run_with(&["dpaa2ctl", "no-such-command"], &redirected, NoBoard);
    assert_eq!(code, Exit::Usage);
    assert!(!error.contains('\x1b'), "{error:?}");
    let on_terminal = TerminalFacts {
        stdout_is_terminal: false,
        ..color_terminal(&[])
    };
    let (code, _, error) = run_with(&["dpaa2ctl", "no-such-command"], &on_terminal, NoBoard);
    assert_eq!(code, Exit::Usage);
    assert!(error.contains('\x1b'), "{error:?}");
    assert!(only_basic_styles(&error), "{error:?}");
}
