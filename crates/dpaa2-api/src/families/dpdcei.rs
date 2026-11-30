//! The dpdcei create surface — the Rust twin of `models/families/dpdcei.qnt`, filed under
//! `families/` so the path mirrors the model one-to-one (ADR-0018).
//!
//! Both create operands are mandatory; `priority` is write-only on the wire, so the create
//! is the only place it is ever stated (`docs/baseline/dpdcei.md` "Attribute mutability";
//! tier-c-families design D4).

use crate::core::error::Error;

/// The engine a dpdcei binds to, create-time immutable (`restool/mc_v9/fsl_dpdcei.h`:54
/// `enum dpdcei_engine`: compression 0, decompression 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Engine {
    /// `DPDCEI_ENGINE_COMPRESSION`.
    Compression,
    /// `DPDCEI_ENGINE_DECOMPRESSION`.
    Decompression,
}

/// `priority` refined to restool's dpdcei create range `1..=8`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Priority(u8);

impl Priority {
    /// The inclusive lower bound of restool's create range.
    pub const MIN: u8 = 1;
    /// The inclusive upper bound of restool's create range.
    pub const MAX: u8 = 8;

    /// Builds the refined value, refusing anything outside `1..=8`.
    ///
    /// # Errors
    /// [`Error::Config`] naming the field and its range when `v` is out of range.
    pub fn new(v: u8) -> Result<Self, Error> {
        if (Self::MIN..=Self::MAX).contains(&v) {
            Ok(Self(v))
        } else {
            Err(Error::Config(format!(
                "dpdcei priority {v} outside the restool create range {}..={}",
                Self::MIN,
                Self::MAX,
            )))
        }
    }

    /// The raw priority, in `1..=8`.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// A dpdcei's create block; both operands are explicit, with no default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DpdceiCfg {
    /// The bound engine.
    pub engine: Engine,
    /// The queue priority.
    pub priority: Priority,
}

/// What `dpdcei info` prints of the attributes (`restool/dpdcei_commands.c`:288-291 in
/// `print_dpdcei_attr_v10`; tier-c-families design D8). The DCE version is read but never
/// printed, so it has no field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpdceiAttributes {
    /// `dpdcei id:`.
    pub id: Option<u32>,
    /// `DPDCEI engine:`, `None` when absent or undecodable: restool asserts on an unknown
    /// engine (`print_dpdcei_engine`, `restool/dpdcei_commands.c`:164-178).
    pub engine: Option<Engine>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_refuses_zero_and_over_range() {
        for v in [0, 9, u8::MAX] {
            assert!(matches!(Priority::new(v), Err(Error::Config(_))), "{v}");
        }
        for v in 1..=8 {
            assert_eq!(Priority::new(v).map(Priority::get).ok(), Some(v));
        }
    }
}
