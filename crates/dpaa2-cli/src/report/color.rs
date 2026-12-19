//! When output is colored, and with which styles (nested-cli task 2.2; nested-cli design D10).

use anstyle::{AnsiColor, Style};

use super::Format;

/// The `--color` choice.
#[derive(clap::ValueEnum, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ColorChoice {
    #[default]
    Auto,
    Always,
    Never,
}

/// What the invocation's environment says about its output and diagnostics; `main` collects it.
#[derive(Clone, Debug, Default)]
pub struct TerminalFacts {
    /// Whether stdout is a terminal.
    pub stdout_is_terminal: bool,
    /// Whether stderr is a terminal.
    pub stderr_is_terminal: bool,
    /// The value of `NO_COLOR`.
    pub no_color: Option<String>,
    /// The value of `CLICOLOR_FORCE`.
    pub clicolor_force: Option<String>,
    /// The value of `TERM`.
    pub term: Option<String>,
    /// The value of `COLORTERM`.
    pub colorterm: Option<String>,
    /// The value of `RUST_LOG`, which overrides the diagnostics flags.
    pub rust_log: Option<String>,
    /// The value of the hold variable, in the board witness build only (R23; ADR-0024).
    #[cfg(feature = "board-witness")]
    pub test_hold: Option<String>,
}

/// Whether output in `format` is colored under `choice` and the environment `facts`, written to
/// a stream that `is_terminal` says is a terminal or not.
#[must_use]
pub(crate) fn colored(
    choice: ColorChoice,
    format: Format,
    is_terminal: bool,
    facts: &TerminalFacts,
) -> bool {
    let non_empty = |value: &Option<String>| value.as_deref().is_some_and(|v| !v.is_empty());
    match (format, choice) {
        (Format::Json, _) | (Format::Table, ColorChoice::Never) => false,
        (Format::Table, ColorChoice::Always) => true,
        (Format::Table, ColorChoice::Auto) => {
            if non_empty(&facts.no_color) {
                false
            } else if facts.clicolor_force.as_deref().is_some_and(|v| v != "0") {
                true
            } else {
                is_terminal
                    && (non_empty(&facts.colorterm)
                        || facts.term.as_deref().is_some_and(names_a_color_terminal))
            }
        }
    }
}

/// Whether `term` names a color terminal. Deliberately conservative: a terminal not named
/// here, such as `vt220` or `dumb`, gets no color.
fn names_a_color_terminal(term: &str) -> bool {
    let family = term.split(['-', '.']).next().unwrap_or_default();
    term.contains("color") || ["xterm", "linux", "tmux", "screen", "rxvt", "ansi"].contains(&family)
}

/// The color a value carries, from its type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    /// No color.
    #[default]
    Plain,
    /// As wanted, up, created.
    Good,
    /// Pending, changing, a warning.
    Pending,
    /// An error, down, destroyed.
    Bad,
}

impl Tone {
    /// The style the tone is drawn in.
    #[must_use]
    pub const fn style(self) -> Style {
        match self {
            Self::Plain => Style::new(),
            Self::Good => AnsiColor::Green.on_default(),
            Self::Pending => AnsiColor::Yellow.on_default(),
            Self::Bad => AnsiColor::Red.on_default(),
        }
    }
}

/// Emphasis, for headers.
pub const BOLD: Style = Style::new().bold();

/// `text` in `style` when `color` is on, else `text` unchanged.
#[must_use]
pub fn paint(text: &str, style: Style, color: bool) -> String {
    if color {
        format!("{}{text}{}", style.render(), style.render_reset())
    } else {
        text.to_owned()
    }
}

/// Whether every escape sequence in `text` sets only bold, green, yellow or red, or resets.
#[cfg(test)]
pub(crate) fn only_basic_styles(text: &str) -> bool {
    text.split('\x1b').skip(1).all(|sequence| {
        sequence
            .strip_prefix('[')
            .and_then(|rest| rest.split_once('m'))
            .is_some_and(|(parameters, _)| {
                parameters
                    .split(';')
                    .all(|p| ["", "0", "1", "31", "32", "33"].contains(&p))
            })
    })
}

/// `text` without its `ESC [ ... m` sequences.
#[cfg(test)]
pub(crate) fn strip(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('\x1b') {
        out.push_str(&rest[..start]);
        rest = rest[start..].split_once('m').map_or("", |(_, after)| after);
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::{ColorChoice, TerminalFacts, colored};
    use crate::report::Format;

    fn facts(variables: &[(&str, &str)]) -> TerminalFacts {
        let value = |key: &str| {
            variables
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| (*value).to_owned())
        };
        TerminalFacts {
            no_color: value("NO_COLOR"),
            clicolor_force: value("CLICOLOR_FORCE"),
            term: value("TERM"),
            colorterm: value("COLORTERM"),
            ..TerminalFacts::default()
        }
    }

    /// The choice, the format, whether the stream is a terminal, the variables set, and the verdict.
    type Row<'a> = (ColorChoice, Format, bool, &'a [(&'a str, &'a str)], bool);

    #[test]
    fn the_policy_truth_table() {
        use ColorChoice::{Always, Auto, Never};
        use Format::{Json, Table};
        let rows: &[Row<'_>] = &[
            (Auto, Table, true, &[("TERM", "vt220")], false),
            (Auto, Table, true, &[("TERM", "vt102")], false),
            (Auto, Table, true, &[("TERM", "vt100")], false),
            (Auto, Table, true, &[("TERM", "dumb")], false),
            (Auto, Table, true, &[("TERM", "")], false),
            (Auto, Table, true, &[], false),
            (Auto, Table, true, &[("TERM", "xterm-256color")], true),
            (
                Auto,
                Table,
                true,
                &[("TERM", "screen.xterm-256color")],
                true,
            ),
            (Auto, Table, true, &[("TERM", "xterm")], true),
            (Auto, Table, true, &[("TERM", "linux")], true),
            (Auto, Table, true, &[("TERM", "rxvt-unicode")], true),
            (Auto, Table, false, &[("TERM", "xterm-256color")], false),
            (
                Auto,
                Table,
                true,
                &[("TERM", "xterm-256color"), ("NO_COLOR", "1")],
                false,
            ),
            (
                Auto,
                Table,
                true,
                &[("TERM", "xterm-256color"), ("NO_COLOR", "")],
                true,
            ),
            (Auto, Table, false, &[("CLICOLOR_FORCE", "1")], true),
            (Auto, Table, false, &[("CLICOLOR_FORCE", "0")], false),
            (
                Auto,
                Table,
                false,
                &[("CLICOLOR_FORCE", "1"), ("NO_COLOR", "1")],
                false,
            ),
            (
                Auto,
                Table,
                true,
                &[("TERM", "vt220"), ("COLORTERM", "truecolor")],
                true,
            ),
            (
                Auto,
                Table,
                false,
                &[("TERM", "vt220"), ("COLORTERM", "truecolor")],
                false,
            ),
            (Always, Table, false, &[], true),
            (Always, Table, false, &[("NO_COLOR", "1")], true),
            (Never, Table, true, &[("TERM", "xterm-256color")], false),
            (Never, Table, false, &[("CLICOLOR_FORCE", "1")], false),
            (Always, Json, true, &[("TERM", "xterm-256color")], false),
            (Auto, Json, false, &[("CLICOLOR_FORCE", "1")], false),
        ];
        for (choice, format, is_terminal, variables, expected) in rows {
            assert_eq!(
                colored(*choice, *format, *is_terminal, &facts(variables)),
                *expected,
                "{choice:?} {format:?} terminal={is_terminal} {variables:?}"
            );
        }
    }
}
