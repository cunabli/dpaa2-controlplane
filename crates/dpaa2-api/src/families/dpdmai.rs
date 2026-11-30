//! The dpdmai create surface — the Rust twin of `models/families/dpdmai.qnt`, filed under
//! `families/` so the path mirrors the model one-to-one (ADR-0018).
//!
//! Every create operand is explicit: a create never rides the MC's undocumented
//! `num_queues` default, so [`DpdmaiCfg`] has no `Default` and no constructor that omits an
//! operand (DPDMAI-I5, `docs/baseline/dpdmai.md`; tier-c-families design D4).

use crate::core::error::Error;

/// One queue priority refined to restool's dpdmai create range `1..=8`
/// (`restool/dpdmai_commands.c` `parse_dpdmai_priorities`).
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
                "dpdmai priority {v} outside the restool create range {}..={}",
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

/// `num_queues` refined to restool's dpdmai create range `1..=16`
/// (`restool/dpdmai_commands.c` `--num-queues` parse).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NumQueues(u8);

impl NumQueues {
    /// The inclusive lower bound of restool's create range.
    pub const MIN: u8 = 1;
    /// The inclusive upper bound of restool's create range.
    pub const MAX: u8 = 16;

    /// Builds the refined value, refusing anything outside `1..=16`.
    ///
    /// # Errors
    /// [`Error::Config`] naming the field and its range when `v` is out of range.
    pub fn new(v: u8) -> Result<Self, Error> {
        if (Self::MIN..=Self::MAX).contains(&v) {
            Ok(Self(v))
        } else {
            Err(Error::Config(format!(
                "dpdmai num_queues {v} outside the restool create range {}..={}",
                Self::MIN,
                Self::MAX,
            )))
        }
    }

    /// The raw queue count, in `1..=16`.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// A dpdmai's create block: exactly two priorities and an explicit queue count
/// (DPDMAI-I5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DpdmaiCfg {
    /// The two queue priorities, in restool's `--priorities` order.
    pub priorities: [Priority; 2],
    /// The queue count, never left to the MC.
    pub num_queues: NumQueues,
}

/// What `dpdmai info` prints of the attributes (`restool/dpdmai_commands.c`:297-304 in
/// `print_dpdmai_attr_v10`; tier-c-families design D8). A line restool did not print reads
/// `None`, never zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpdmaiAttributes {
    /// `dpdmai id:`.
    pub id: Option<u32>,
    /// `number of priorities:`.
    pub num_priorities: Option<u8>,
    /// `number of queues:`.
    pub num_queues: Option<u8>,
    /// The raw `DPDMAI_OPT_*` mask of `dpdmai.options value is:`.
    pub options: Option<u32>,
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

    #[test]
    fn num_queues_refuses_zero_and_over_range() {
        for v in [0, 17, u8::MAX] {
            assert!(matches!(NumQueues::new(v), Err(Error::Config(_))), "{v}");
        }
        for v in 1..=16 {
            assert_eq!(NumQueues::new(v).map(NumQueues::get).ok(), Some(v));
        }
    }
}
