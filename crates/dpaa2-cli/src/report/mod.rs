//! The report contract: a command's result as one typed value, written as a table or as JSON
//! (nested-cli task 2.1; nested-cli design D3).
//!
//! Reports are declared with `report!`, which names each field once, so its JSON key, its
//! `show` key and its `list` header are the same words (nested-cli design D6).

mod json;
pub mod table;

use std::io::{self, Write};

/// The form a report is written in.
#[derive(clap::ValueEnum, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    /// Text for a person to read.
    #[default]
    #[value(help = "Text tables for a person to read")]
    Table,
    /// One JSON document for a program to read.
    #[value(help = "One JSON document for a program to read")]
    Json,
}

/// A command's result: its JSON document kind and its table form.
pub trait Report: serde::Serialize {
    /// The `kind` the JSON document carries.
    const KIND: &'static str;

    /// Appends the table form to `out`.
    fn table(&self, out: &mut String);
}

/// A record: named fields in a fixed order.
pub trait Record {
    /// The field names, in declaration order.
    const FIELDS: &'static [&'static str];

    /// The field values, in declaration order.
    fn values(&self) -> Vec<&dyn Value>;
}

/// How one field reads in a table.
pub trait Value {
    /// The text of the value in a list row.
    fn cell(&self) -> String;

    /// Appends the `key: value` lines of the value at `depth`.
    fn show(&self, key: &str, depth: usize, out: &mut String) {
        table::line(out, depth, key, &self.cell());
    }
}

macro_rules! display_values {
    ($($kind:ty),*) => {
        $(impl Value for $kind {
            fn cell(&self) -> String {
                self.to_string()
            }
        })*
    };
}

display_values!(
    u8,
    u16,
    u32,
    u64,
    usize,
    i8,
    i16,
    i32,
    i64,
    isize,
    String,
    &'static str
);

impl Value for bool {
    fn cell(&self) -> String {
        if *self { "yes" } else { "no" }.to_owned()
    }
}

/// A reading the board could not give is `None`: `unknown` in a table, `null` in JSON.
impl<T: Value> Value for Option<T> {
    fn cell(&self) -> String {
        self.as_ref()
            .map_or_else(|| "unknown".to_owned(), Value::cell)
    }

    fn show(&self, key: &str, depth: usize, out: &mut String) {
        match self {
            Some(value) => value.show(key, depth, out),
            None => table::line(out, depth, key, "unknown"),
        }
    }
}

/// A list of records is a count in a row and a sub-table under its key.
impl<R: Record> Value for Vec<R> {
    fn cell(&self) -> String {
        self.len().to_string()
    }

    fn show(&self, key: &str, depth: usize, out: &mut String) {
        table::heading(out, depth, key);
        table::list(self, depth + 1, out);
    }
}

/// Writes `report` in `format` to `out`.
///
/// # Errors
///
/// Returns the error of `out`, or of the JSON encoder.
pub fn write<R: Report>(report: &R, format: Format, out: &mut dyn Write) -> io::Result<()> {
    match format {
        Format::Json => json::write(report, out),
        Format::Table => {
            let mut text = String::new();
            report.table(&mut text);
            // Board text may hold any byte; the table form stays printable ASCII.
            let text = text.replace(
                |c: char| c != '\n' && !(c == ' ' || c.is_ascii_graphic()),
                "?",
            );
            out.write_all(text.as_bytes())
        }
    }
}

/// `report!` declares report types, each field once. Three item shapes, any number of them:
///
/// - `record Name { field: Type, ... }` — a record: a list row or a nested value.
/// - `show Name("kind") { field: Type, ... }` — a report written as `key: value` lines.
/// - `list Name("kind") of Row;` — a report written as a table of `Row`, under `items` in JSON.
///
/// Doc attributes on items and fields pass through.
macro_rules! report {
    () => {};
    ($(#[$attribute:meta])* record $name:ident { $($fields:tt)* } $($rest:tt)*) => {
        $crate::report::report!(@record $(#[$attribute])* $name { $($fields)* });
        $crate::report::report!($($rest)*);
    };
    ($(#[$attribute:meta])* show $name:ident($kind:literal) { $($fields:tt)* } $($rest:tt)*) => {
        $crate::report::report!(@record $(#[$attribute])* $name { $($fields)* });

        impl $crate::report::Report for $name {
            const KIND: &'static str = $kind;

            fn table(&self, out: &mut String) {
                $crate::report::table::show(self, 0, out);
            }
        }

        $crate::report::report!($($rest)*);
    };
    ($(#[$attribute:meta])* list $name:ident($kind:literal) of $row:ty; $($rest:tt)*) => {
        $(#[$attribute])*
        #[derive(serde::Serialize, Debug)]
        pub struct $name {
            /// One row per object.
            pub items: Vec<$row>,
        }

        impl $crate::report::Report for $name {
            const KIND: &'static str = $kind;

            fn table(&self, out: &mut String) {
                $crate::report::table::list(&self.items, 0, out);
            }
        }

        $crate::report::report!($($rest)*);
    };
    (@record $(#[$attribute:meta])* $name:ident {
        $($(#[$field_attribute:meta])* $field:ident: $kind:ty),* $(,)?
    }) => {
        $(#[$attribute])*
        #[derive(serde::Serialize, Debug)]
        pub struct $name {
            $($(#[$field_attribute])* pub $field: $kind,)*
        }

        impl $crate::report::Record for $name {
            const FIELDS: &'static [&'static str] = &[$(stringify!($field)),*];

            fn values(&self) -> Vec<&dyn $crate::report::Value> {
                vec![$(&self.$field),*]
            }
        }

        /// A nested record is its cells in a row and its fields one level deeper under its key.
        impl $crate::report::Value for $name {
            fn cell(&self) -> String {
                $crate::report::table::cells(self).join(", ")
            }

            fn show(&self, key: &str, depth: usize, out: &mut String) {
                $crate::report::table::heading(out, depth, key);
                $crate::report::table::show(self, depth + 1, out);
            }
        }
    };
}

pub(crate) use report;

#[cfg(test)]
mod tests {
    use super::{Format, write};

    crate::report::report! {
        /// One port.
        record Port { id: u32, up: bool }
        /// One object.
        show Object("object") { identity: String, num_queues: Option<u32>, ports: Vec<Port> }
        /// Every object.
        list Objects("object_list") of Object;
    }

    fn render(format: Format) -> (String, String) {
        let object = Object {
            identity: "dpni.1".to_owned(),
            num_queues: Some(8),
            ports: vec![Port { id: 0, up: true }],
        };
        let mut show = Vec::new();
        write(&object, format, &mut show).unwrap();
        let mut list = Vec::new();
        write(
            &Objects {
                items: vec![object],
            },
            format,
            &mut list,
        )
        .unwrap();
        (
            String::from_utf8(show).unwrap(),
            String::from_utf8(list).unwrap(),
        )
    }

    #[test]
    fn an_attribute_has_one_name_in_json_show_and_list() {
        let (show_json, list_json) = render(Format::Json);
        let show_json: serde_json::Value = serde_json::from_str(&show_json).unwrap();
        let list_json: serde_json::Value = serde_json::from_str(&list_json).unwrap();
        let mut json_keys: Vec<String> = show_json.as_object().unwrap().keys().cloned().collect();
        json_keys.retain(|k| k != "kind" && k != "schema_version");
        let item_keys: Vec<String> = list_json["items"][0]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();

        let (show_text, list_text) = render(Format::Table);
        let show_keys: Vec<String> = show_text
            .lines()
            .filter(|l| !l.starts_with(' '))
            .map(|l| l.split(':').next().unwrap().to_owned())
            .collect();
        let headers: Vec<String> = list_text
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();

        assert_eq!(json_keys, ["identity", "num_queues", "ports"]);
        assert_eq!(item_keys, json_keys);
        assert_eq!(show_keys, json_keys);
        assert_eq!(headers, json_keys);
    }

    #[test]
    fn table_output_is_printable_ascii() {
        let object = Object {
            identity: "caf\u{e9}\ttab".to_owned(),
            num_queues: None,
            ports: vec![],
        };
        let mut out = Vec::new();
        write(&object, Format::Table, &mut out).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "identity: caf??tab\nnum_queues: unknown\nports:\n  ID  UP\n"
        );
        let (show, list) = render(Format::Table);
        for text in [show, list] {
            assert!(
                text.bytes()
                    .all(|b| b == b'\n' || (b' '..=b'~').contains(&b)),
                "{text:?}"
            );
        }
    }
}
