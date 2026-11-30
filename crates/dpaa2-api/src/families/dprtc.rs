//! The dprtc read surface — the Rust twin of `models/families/dprtc.qnt`, filed under
//! `families/` so the path mirrors the model one-to-one (ADR-0018).
//!
//! The create carries no configuration (DPRTC-I5), so the family's only vocabulary is what
//! `dprtc info` reads back (tier-c-families design D8).

/// What `dprtc info` prints of its one session's reads (`restool/dprtc_commands.c`:252-253
/// in `print_dprtc_attr_v10`): the API version and the id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DprtcAttributes {
    /// `dprtc id:`, `None` when the line is absent.
    pub id: Option<u32>,
    /// `dprtc version:` as `(major, minor)`, `None` when the line is absent.
    pub version: Option<(u16, u16)>,
}
