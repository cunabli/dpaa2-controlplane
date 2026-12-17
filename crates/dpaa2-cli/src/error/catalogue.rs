//! The public error-code catalogue, embedded from its export `api/gen/error.json`
//! (nested-cli task 2.4; nested-cli design D7).

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::LazyLock;

use crate::report::Report;

/// One code of the catalogue; `--explain` prints it as a report.
#[derive(serde::Deserialize, serde::Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// `E` and four digits.
    pub code: String,
    /// The code's permanent kebab-case name, under the JSON key `name`.
    #[serde(rename = "name")]
    pub title: String,
    /// What happened, in one line.
    pub summary: String,
    /// The detail a report carries, with `{field}` slots; `--explain` does not print it.
    #[serde(default, skip_serializing)]
    pub detail: Option<String>,
    /// Why it is flagged and its impact; it prescribes no solution.
    pub explanation: String,
}

/// The catalogue keyed by code, parsed once. The file is the export the floor drift-checks;
/// a unit test proves it parses, so the parse never fails at run time.
static CATALOGUE: LazyLock<BTreeMap<String, Entry>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../api/gen/error.json"))
        .expect("the embedded error catalogue parses")
});

/// The entry of `code`, if the catalogue holds it.
#[must_use]
pub fn lookup(code: &str) -> Option<&'static Entry> {
    CATALOGUE.get(code)
}

/// Every entry, in code order.
pub fn entries() -> impl Iterator<Item = &'static Entry> {
    CATALOGUE.values()
}

/// The table form is the code and name, the summary, then the explanation.
impl Report for Entry {
    const KIND: &'static str = "error_code";
    const SCHEMA_VERSION: u32 = 1;

    fn table(&self, _color: bool, out: &mut String) {
        let _ = writeln!(
            out,
            "{}: {}\n{}\n\n{}",
            self.code, self.title, self.summary, self.explanation
        );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_embedded_catalogue_parses() {
        assert!(super::entries().count() > 0);
        assert_eq!(super::lookup("E0001").unwrap().title, "unclassified");
        assert!(super::lookup("E9999").is_none());
    }
}
