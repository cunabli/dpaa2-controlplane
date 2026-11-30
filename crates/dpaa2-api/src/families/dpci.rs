//! The dpci create surface — the Rust twin of `models/families/dpci.qnt`, filed under
//! `families/` so the path mirrors the model one-to-one (ADR-0018).
//!
//! The create is options-less: every flib discards the options word and nothing reads it
//! back, so the typed surface has no slot for it (DPCI-I2, `docs/baseline/dpci.md`). A pair
//! holds one priorities value for both ends, because the peer-count read-back cannot check
//! symmetry after the fact (V-DPCI-2 unknown 5; tier-c-families design D4).

use crate::core::error::Error;

/// `num_priorities` refined to restool's dpci create range `1..=2`
/// (`docs/baseline/dpci.md` "Attribute mutability": restool caps 1–2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Priorities(u8);

impl Priorities {
    /// The inclusive lower bound of restool's create range.
    pub const MIN: u8 = 1;
    /// The inclusive upper bound of restool's create range.
    pub const MAX: u8 = 2;

    /// Builds the refined value, refusing anything outside `1..=2`.
    ///
    /// # Errors
    /// [`Error::Config`] naming the field and its range when `v` is out of range.
    pub fn new(v: u8) -> Result<Self, Error> {
        if (Self::MIN..=Self::MAX).contains(&v) {
            Ok(Self(v))
        } else {
            Err(Error::Config(format!(
                "dpci num_priorities {v} outside the restool create range {}..={}",
                Self::MIN,
                Self::MAX,
            )))
        }
    }

    /// The raw priority count, in `1..=2`.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// A dpci pair whose two ends share one priorities value by construction, so an
/// asymmetric pair has no representation (V-DPCI-2 unknown 5). Its two create shapes come
/// from `DpciPair::shapes` in `contract::wire`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DpciPair(Priorities);

impl DpciPair {
    /// Builds the pair; both ends take `priorities`.
    #[must_use]
    pub const fn new(priorities: Priorities) -> Self {
        Self(priorities)
    }

    /// The priorities value both ends carry.
    #[must_use]
    pub const fn priorities(self) -> Priorities {
        self.0
    }
}

/// The attribute half of `dpci info` (`restool/dpci_commands.c`:330-334 in
/// `print_dpci_attr_v10`; tier-c-families design D8). A line restool did not print reads
/// `None`, never zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpciAttributes {
    /// `dpci id:`.
    pub id: Option<u32>,
    /// `num_priorities:`.
    pub num_priorities: Option<u8>,
}

/// The far end `dpci info` prints after `connected peer:` (`restool/dpci_commands.c`:335-342).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DpciPeer {
    /// `no peer`: the MC answers peer id -1.
    NoPeer,
    /// `dpci.N`, then `peer's num_of_priorities:`.
    Connected {
        /// The peer dpci's id.
        id: u32,
        /// The peer's priorities, `None` when the line is absent.
        num_priorities: Option<u8>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priorities_refuse_zero_and_over_range() {
        for v in [0, 3, u8::MAX] {
            assert!(matches!(Priorities::new(v), Err(Error::Config(_))), "{v}");
        }
        for v in 1..=2 {
            assert_eq!(Priorities::new(v).map(Priorities::get).ok(), Some(v));
        }
    }
}
