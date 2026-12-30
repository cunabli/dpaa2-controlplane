//! The report contract: a command's result as one typed value, written as a table or as JSON
//! (nested-cli task 2.1; nested-cli design D3).
//!
//! Reports are declared with `report!`, which names each field once, so its JSON key, its
//! `show` key and its `list` header are the same words (nested-cli design D6).

pub mod cell;
pub mod color;
pub mod journal;
mod json;
pub(crate) mod reconcile;
pub mod table;

use std::io::{self, Write};

use self::color::Tone;

/// The form a report is written in. A variant's doc is for the code; its help is hidden from
/// clap and lives in api/help/global.cue (ADR-0029).
#[derive(clap::ValueEnum, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    /// Text for a person to read.
    #[default]
    #[value(help = None)]
    Table,
    /// One JSON document for a program to read.
    #[value(help = None)]
    Json,
}

/// A command's result: its JSON document kind and its table form.
pub trait Report: serde::Serialize {
    /// The `kind` the JSON document carries.
    const KIND: &'static str;

    /// The `schema_version` the JSON document carries, one number per kind.
    const SCHEMA_VERSION: u32;

    /// Appends the table form to `out`, colored when `color` is on.
    fn table(&self, color: bool, out: &mut String);
}

/// A record: named fields in a fixed order.
pub trait Record {
    /// The field names, in declaration order.
    const FIELDS: &'static [&'static str];

    /// The field values, in declaration order.
    fn values(&self) -> Vec<&dyn Value>;

    /// Whether each field is written in JSON only, in declaration order; its type decides.
    #[must_use]
    fn json_only() -> Vec<bool>;
}

/// How one field reads in a table.
pub trait Value {
    /// The text of the value in a list row.
    fn cell(&self) -> String;

    /// The color of the value, declared once by its type; plain unless the type says otherwise.
    fn tone(&self) -> Tone {
        Tone::Plain
    }

    /// Whether the value is a number, written flush right in a list column; a value that can
    /// be a word instead is not.
    fn numeric(&self) -> bool {
        false
    }

    /// Whether a value of this type is written in JSON only: a list leaves out its column.
    #[must_use]
    fn json_only() -> bool
    where
        Self: Sized,
    {
        false
    }

    /// Appends the `key: value` lines of the value at `depth`.
    fn show(&self, key: &str, depth: usize, color: bool, out: &mut String) {
        table::line(out, depth, key, &self.cell(), self.tone(), color);
    }
}

macro_rules! display_values {
    ($numeric:literal: $($kind:ty),*) => {
        $(impl Value for $kind {
            fn cell(&self) -> String {
                self.to_string()
            }

            fn numeric(&self) -> bool {
                $numeric
            }
        })*
    };
}

display_values!(true: u8, u16, u32, u64, usize, i8, i16, i32, i64, isize);
display_values!(false: String, &'static str);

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

    fn tone(&self) -> Tone {
        self.as_ref().map_or(Tone::Plain, Value::tone)
    }

    fn show(&self, key: &str, depth: usize, color: bool, out: &mut String) {
        match self {
            Some(value) => value.show(key, depth, color, out),
            None => table::line(out, depth, key, "unknown", Tone::Plain, color),
        }
    }
}

/// A list of records is a count in a row, and a section with a sub-table under its key.
impl<R: Record> Value for Vec<R> {
    fn cell(&self) -> String {
        self.len().to_string()
    }

    fn show(&self, key: &str, depth: usize, color: bool, out: &mut String) {
        table::section(out, depth, key, self.len());
        if !self.is_empty() {
            table::list(self, depth + 1, color, out);
        }
    }
}

/// A section the table form writes only when it has rows; JSON always lists it.
///
/// `optional-section = [ section ]`
#[derive(serde::Serialize, Debug)]
#[serde(transparent)]
pub struct IfAny<R>(pub Vec<R>);

impl<R: Record> Value for IfAny<R> {
    fn cell(&self) -> String {
        self.0.cell()
    }

    fn show(&self, key: &str, depth: usize, color: bool, out: &mut String) {
        if !self.0.is_empty() {
            self.0.show(key, depth, color, out);
        }
    }
}

/// Rows written as a table under the line before them, with no section head of their own;
/// JSON lists them.
///
/// `rows = list`, one level deeper than the line before
#[derive(serde::Serialize, Debug)]
#[serde(transparent)]
pub struct Rows<R>(pub Vec<R>);

impl<R: Record> Value for Rows<R> {
    fn cell(&self) -> String {
        self.0.cell()
    }

    fn show(&self, _key: &str, depth: usize, color: bool, out: &mut String) {
        table::list(&self.0, depth + 1, color, out);
    }
}

/// A field written in JSON only: the table form leaves it out.
#[derive(serde::Serialize, PartialEq, Debug)]
#[serde(transparent)]
pub struct JsonOnly<T>(pub T);

impl<T> Value for JsonOnly<T> {
    fn cell(&self) -> String {
        String::new()
    }

    fn json_only() -> bool {
        true
    }

    fn show(&self, _key: &str, _depth: usize, _color: bool, _out: &mut String) {}
}

/// A value that moves on its own, as a counter ticks with traffic: written as the value it
/// holds, never counted as a change (object-mutations design D2).
#[derive(serde::Serialize, Debug)]
#[serde(transparent)]
pub struct Volatile<T>(pub T);

impl<T> PartialEq for Volatile<T> {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl<T: Value> Value for Volatile<T> {
    fn cell(&self) -> String {
        self.0.cell()
    }

    fn tone(&self) -> Tone {
        self.0.tone()
    }

    fn numeric(&self) -> bool {
        self.0.numeric()
    }

    fn json_only() -> bool {
        T::json_only()
    }

    fn show(&self, key: &str, depth: usize, color: bool, out: &mut String) {
        self.0.show(key, depth, color, out);
    }
}

/// The name of a field as `report!` declares it: a raw identifier such as `r#in` is `in`.
#[must_use]
pub const fn field_name(declared: &'static str) -> &'static str {
    match declared.as_bytes() {
        [b'r', b'#', rest @ ..] => match std::str::from_utf8(rest) {
            Ok(name) => name,
            Err(_) => declared,
        },
        _ => declared,
    }
}

/// Writes `report` in `format` to `out`; the table form is colored when `color` is on, JSON
/// never is.
///
/// # Errors
///
/// Returns the error of `out`, or of the JSON encoder.
pub fn write<R: Report>(
    report: &R,
    format: Format,
    color: bool,
    out: &mut dyn Write,
) -> io::Result<()> {
    match format {
        Format::Json => json::write(report, out),
        Format::Table => {
            let mut text = String::new();
            report.table(color, &mut text);
            out.write_all(text.as_bytes())
        }
    }
}

/// The JSON document `report` is written as, as one value.
pub(crate) fn document<R: Report>(report: &R) -> serde_json::Value {
    json::document(report)
}

/// `report!` declares report types, each field once. Three item shapes, any number of them:
///
/// - `record Name { field: Type, ... }` — a record: a list row or a nested value.
/// - `show Name("kind", version) { field: Type, ... }` — a report written as `key: value` lines.
/// - `list Name("kind", version) of Row;` — a report written as a table of `Row`, under `items`
///   in JSON.
/// - `show Name("kind", version) extends Base { field: Type, ... }` — the report `Base` under a
///   kind of its own, followed by more fields: its JSON keys sit beside `Base`'s, and its lines
///   follow `Base`'s table. `Base`'s fields are not stated again.
///
/// Doc attributes on items and fields pass through. A field named by a keyword is declared raw,
/// as `r#in`, and keeps its plain name, `in`, in all three forms.
macro_rules! report {
    () => {};
    ($(#[$attribute:meta])* record $name:ident { $($fields:tt)* } $($rest:tt)*) => {
        $crate::report::report!(@record $(#[$attribute])* $name { $($fields)* });
        $crate::report::report!($($rest)*);
    };
    ($(#[$attribute:meta])* show $name:ident($kind:literal, $version:literal) { $($fields:tt)* } $($rest:tt)*) => {
        $crate::report::report!(@record $(#[$attribute])* $name { $($fields)* });

        impl $crate::report::Report for $name {
            const KIND: &'static str = $kind;
            const SCHEMA_VERSION: u32 = $version;

            fn table(&self, color: bool, out: &mut String) {
                $crate::report::table::show(self, 0, color, out);
            }
        }

        $crate::report::report!($($rest)*);
    };
    ($(#[$attribute:meta])* show $name:ident($kind:literal, $version:literal) extends $base:ty {
        $($(#[$field_attribute:meta])* $field:ident: $type:ty),* $(,)?
    } $($rest:tt)*) => {
        $(#[$attribute])*
        #[derive(serde::Serialize, Debug)]
        pub struct $name {
            /// The report this one extends.
            #[serde(flatten)]
            pub base: $base,
            $($(#[$field_attribute])* pub $field: $type,)*
        }

        impl $crate::report::Report for $name {
            const KIND: &'static str = $kind;
            const SCHEMA_VERSION: u32 = $version;

            fn table(&self, color: bool, out: &mut String) {
                $crate::report::Report::table(&self.base, color, out);
                $($crate::report::Value::show(
                    &self.$field,
                    $crate::report::field_name(stringify!($field)),
                    0,
                    color,
                    out,
                );)*
            }
        }

        $crate::report::report!($($rest)*);
    };
    ($(#[$attribute:meta])* list $name:ident($kind:literal, $version:literal) of $row:ty; $($rest:tt)*) => {
        $(#[$attribute])*
        #[derive(serde::Serialize, Debug)]
        pub struct $name {
            /// One row per object.
            pub items: Vec<$row>,
        }

        impl $crate::report::Report for $name {
            const KIND: &'static str = $kind;
            const SCHEMA_VERSION: u32 = $version;

            fn table(&self, color: bool, out: &mut String) {
                $crate::report::table::list(&self.items, 0, color, out);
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
            const FIELDS: &'static [&'static str] =
                &[$($crate::report::field_name(stringify!($field))),*];

            fn values(&self) -> Vec<&dyn $crate::report::Value> {
                vec![$(&self.$field),*]
            }

            fn json_only() -> Vec<bool> {
                vec![$(<$kind as $crate::report::Value>::json_only()),*]
            }
        }

        /// A nested record is its cells in a row and its fields one level deeper under its key.
        impl $crate::report::Value for $name {
            fn cell(&self) -> String {
                $crate::report::table::cells(self).join(", ")
            }

            fn show(&self, key: &str, depth: usize, color: bool, out: &mut String) {
                $crate::report::table::heading(out, depth, key);
                $crate::report::table::show(self, depth + 1, color, out);
            }
        }
    };
}

pub(crate) use report;

#[cfg(test)]
mod tests {
    use super::color::{Tone, only_basic_styles, strip};
    use super::{Format, Value, write};

    crate::report::report! {
        /// One port.
        record Port { id: u32, up: bool }
        /// One object.
        show Object("object", 1) { identity: String, num_queues: Option<u32>, ports: Vec<Port> }
        /// Every object.
        list Objects("object_list", 1) of Object;
    }

    fn render(format: Format) -> (String, String) {
        let object = Object {
            identity: "dpni.1".to_owned(),
            num_queues: Some(8),
            ports: vec![Port { id: 0, up: true }],
        };
        let mut show = Vec::new();
        write(&object, format, false, &mut show).unwrap();
        let mut list = Vec::new();
        write(
            &Objects {
                items: vec![object],
            },
            format,
            false,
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

    crate::report::report! {
        /// One placement.
        record Placement { r#in: String }
        /// Every placement.
        list Placements("placement_list", 1) of Placement;
    }

    #[test]
    fn a_keyword_field_keeps_its_plain_name() {
        let placements = Placements {
            items: vec![Placement {
                r#in: "dprc.1".to_owned(),
            }],
        };
        let mut table = Vec::new();
        write(&placements, Format::Table, false, &mut table).unwrap();
        assert_eq!(String::from_utf8(table).unwrap(), "IN\ndprc.1\n");
        let mut json = Vec::new();
        write(&placements, Format::Json, false, &mut json).unwrap();
        let document: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(document["items"][0]["in"], "dprc.1");
    }

    crate::report::report! {
        /// One placement with a note for programs.
        record Noted { r#in: String, note: super::JsonOnly<u32> }
        /// Every noted placement.
        list Noteds("noted_list", 1) of Noted;
    }

    #[test]
    fn a_json_only_field_has_no_column() {
        let noteds = Noteds {
            items: vec![Noted {
                r#in: "dprc.1".to_owned(),
                note: super::JsonOnly(7),
            }],
        };
        let mut table = Vec::new();
        write(&noteds, Format::Table, false, &mut table).unwrap();
        assert_eq!(String::from_utf8(table).unwrap(), "IN\ndprc.1\n");
        let mut json = Vec::new();
        write(&noteds, Format::Json, false, &mut json).unwrap();
        let document: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(document["items"][0]["note"], 7);
    }

    crate::report::report! {
        /// Placements listed only when there are some.
        show Sparse("sparse", 1) { placements: super::IfAny<Placement> }
    }

    #[test]
    fn an_empty_optional_section_is_not_written() {
        let mut table = Vec::new();
        let none = Sparse {
            placements: super::IfAny(vec![]),
        };
        write(&none, Format::Table, false, &mut table).unwrap();
        assert_eq!(String::from_utf8(table).unwrap(), "");
        let mut json = Vec::new();
        write(&none, Format::Json, false, &mut json).unwrap();
        let document: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(document["placements"], serde_json::json!([]));
        let some = Sparse {
            placements: super::IfAny(vec![Placement {
                r#in: "dprc.1".to_owned(),
            }]),
        };
        let mut table = Vec::new();
        write(&some, Format::Table, false, &mut table).unwrap();
        assert_eq!(
            String::from_utf8(table).unwrap(),
            "placements: 1\n  IN\n  dprc.1\n"
        );
    }

    crate::report::report! {
        /// An object and where it is placed.
        show Placed("placed_object", 1) extends Object { placements: Vec<Placement> }
    }

    #[test]
    fn an_extended_report_is_its_base_then_its_own_fields() {
        let placed = Placed {
            base: Object {
                identity: "dpni.1".to_owned(),
                num_queues: Some(8),
                ports: vec![],
            },
            placements: vec![Placement {
                r#in: "dprc.1".to_owned(),
            }],
        };
        let mut table = Vec::new();
        write(&placed, Format::Table, false, &mut table).unwrap();
        assert_eq!(
            String::from_utf8(table).unwrap(),
            "identity: dpni.1\nnum_queues: 8\nports: none\nplacements: 1\n  IN\n  dprc.1\n"
        );
        let mut json = Vec::new();
        write(&placed, Format::Json, false, &mut json).unwrap();
        let text = String::from_utf8(json).unwrap();
        let keys: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with("  \""))
            .filter_map(|line| line.split('"').nth(1))
            .collect();
        assert_eq!(
            keys,
            [
                "kind",
                "schema_version",
                "identity",
                "num_queues",
                "ports",
                "placements"
            ]
        );
        assert!(text.contains("\"kind\": \"placed_object\""), "{text}");
    }

    crate::report::report! {
        /// One counted object.
        #[derive(PartialEq)]
        show Counted("counted", 1) { identity: String, frames: super::Volatile<u64> }
    }

    #[test]
    fn a_volatile_value_is_written_as_its_own_and_never_differs() {
        let counted = |frames| Counted {
            identity: "dpni.1".to_owned(),
            frames: super::Volatile(frames),
        };
        assert_eq!(super::Volatile(1), super::Volatile(2));
        assert_eq!(counted(1), counted(2));
        assert_ne!(
            counted(1),
            Counted {
                identity: "dpni.2".to_owned(),
                ..counted(1)
            }
        );
        let mut table = Vec::new();
        write(&counted(7), Format::Table, false, &mut table).unwrap();
        assert_eq!(
            String::from_utf8(table).unwrap(),
            "identity: dpni.1\nframes: 7\n"
        );
        let mut json = Vec::new();
        write(&counted(7), Format::Json, false, &mut json).unwrap();
        let document: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(document["frames"], 7);
        assert!(super::Volatile(7_u64).numeric());
    }

    #[test]
    fn table_output_is_printable_ascii() {
        let object = Object {
            identity: "caf\u{e9}\ttab".to_owned(),
            num_queues: None,
            ports: vec![],
        };
        let mut out = Vec::new();
        write(&object, Format::Table, false, &mut out).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "identity: caf??tab\nnum_queues: unknown\nports: none\n"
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

    /// A state whose type declares its tone.
    #[derive(serde::Serialize, Debug)]
    pub enum Link {
        Up,
        Down,
    }

    impl Value for Link {
        fn cell(&self) -> String {
            match self {
                Self::Up => "up",
                Self::Down => "down",
            }
            .to_owned()
        }

        fn tone(&self) -> Tone {
            match self {
                Self::Up => Tone::Good,
                Self::Down => Tone::Bad,
            }
        }
    }

    crate::report::report! {
        /// One link.
        record Wire { identity: String, link: Link, peer: Option<Link> }
        /// Every link.
        list Wires("wire_list", 1) of Wire;
        /// One link, shown.
        show Shown("wire", 1) { identity: String, link: Link, peer: Option<Link> }
    }

    fn written<R: super::Report>(report: &R, color: bool) -> String {
        let mut out = Vec::new();
        write(report, Format::Table, color, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn color_bolds_the_header_and_tones_cells_without_moving_columns() {
        let wires = Wires {
            items: vec![
                Wire {
                    identity: "dpni.1".to_owned(),
                    link: Link::Up,
                    peer: None,
                },
                Wire {
                    identity: "dpni.12".to_owned(),
                    link: Link::Down,
                    peer: Some(Link::Up),
                },
            ],
        };
        let plain = written(&wires, false);
        let colored = written(&wires, true);
        assert!(!plain.contains('\x1b'), "{plain:?}");
        assert!(colored.starts_with("\x1b[1mIDENTITY\x1b[0m"), "{colored:?}");
        assert!(colored.contains("\x1b[32mup\x1b[0m"), "{colored:?}");
        assert!(colored.contains("\x1b[31mdown\x1b[0m"), "{colored:?}");
        assert!(colored.contains("  unknown\n"), "{colored:?}");
        assert!(only_basic_styles(&colored), "{colored:?}");
        assert_eq!(strip(&colored), plain);
    }

    #[test]
    fn color_tones_a_shown_value_and_leaves_its_key_plain() {
        let shown = Shown {
            identity: "dpni.1".to_owned(),
            link: Link::Down,
            peer: Some(Link::Up),
        };
        let plain = written(&shown, false);
        let colored = written(&shown, true);
        assert_eq!(plain, "identity: dpni.1\nlink: down\npeer: up\n");
        assert_eq!(
            colored,
            "identity: dpni.1\nlink: \x1b[31mdown\x1b[0m\npeer: \x1b[32mup\x1b[0m\n"
        );
        assert!(only_basic_styles(&colored), "{colored:?}");
    }
}
