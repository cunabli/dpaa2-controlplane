//! The table form: list, show and tree text (nested-cli task 2.1; nested-cli design D5).
//!
//! Every line starts with `indent = *( 2SP )`, two spaces per level of depth.

use std::fmt::Write;

use super::Record;
use super::color::{BOLD, Tone, paint};

const INDENT: &str = "  ";

/// A node of a containment tree.
pub trait Node {
    /// The text of the node's own line.
    fn label(&self) -> String;

    /// The nodes it contains, in drawing order.
    fn children(&self) -> &[Self]
    where
        Self: Sized;
}

/// The list-row cells of `record`, in field order.
pub fn cells<R: Record>(record: &R) -> Vec<String> {
    record.values().iter().map(|value| value.cell()).collect()
}

/// Board text may hold any byte; the table form stays printable ASCII.
pub(crate) fn printable(text: &str) -> String {
    text.replace(
        |c: char| c != '\n' && !(c == ' ' || c.is_ascii_graphic()),
        "?",
    )
}

/// Appends a `key: value` line at `depth`, the value in its `tone` when `color` is on.
///
/// `line = indent key ": " value LF`
pub fn line(out: &mut String, depth: usize, key: &str, value: &str, tone: Tone, color: bool) {
    let value = paint(&printable(value), tone.style(), color);
    let _ = writeln!(out, "{}{key}: {value}", INDENT.repeat(depth));
}

/// Appends a `key:` line at `depth`, for a value drawn under it.
///
/// `heading = indent key ":" LF`
pub fn heading(out: &mut String, depth: usize, key: &str) {
    let _ = writeln!(out, "{}{key}:", INDENT.repeat(depth));
}

/// Appends the head of a section of `count` things at `depth`, for the rows drawn under it.
///
/// `section = indent key ": " ( 1*DIGIT / "none" ) LF`
pub fn section(out: &mut String, depth: usize, key: &str, count: usize) {
    let count = if count == 0 {
        "none".to_owned()
    } else {
        count.to_string()
    };
    let _ = writeln!(out, "{}{key}: {count}", INDENT.repeat(depth));
}

/// Appends a line of `text` alone at `depth`.
///
/// `text = indent 1*( SP / VCHAR ) LF`
pub fn text(out: &mut String, depth: usize, text: &str) {
    let _ = writeln!(out, "{}{}", INDENT.repeat(depth), printable(text));
}

/// Appends the `key: value` lines of `record`'s fields at `depth`.
pub fn show<R: Record>(record: &R, depth: usize, color: bool, out: &mut String) {
    for (key, value) in R::FIELDS.iter().zip(record.values()) {
        value.show(key, depth, color, out);
    }
}

/// Appends a table of `rows` at `depth`: an upper-case header, then one row per record. When
/// `color` is on, the header is bold and each cell takes its value's tone; the padding is
/// measured on the uncolored text, so the columns align the same either way. A number is
/// flush right, and so is the header over a column of numbers. A column of JSON-only values,
/// as the first row says, is left out.
///
/// `header = indent column *( 2*SP column ) LF`, each column its field name in upper case;
/// `row = indent cell *( 2*SP cell ) LF`, each cell padded to its column's width.
pub fn list<R: Record>(rows: &[R], depth: usize, color: bool, out: &mut String) {
    let shown: Vec<bool> = rows.first().map_or_else(
        || vec![true; R::FIELDS.len()],
        |row| {
            row.values()
                .iter()
                .map(|value| !value.json_only())
                .collect()
        },
    );
    let body: Vec<Vec<_>> = rows
        .iter()
        .map(|row| {
            row.values()
                .iter()
                .zip(&shown)
                .filter(|(_, shown)| **shown)
                .map(|(value, _)| {
                    let style = value.tone().style();
                    (printable(&value.cell()), style, value.numeric())
                })
                .collect()
        })
        .collect();
    let header = R::FIELDS
        .iter()
        .zip(&shown)
        .filter(|(_, shown)| **shown)
        .enumerate()
        .map(|(column, (field, _))| {
            let numeric = body.first().is_some_and(|row| row[column].2);
            (field.to_uppercase(), BOLD, numeric)
        })
        .collect();
    let table: Vec<Vec<_>> = std::iter::once(header).chain(body).collect();
    let mut widths = vec![0; table[0].len()];
    for row in &table {
        for (width, (cell, _, _)) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.len());
        }
    }
    for row in &table {
        let mut text = INDENT.repeat(depth);
        for ((cell, style, numeric), width) in row.iter().zip(&widths) {
            let padding = " ".repeat(width - cell.len());
            let cell = paint(cell, *style, color);
            if *numeric {
                let _ = write!(text, "{padding}{cell}  ");
            } else {
                let _ = write!(text, "{cell}{padding}  ");
            }
        }
        out.push_str(text.trim_end());
        out.push('\n');
    }
}

/// Appends `root` and everything it contains, drawn with `|-- ` and `` `-- ``.
pub fn tree<N: Node>(root: &N, out: &mut String) {
    out.push_str(&printable(&root.label()));
    out.push('\n');
    branches(root, "", out);
}

fn branches<N: Node>(node: &N, prefix: &str, out: &mut String) {
    let children = node.children();
    for (index, child) in children.iter().enumerate() {
        let last = index + 1 == children.len();
        let (branch, continuation) = if last {
            ("`-- ", "    ")
        } else {
            ("|-- ", "|   ")
        };
        let _ = writeln!(out, "{prefix}{branch}{}", printable(&child.label()));
        branches(child, &format!("{prefix}{continuation}"), out);
    }
}

#[cfg(test)]
mod tests {
    use super::{Node, list, show, tree};

    crate::report::report! {
        /// One interface.
        record Interface { id: u32, state: Option<String> }
        /// One endpoint.
        record Endpoint { peer: &'static str, linked: bool }
        /// One object.
        record Object {
            identity: String,
            num_queues: Option<u32>,
            enabled: bool,
            endpoint: Endpoint,
            interfaces: Vec<Interface>,
        }
    }

    fn object(identity: &str, num_queues: Option<u32>, interfaces: Vec<Interface>) -> Object {
        Object {
            identity: identity.to_owned(),
            num_queues,
            enabled: true,
            endpoint: Endpoint {
                peer: "dpmac.3",
                linked: false,
            },
            interfaces,
        }
    }

    #[test]
    fn a_list_is_a_header_and_one_flat_row_per_item() {
        let rows = vec![
            object("dpni.1", Some(8), vec![Interface { id: 0, state: None }]),
            object("dpni.12", None, vec![]),
        ];
        let mut out = String::new();
        list(&rows, 0, false, &mut out);
        assert_eq!(
            out,
            "IDENTITY  NUM_QUEUES  ENABLED  ENDPOINT     INTERFACES\n\
             dpni.1    8           yes      dpmac.3, no  1\n\
             dpni.12   unknown     yes      dpmac.3, no  0\n"
        );
    }

    #[test]
    fn a_show_nests_by_indentation() {
        let shown = object(
            "dpni.1",
            None,
            vec![
                Interface {
                    id: 0,
                    state: Some("up".to_owned()),
                },
                Interface { id: 1, state: None },
            ],
        );
        let mut out = String::new();
        show(&shown, 0, false, &mut out);
        assert_eq!(
            out,
            "identity: dpni.1\n\
             num_queues: unknown\n\
             enabled: yes\n\
             endpoint:\n\
            \x20 peer: dpmac.3\n\
            \x20 linked: no\n\
             interfaces: 2\n\
            \x20 ID  STATE\n\
            \x20  0  up\n\
            \x20  1  unknown\n"
        );
    }

    struct Container {
        name: &'static str,
        children: Vec<Container>,
    }

    impl Node for Container {
        fn label(&self) -> String {
            self.name.to_owned()
        }

        fn children(&self) -> &[Self] {
            &self.children
        }
    }

    fn leaf(name: &'static str) -> Container {
        Container {
            name,
            children: vec![],
        }
    }

    #[test]
    fn a_tree_draws_last_and_other_children() {
        let root = Container {
            name: "dprc.1",
            children: vec![
                Container {
                    name: "dprc.2",
                    children: vec![leaf("dpni.1"), leaf("dpni.2")],
                },
                Container {
                    name: "dprc.3",
                    children: vec![leaf("dpni.3")],
                },
            ],
        };
        let mut out = String::new();
        tree(&root, &mut out);
        assert_eq!(
            out,
            "dprc.1\n\
             |-- dprc.2\n\
             |   |-- dpni.1\n\
             |   `-- dpni.2\n\
             `-- dprc.3\n\
            \x20   `-- dpni.3\n"
        );
    }
}
