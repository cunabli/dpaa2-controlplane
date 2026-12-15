//! The table form: list, show and tree text (nested-cli task 2.1; nested-cli design D5).

use std::fmt::Write;

use super::Record;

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

/// Appends a `key: value` line at `depth`.
pub fn line(out: &mut String, depth: usize, key: &str, value: &str) {
    let _ = writeln!(out, "{}{key}: {value}", INDENT.repeat(depth));
}

/// Appends a `key:` line at `depth`, for a value drawn under it.
pub fn heading(out: &mut String, depth: usize, key: &str) {
    let _ = writeln!(out, "{}{key}:", INDENT.repeat(depth));
}

/// Appends the `key: value` lines of `record`'s fields at `depth`.
pub fn show<R: Record>(record: &R, depth: usize, out: &mut String) {
    for (key, value) in R::FIELDS.iter().zip(record.values()) {
        value.show(key, depth, out);
    }
}

/// Appends a table of `rows` at `depth`: an upper-case header, then one row per record.
pub fn list<R: Record>(rows: &[R], depth: usize, out: &mut String) {
    let header: Vec<String> = R::FIELDS.iter().map(|field| field.to_uppercase()).collect();
    let body: Vec<Vec<String>> = rows.iter().map(cells).collect();
    let mut widths: Vec<usize> = header.iter().map(String::len).collect();
    for row in &body {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.len());
        }
    }
    for row in std::iter::once(&header).chain(&body) {
        let mut text = INDENT.repeat(depth);
        for (cell, width) in row.iter().zip(&widths) {
            let _ = write!(text, "{cell:width$}  ");
        }
        out.push_str(text.trim_end());
        out.push('\n');
    }
}

/// Appends `root` and everything it contains, drawn with `|-- ` and `` `-- ``.
pub fn tree<N: Node>(root: &N, out: &mut String) {
    out.push_str(&root.label());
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
        let _ = writeln!(out, "{prefix}{branch}{}", child.label());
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
        list(&rows, 0, &mut out);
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
        show(&shown, 0, &mut out);
        assert_eq!(
            out,
            "identity: dpni.1\n\
             num_queues: unknown\n\
             enabled: yes\n\
             endpoint:\n\
            \x20 peer: dpmac.3\n\
            \x20 linked: no\n\
             interfaces:\n\
            \x20 ID  STATE\n\
            \x20 0   up\n\
            \x20 1   unknown\n"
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
