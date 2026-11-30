//! The indicator catalog (ADR-0028): known firmware and restool behavior as typed rows,
//! read from the lx2160a IR export. Each row names the behavior, cites its evidence, owns a
//! revisit trigger, and records where it was sighted. Matching is a later judgment; this
//! module only reads the rows.

use serde_json::Value;

/// The lx2160a IR export, embedded so the catalog needs no working directory.
const IR_JSON: &str = include_str!("../../../../data/dpaa2/lx2160a/gen/lx2160a.json");

/// One occurrence of an indicator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sighting {
    /// The evidence id of the witness matched (the observable).
    pub observed: String,
    /// The MC firmware version the witness occurred under.
    pub fw: String,
}

/// One catalog row (ADR-0028).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Indicator {
    /// The stable kebab-case id.
    pub id: String,
    /// The behavior the row names, in plain English.
    pub behavior: String,
    /// The trigger that re-triages the row.
    pub revisit: String,
    /// The evidence ids the row cites.
    pub evidence: Vec<String>,
    /// Where the behavior was observed.
    pub sightings: Vec<Sighting>,
}

/// The parsed catalog, in export order.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    /// The catalog rows.
    pub indicators: Vec<Indicator>,
}

/// The string at `key` in `v`, or an error naming the field.
fn text(v: &Value, key: &str) -> Result<String, String> {
    v[key]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("missing string field `{key}`"))
}

/// The array at `key` in `v`, or an error naming the field.
fn array<'a>(v: &'a Value, key: &str) -> Result<&'a Vec<Value>, String> {
    v[key]
        .as_array()
        .ok_or_else(|| format!("missing array field `{key}`"))
}

impl Catalog {
    /// Reads the embedded IR export's catalog.
    ///
    /// # Panics
    ///
    /// Panics when the embedded export carries no well-formed catalog.
    #[must_use]
    pub fn load() -> Self {
        Self::parse(IR_JSON).expect("the embedded IR export carries the indicator catalog")
    }

    /// Reads the `indicators` map of an lx2160a IR export.
    ///
    /// # Errors
    ///
    /// Returns the first missing or mistyped field.
    pub fn parse(json: &str) -> Result<Self, String> {
        let ir: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let rows = ir["indicators"]
            .as_object()
            .ok_or("missing object field `indicators`")?;
        let indicators = rows
            .values()
            .map(|row| {
                Ok(Indicator {
                    id: text(row, "id")?,
                    behavior: text(row, "behavior")?,
                    revisit: text(row, "revisit")?,
                    evidence: array(row, "evidence")?
                        .iter()
                        .map(|ev| text(ev, "id"))
                        .collect::<Result<_, _>>()?,
                    sightings: array(row, "sightings")?
                        .iter()
                        .map(|s| {
                            Ok(Sighting {
                                observed: text(&s["observed"], "id")?,
                                fw: text(s, "fw")?,
                            })
                        })
                        .collect::<Result<_, String>>()?,
                })
            })
            .collect::<Result<_, String>>()?;
        Ok(Self { indicators })
    }

    /// The row with stable id `id`.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Indicator> {
        self.indicators.iter().find(|i| i.id == id)
    }
}
