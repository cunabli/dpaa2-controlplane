//! Pure parsers for `restool` v2.4 output.
//!
//! Kept separate from the I/O so they can be exercised against recorded golden
//! fixtures (design D10; restool-baseline). Each function takes captured stdout and returns typed
//! data; none of them perform I/O.

use std::collections::BTreeMap;

use dpaa2_api::core::family::{ALL_FAMILIES, Family};
use dpaa2_api::core::inventory::{DpmacLinkType, EthInterface};
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, LinkType, MacAddr, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpci::{DpciAttributes, DpciPeer};
use dpaa2_api::families::dpdcei::{DpdceiAttributes, Engine};
use dpaa2_api::families::dpdmai::DpdmaiAttributes;
use dpaa2_api::families::dpmac::LinkType as ObservedLinkType;
use dpaa2_api::families::dpni::LinkState;
use dpaa2_api::families::dprc;
use dpaa2_api::families::dprtc::DprtcAttributes;

/// Strips `prefix` from `tok` and parses the remainder as the numeric index behind
/// an id type, e.g. `parse_indexed::<DpmacId>("dpmac.7", "dpmac.")`.
fn parse_indexed<T: From<u32>>(tok: &str, prefix: &str) -> Option<T> {
    tok.strip_prefix(prefix)?.parse::<u32>().ok().map(T::from)
}

/// Parses a bare object id such as `dpni.7` (the `--script` create output) into a
/// [`DpniId`]. Surrounding whitespace is ignored.
#[must_use]
pub fn parse_dpni_object_id(stdout: &str) -> Option<DpniId> {
    parse_indexed(stdout.trim(), "dpni.")
}

/// Parses the container id `restool dprc create` echoes, e.g. `dprc.3`, into a
/// [`DprcId`] (`docs/baseline/dprc.md` "create details": the create returns the child
/// id). Scans for the first `dprc.<n>` token so a portal-offset suffix on the same
/// line is ignored.
#[must_use]
pub fn parse_dprc_id(stdout: &str) -> Option<DprcId> {
    stdout
        .split_whitespace()
        .find_map(|tok| parse_indexed(tok.trim_end_matches([',', ':']), "dprc."))
}

/// Extracts the MC status byte from a failed `restool` invocation's output.
///
/// restool prints an MC firmware refusal as `MC error: <text> (status 0xN)`
/// (`restool/restool.c`:332-353, `ERROR_PRINTF` at `restool/common/utils.h`:50-57);
/// the shorthand `<text> (0xN)` of `docs/baseline/dprc.md` unknown-register #3 parses
/// too. Returns the parsed byte, or `None` when no such token is present — the signal
/// the shim reads as a client-side guard, which fires before any MC command and so
/// carries no MC status (`docs/baseline/dprc.md` DPRC-I3). A value past one byte is
/// restool's default arm printing a raw negative errno, not a status, so it is `None`
/// too. The adapter only extracts the raw byte; the core judges its meaning
/// (design D4; ADR-0003).
#[must_use]
pub fn parse_mc_status(output: &str) -> Option<u8> {
    let start = ["(status 0x", "(0x"]
        .iter()
        .find_map(|tag| output.find(tag).map(|at| at + tag.len()))?;
    let hex: String = output[start..]
        .chars()
        .take_while(char::is_ascii_hexdigit)
        .collect();
    u8::from_str_radix(&hex, 16).ok()
}

/// Parses the bare object reference produced by any `restool --script <type> create`
/// invocation, e.g. `dpcon.5`, `dpbp.0`, `dpio.3`. Returns the trimmed token when it
/// looks like a `dp<type>.<index>` reference.
#[must_use]
pub fn parse_object_ref(stdout: &str) -> Option<&str> {
    let tok = stdout.split_whitespace().next()?;
    let (kind, index) = tok.split_once('.')?;
    if kind.starts_with("dp") && !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit()) {
        Some(tok)
    } else {
        None
    }
}

/// Counts how many objects of `kind` (e.g. `"dpio"`) appear in `dprc show` output.
#[must_use]
pub fn count_objects(stdout: &str, kind: &str) -> usize {
    let prefix = format!("{kind}.");
    stdout
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter(|tok| tok.starts_with(&prefix))
        .count()
}

/// One data row of `restool dprc show <container>` (ADR-0010 Consequences: the
/// read-back parser must surface the label column). The family is recovered from the
/// name token, the number is its ordinal, and the label is empty when the row carried
/// none — the identity ADR-0010 §4 leans on to tell our objects from foreign ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DprcRow {
    /// The object family, recovered from the `family.N` name token.
    pub family: Family,
    /// The object ordinal `N`.
    pub num: u32,
    /// The label column, empty when the row set none.
    pub label: ConstructName,
    /// Whether the trailing state token was `plugged` (vs. `unplugged`).
    pub plugged: bool,
}

/// Parses `restool dprc show <container>` into its data rows, surfacing the label
/// column (ADR-0010 Consequences).
///
/// A data row is whitespace-tokenised as `[name, state]` (empty label) or
/// `[name, label, state]` (label set); the trailing token is exactly `plugged` or
/// `unplugged`, so the header (`… plugged-state`) and the `dprc.N contains M
/// objects:` line — whose last tokens are neither — are skipped without a special
/// case. A name token whose family is not in [`ALL_FAMILIES`] is skipped, never an
/// error: another firmware may list families outside this enum.
#[must_use]
pub fn parse_dprc_rows(stdout: &str) -> Vec<DprcRow> {
    let mut rows = Vec::new();
    for line in stdout.lines() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        let Some(&state) = toks.last() else { continue };
        if state != "plugged" && state != "unplugged" {
            continue;
        }
        let Some((family, num)) = parse_family_num(toks[0]) else {
            continue;
        };
        // Label sits between the name and the state; a two-token row has none.
        let label = if toks.len() >= 3 {
            ConstructName::from(toks[1])
        } else {
            ConstructName::empty()
        };
        rows.push(DprcRow {
            family,
            num,
            label,
            plugged: state == "plugged",
        });
    }
    rows
}

/// One child-DPRC option bit: its `DPRC_CFG_OPT_*` spelling paired with the read and
/// set of the [`dprc::Options`] field it maps. Single-sourced here so the write side
/// (`render_options` in [`RestoolMc`](crate::RestoolMc)) and the read side
/// ([`parse_dprc_info`]) can never spell the four bits differently (review M11; PASS3-F9).
pub(crate) struct OptionBit {
    /// The token restool prints and accepts for this bit.
    pub token: &'static str,
    /// The raw `DPRC_CFG_OPT_*` bit (`restool/mc_v10/fsl_dprc.h`:82-104), for the portal's
    /// `GET_ATTR` decode.
    pub bit: u32,
    /// Reads the bit from an [`dprc::Options`] value (drives render).
    pub get: fn(dprc::Options) -> bool,
    /// Sets the bit on an [`dprc::Options`] value (drives decode).
    pub set: fn(&mut dprc::Options),
}

/// The four refusal-gating option bits [`dprc::Options`] carries, in render order.
pub(crate) const OPTION_BITS: &[OptionBit] = &[
    OptionBit {
        token: "DPRC_CFG_OPT_SPAWN_ALLOWED",
        bit: 0x1,
        get: |o| o.spawn,
        set: |o| o.spawn = true,
    },
    OptionBit {
        token: "DPRC_CFG_OPT_ALLOC_ALLOWED",
        bit: 0x2,
        get: |o| o.alloc,
        set: |o| o.alloc = true,
    },
    OptionBit {
        token: "DPRC_CFG_OPT_OBJ_CREATE_ALLOWED",
        bit: 0x4,
        get: |o| o.obj_create,
        set: |o| o.obj_create = true,
    },
    OptionBit {
        token: "DPRC_CFG_OPT_TOPOLOGY_CHANGES_ALLOWED",
        bit: 0x8,
        get: |o| o.topology_changes,
        set: |o| o.topology_changes = true,
    },
];

/// Parses `restool dprc info dprc.N` into the lifecycle option mask (DPRC-I4;
/// `docs/baseline/dprc.md` "create details"). restool prints a `dprc options: 0x…`
/// line then one tab-indented `DPRC_CFG_OPT_*` token per set bit; this reads those
/// decoded tokens into the four permission bits [`dprc::Options`] carries (its doc;
/// the write-side inverse is `render_options` in [`RestoolMc`](crate::RestoolMc)).
/// The `IRQ_CFG`/`AIOP`/`PL` tokens fall outside that mask and are ignored. Returns `None`
/// when no `dprc options:` line is present — a malformed or refused read the caller
/// reports, never reads as the default.
#[must_use]
pub fn parse_dprc_info(stdout: &str) -> Option<dprc::Options> {
    if !stdout
        .lines()
        .any(|l| l.trim_start().starts_with("dprc options:"))
    {
        return None;
    }
    let mut options = dprc::Options {
        spawn: false,
        alloc: false,
        obj_create: false,
        topology_changes: false,
    };
    for line in stdout.lines() {
        let tok = line.trim();
        if let Some(bit) = OPTION_BITS.iter().find(|b| b.token == tok) {
            (bit.set)(&mut options);
        }
    }
    Some(options)
}

/// Recovers `(family, ordinal)` from a `family.N` name token by scanning
/// [`ALL_FAMILIES`] (ADR-0010: the name is a projection of the key). Returns `None`
/// when the prefix names no known family or the ordinal is not a number.
fn parse_family_num(tok: &str) -> Option<(Family, u32)> {
    let (kind, index) = tok.split_once('.')?;
    let num = index.parse::<u32>().ok()?;
    let family = ALL_FAMILIES.iter().copied().find(|f| f.as_str() == kind)?;
    Some((family, num))
}

/// Parses the `endpoint:` line of `restool dpni info dpni.N` into the peer object it
/// names, or `None` when the dpni is disconnected (`No object associated`). Unlike
/// [`parse_dpni_info`], which keeps only a `dpmac.` peer, this recovers ANY family peer
/// as an [`ObjectRef`], so the cross-container dpni↔dpni case reads back — the
/// idempotence read the child-port converge issues (`docs/baseline/dpni.md` DPNI-I9).
#[must_use]
pub fn parse_dpni_endpoint(stdout: &str) -> Option<ObjectRef> {
    for line in stdout.lines() {
        if let Some(rest) = line.trim().strip_prefix("endpoint:") {
            let obj = rest.split(',').next().unwrap_or("").trim();
            let (family, num) = parse_family_num(obj)?;
            return Some(ObjectRef::new(family, num));
        }
    }
    None
}

/// Parses the `link status: <n> - <word>` line of `restool dpni info dpni.N` into the typed
/// [`LinkState`] it carries (`DPNI_GET_LINK_STATE`; `docs/baseline/mc-ioctl-policy.md` row 30).
/// The vocabulary is `up`/`down` (format precedent `docs/baseline/dpci.md` `link status: 0 -
/// down`); a token outside it, or a missing line, is `None` — the shim raises
/// [`Error::Parse`](dpaa2_api::core::error::Error::Parse), never defaulting (the house
/// vocabulary-checked idiom). This keys on the `link status:` line, NOT the `endpoint:` line's
/// `link is up` suffix, which is DPRC connection state, not link state (`docs/baseline/dpmac.md`
/// "the observation surface is weaker than the state").
#[must_use]
pub fn parse_dpni_link_state(stdout: &str) -> Option<LinkState> {
    for line in stdout.lines() {
        if let Some(rest) = line.trim().strip_prefix("link status:") {
            return match rest.rsplit('-').next().unwrap_or("").trim() {
                "up" => Some(LinkState::Up),
                "down" => Some(LinkState::Down),
                _ => None,
            };
        }
    }
    None
}

/// Parses `restool dprc show <container>` and returns the DPNI and DPMAC ids it
/// lists. Derived from [`parse_dprc_rows`] so both views agree on what a data row is.
#[must_use]
pub fn parse_dprc_show(stdout: &str) -> (Vec<DpniId>, Vec<DpmacId>) {
    let mut dpnis = Vec::new();
    let mut dpmacs = Vec::new();
    for row in parse_dprc_rows(stdout) {
        match row.family {
            Family::Dpni => dpnis.push(DpniId::from(row.num)),
            Family::Dpmac => dpmacs.push(DpmacId::from(row.num)),
            _ => {}
        }
    }
    (dpnis, dpmacs)
}

/// What `restool dpni info dpni.N` tells us about a DPNI.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawDpniInfo {
    /// The DPMAC this DPNI is connected to, from the `endpoint:` line.
    pub endpoint: Option<DpmacId>,
    /// The DPNI primary MAC, from the `mac address:` line.
    pub mac: Option<MacAddr>,
    /// The `dpni_attr` read-back block, when `dpni info` printed one (`None` when the
    /// object was not opened or the block was absent — the honest gap,
    /// dpni-typestate task 4.1).
    pub attr: Option<RawDpniAttr>,
}

/// The `dpni_attr` read-back block `restool dpni info` prints, transcribed from
/// `dpni_commands.c` `print_dpni_attr` (lines ~644-662). The `options` field is the
/// authoritative mask from `dpni_attr.options value is: 0x…`; the decoded option-name
/// lines that follow are ignored. Every count is optional so a missing or malformed
/// line leaves an honest gap. There is **no** `dist_key_size` line and none is ever
/// synthesized: that create-time value has no read-back (dpni-typestate design D4;
/// `docs/baseline/dpni.md` "Attribute read-back asymmetry", DPNI-I12).
///
/// The read-back spellings differ from the create flags on purpose: `mac_entries` /
/// `vlan_entries` here vs. `--mac-filter-entries` / `--vlan-filter-entries` on create,
/// and the single create `--num-tcs` splits into read-back `num_rx_tcs` / `num_tx_tcs`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawDpniAttr {
    /// The authoritative options mask (`dpni_attr.options value is: 0x…`).
    pub options: u32,
    /// `num_queues`.
    pub num_queues: Option<u16>,
    /// `num_cgs`.
    pub num_cgs: Option<u16>,
    /// `num_rx_tcs` — the never-settable read-back half (`docs/baseline/dpni.md`
    /// "Never settable"); informational only, never mapped to the domain observation.
    pub num_rx_tcs: Option<u16>,
    /// `num_tx_tcs` — the cfg-settable TC half; maps to the domain `num_tcs`.
    pub num_tx_tcs: Option<u16>,
    /// `mac_entries` (create flag `--mac-filter-entries`).
    pub mac_entries: Option<u16>,
    /// `vlan_entries` (create flag `--vlan-filter-entries`).
    pub vlan_entries: Option<u16>,
    /// `qos_entries`.
    pub qos_entries: Option<u16>,
    /// `fs_entries`.
    pub fs_entries: Option<u16>,
    /// `qos_key_size` — added read-back; informational only, never in the domain
    /// observation.
    pub qos_key_size: Option<u16>,
    /// `fs_key_size` — added read-back; informational only, never in the domain
    /// observation.
    pub fs_key_size: Option<u16>,
    /// `num_channels` — maps to the domain `num_ceetm_ch`.
    pub num_channels: Option<u16>,
    /// `num_opr`.
    pub num_opr: Option<u16>,
    /// `wriop_version` (0xC00 = WRIOP 3.0.0 = LX2160, `docs/baseline/dpni.md`
    /// "Attribute read-back asymmetry"); informational only, kept off the domain
    /// observation and out of drift — the mc-portal-backend num_queues-ceiling
    /// question anchors on it (#10).
    pub wriop_version: Option<u16>,
}

impl RawDpniAttr {
    /// Absorbs one `family_field: N` count line of the attr block, ignoring any line
    /// that names no attr field (so the statistics pages that follow are dropped).
    fn absorb(&mut self, line: &str) {
        let val = |s: &str| s.trim().parse::<u16>().ok();
        if let Some(r) = line.strip_prefix("num_queues:") {
            self.num_queues = val(r);
        } else if let Some(r) = line.strip_prefix("num_cgs:") {
            self.num_cgs = val(r);
        } else if let Some(r) = line.strip_prefix("num_rx_tcs:") {
            self.num_rx_tcs = val(r);
        } else if let Some(r) = line.strip_prefix("num_tx_tcs:") {
            self.num_tx_tcs = val(r);
        } else if let Some(r) = line.strip_prefix("mac_entries:") {
            self.mac_entries = val(r);
        } else if let Some(r) = line.strip_prefix("vlan_entries:") {
            self.vlan_entries = val(r);
        } else if let Some(r) = line.strip_prefix("qos_entries:") {
            self.qos_entries = val(r);
        } else if let Some(r) = line.strip_prefix("fs_entries:") {
            self.fs_entries = val(r);
        } else if let Some(r) = line.strip_prefix("qos_key_size:") {
            self.qos_key_size = val(r);
        } else if let Some(r) = line.strip_prefix("fs_key_size:") {
            self.fs_key_size = val(r);
        } else if let Some(r) = line.strip_prefix("num_channels:") {
            self.num_channels = val(r);
        } else if let Some(r) = line.strip_prefix("num_opr:") {
            self.num_opr = val(r);
        } else if let Some(r) = line.strip_prefix("wriop_version:") {
            let t = r.trim();
            self.wriop_version = t
                .strip_prefix("0x")
                .and_then(|h| u16::from_str_radix(h, 16).ok())
                .or_else(|| t.parse().ok());
        }
    }
}

/// Parses `restool dpni info dpni.N`.
///
/// The endpoint line looks like `endpoint: dpmac.7, link is up`; only the object
/// reference before the comma is significant (design recipe). The `dpni_attr` block
/// (when present) opens on the `dpni_attr.options value is:` line and its count lines
/// follow in print order (dpni-typestate task 4.1); a `dpni info` that never opened the
/// object prints no block, so [`RawDpniInfo::attr`] stays `None`.
#[must_use]
pub fn parse_dpni_info(stdout: &str) -> RawDpniInfo {
    let mut info = RawDpniInfo::default();
    for line in stdout.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("endpoint:") {
            let obj = rest.split(',').next().unwrap_or("").trim();
            info.endpoint = parse_indexed(obj, "dpmac.");
        } else if let Some(rest) = line.strip_prefix("mac address:") {
            info.mac = rest.trim().parse::<MacAddr>().ok();
        } else if let Some(rest) = line.strip_prefix("dpni_attr.options value is:") {
            // The authoritative mask opens the block; the decoded name lines after are ignored.
            let hex = rest.trim().trim_start_matches("0x");
            if let Ok(options) = u32::from_str_radix(hex, 16) {
                info.attr.get_or_insert_with(RawDpniAttr::default).options = options;
            }
        } else if let Some(attr) = info.attr.as_mut() {
            attr.absorb(line);
        }
    }
    info
}

/// What `restool dpseci info dpseci.N` prints, transcribed from `dpseci_commands.c`
/// `print_dpseci_attr` (lines ~222-253): id, plugged state, the tx/rx queue counts, and
/// the per-queue tx priorities recovered one `get_tx_queue` at a time.
///
/// There is **no** options field, by law: restool fetches the options mask and discards it
/// at print, so `info` cannot witness `HAS_CG`/`HAS_OPR` (DPSECI-I3 as adapter law,
/// dpseci-typestate design D5; `docs/baseline/dpseci.md` "Silent-failure notes"). The
/// options convergence observable rides the raw `GET_ATTR` read
/// ([`RestoolMc::read_dpseci_attributes`](crate::RestoolMc)), never this parse type — the
/// wrong observable is made to not even typecheck here. Every field is optional so a
/// missing or malformed line leaves an honest gap the caller judges.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawDpseciInfo {
    /// The dpseci object id, from `dpseci id:`.
    pub id: Option<u32>,
    /// Whether the trailing `plugged state:` token was `plugged` (vs. `unplugged`).
    pub plugged: Option<bool>,
    /// `number of transmit queues:` — one `--num-queues` drives both tx and rx on create,
    /// but the attr block reports them separately.
    pub num_tx_queues: Option<u8>,
    /// `number of receive queues:`.
    pub num_rx_queues: Option<u8>,
    /// The per-queue tx priorities from the `tx priorities:` CSV line, recovered
    /// queue-by-queue via `get_tx_queue` (the attr block carries no priorities array,
    /// `docs/baseline/dpseci.md` "Attribute mutability"). Empty when the line was absent.
    pub tx_priorities: Vec<u8>,
}

/// Parses `restool dpseci info dpseci.N` (`dpseci_commands.c` `print_dpseci_attr`).
///
/// The options mask is deliberately not recovered — restool never prints it (DPSECI-I3,
/// dpseci-typestate design D5); [`RawDpseciInfo`] carries no field for it, so a caller
/// cannot accidentally read `info` as the options observable.
#[must_use]
pub fn parse_dpseci_info(stdout: &str) -> RawDpseciInfo {
    let mut info = RawDpseciInfo::default();
    for line in stdout.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("dpseci id:") {
            info.id = rest.trim().parse::<u32>().ok();
        } else if let Some(rest) = line.strip_prefix("plugged state:") {
            info.plugged = Some(rest.trim() == "plugged");
        } else if let Some(rest) = line.strip_prefix("number of transmit queues:") {
            info.num_tx_queues = rest.trim().parse::<u8>().ok();
        } else if let Some(rest) = line.strip_prefix("number of receive queues:") {
            info.num_rx_queues = rest.trim().parse::<u8>().ok();
        } else if let Some(rest) = line.strip_prefix("tx priorities:") {
            info.tx_priorities = rest
                .trim()
                .split(',')
                .filter_map(|p| p.trim().parse::<u8>().ok())
                .collect();
        }
    }
    info
}

/// What `restool dpsw info dpsw.N` prints, kept raw (dpsw-typestate task 4.1; bead
/// dpaa2-controlplane-dbf.12). This 4.1 carrier drives the info verb and holds the spawn's
/// output verbatim; the typed assembly — decoded attributes, options, and the per-interface
/// block (endpoint, link, taildrop, max frame length, counters) — is dpsw-typestate task 4.2
/// (`crates/dpaa2-api/src/contract/mc.rs` `DpswDetail`), which consumes [`lines`](Self::lines).
/// Kept raw on purpose: truncation honesty (a mid-counter-list cut never reading as zeros,
/// DPSW-I7) is 4.2's law, not this carrier's.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawDpswInfo {
    /// The dpsw object id, from the `dpsw id:` line (`dpsw_commands.c:595`).
    pub id: Option<u32>,
    /// The spawn's output lines, verbatim and in order — the per-interface block carries
    /// meaningful indentation, so they are not trimmed here (the 4.2 parse reads them).
    pub lines: Vec<String>,
}

/// Parses `restool dpsw info dpsw.N` into the raw carrier (dpsw-typestate task 4.1). Only the
/// `dpsw id:` line is typed here; every line is kept verbatim for the dpsw-typestate task 4.2
/// typed parse.
#[must_use]
pub fn parse_dpsw_info(stdout: &str) -> RawDpswInfo {
    let mut info = RawDpswInfo::default();
    for line in stdout.lines() {
        if let Some(rest) = line.trim().strip_prefix("dpsw id:") {
            info.id = rest.trim().parse::<u32>().ok();
        }
        info.lines.push(line.to_owned());
    }
    info
}

/// What `restool dpdmux info dpdmux.N` prints, kept raw (dpdmux-typestate task 5.1; bead
/// dpaa2-controlplane-17y.13), the [`RawDpswInfo`] sibling. The typed assembly — decoded
/// options, method, the per-interface endpoint block, and the version-gated fields as honest
/// unknowns — is dpdmux-typestate task 5.2, which consumes [`lines`](Self::lines).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawDpdmuxInfo {
    /// The dpdmux object id, from the `dpdmux id:` line
    /// (`restool/dpdmux_commands.c:557`).
    pub id: Option<u32>,
    /// The spawn's output lines, verbatim and in order, untrimmed for the 5.2 parse.
    pub lines: Vec<String>,
}

/// Parses `restool dpdmux info dpdmux.N` into the raw carrier (dpdmux-typestate task 5.1).
/// Only the `dpdmux id:` line is typed here; every line is kept verbatim for the
/// dpdmux-typestate task 5.2 typed parse.
#[must_use]
pub fn parse_dpdmux_info(stdout: &str) -> RawDpdmuxInfo {
    let mut info = RawDpdmuxInfo::default();
    for line in stdout.lines() {
        if let Some(rest) = line.trim().strip_prefix("dpdmux id:") {
            info.id = rest.trim().parse::<u32>().ok();
        }
        info.lines.push(line.to_owned());
    }
    info
}

/// What `restool dpci info dpci.N` prints, split into the three parts the dpci probes
/// project (tier-c-families design D8; `restool/dpci_commands.c`:329-346
/// `print_dpci_attr_v10`). A line restool did not print stays `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawDpciInfo {
    /// `dpci id:` and `num_priorities:`.
    pub attributes: DpciAttributes,
    /// `connected peer:` and `peer's num_of_priorities:`.
    pub peer: Option<DpciPeer>,
    /// `link status: N - ...`: 0 down, 1 up, anything else unreadable.
    pub up: Option<bool>,
}

/// Parses `restool dpci info dpci.N` into [`RawDpciInfo`].
#[must_use]
pub fn parse_dpci_info(stdout: &str) -> RawDpciInfo {
    let mut info = RawDpciInfo {
        attributes: DpciAttributes {
            id: None,
            num_priorities: None,
        },
        peer: None,
        up: None,
    };
    for line in stdout.lines().map(str::trim) {
        if let Some(r) = line.strip_prefix("dpci id:") {
            info.attributes.id = r.trim().parse().ok();
        } else if let Some(r) = line.strip_prefix("num_priorities:") {
            info.attributes.num_priorities = r.trim().parse().ok();
        } else if let Some(r) = line.strip_prefix("connected peer:") {
            info.peer = match r.trim() {
                "no peer" => Some(DpciPeer::NoPeer),
                tok => parse_indexed::<u32>(tok, "dpci.").map(|id| DpciPeer::Connected {
                    id,
                    num_priorities: None,
                }),
            };
        } else if let Some(r) = line.strip_prefix("peer's num_of_priorities:") {
            if let Some(DpciPeer::Connected { num_priorities, .. }) = &mut info.peer {
                *num_priorities = r.trim().parse().ok();
            }
        } else if let Some(r) = line.strip_prefix("link status:") {
            info.up = match r.split('-').next().map(str::trim) {
                Some("0") => Some(false),
                Some("1") => Some(true),
                _ => None,
            };
        }
    }
    info
}

/// Parses `restool dpdcei info dpdcei.N` (`restool/dpdcei_commands.c`:287-291
/// `print_dpdcei_attr_v10`). An engine token restool does not print reads `None`.
#[must_use]
pub fn parse_dpdcei_info(stdout: &str) -> DpdceiAttributes {
    let mut attributes = DpdceiAttributes {
        id: None,
        engine: None,
    };
    for line in stdout.lines().map(str::trim) {
        if let Some(r) = line.strip_prefix("dpdcei id:") {
            attributes.id = r.trim().parse().ok();
        } else if let Some(r) = line.strip_prefix("DPDCEI engine:") {
            attributes.engine = match r.trim() {
                "DPDCEI_ENGINE_COMPRESSION" => Some(Engine::Compression),
                "DPDCEI_ENGINE_DECOMPRESSION" => Some(Engine::Decompression),
                _ => None,
            };
        }
    }
    attributes
}

/// Parses `restool dpdmai info dpdmai.N` (`restool/dpdmai_commands.c`:296-304
/// `print_dpdmai_attr_v10`). `%#llx` prints a zero mask as a bare `0`, so both forms parse.
#[must_use]
pub fn parse_dpdmai_info(stdout: &str) -> DpdmaiAttributes {
    let mut attributes = DpdmaiAttributes {
        id: None,
        num_priorities: None,
        num_queues: None,
        options: None,
    };
    for line in stdout.lines().map(str::trim) {
        if let Some(r) = line.strip_prefix("dpdmai id:") {
            attributes.id = r.trim().parse().ok();
        } else if let Some(r) = line.strip_prefix("number of priorities:") {
            attributes.num_priorities = r.trim().parse().ok();
        } else if let Some(r) = line.strip_prefix("number of queues:") {
            attributes.num_queues = r.trim().parse().ok();
        } else if let Some(r) = line.strip_prefix("dpdmai.options value is:") {
            let tok = r.trim();
            attributes.options = tok
                .strip_prefix("0x")
                .map_or_else(|| tok.parse().ok(), |h| u32::from_str_radix(h, 16).ok());
        }
    }
    attributes
}

/// Parses `restool dprtc info dprtc.N` (`restool/dprtc_commands.c`:252-253
/// `print_dprtc_attr_v10`).
#[must_use]
pub fn parse_dprtc_info(stdout: &str) -> DprtcAttributes {
    DprtcAttributes {
        id: stdout
            .lines()
            .find_map(|line| line.trim().strip_prefix("dprtc id:"))
            .and_then(|r| r.trim().parse().ok()),
        version: stdout
            .lines()
            .find_map(|line| line.trim().strip_prefix("dprtc version:"))
            .and_then(|r| r.trim().split_once('.'))
            .and_then(|(major, minor)| Some((major.parse().ok()?, minor.parse().ok()?))),
    }
}

/// What `restool dpmac info dpmac.N` tells us about a DPMAC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawDpmacInfo {
    /// PHY vs. fixed link (design E1). Defaults to PHY when the field is absent.
    pub link_type: LinkType,
    /// The DPMAC burned-in MAC, if reported.
    pub mac: Option<MacAddr>,
}

impl Default for RawDpmacInfo {
    fn default() -> Self {
        Self {
            link_type: LinkType::Phy,
            mac: None,
        }
    }
}

/// The immutable dpmac attributes the inventory offer needs (task 3.5, design D2 (ADR-0002);
/// DPMAC-I3: attributes are read once by `dpmac info`, never written). Every field
/// is optional so an unparsable line leaves an honest gap rather than a guess — the
/// assembling caller decides whether a missing field is fatal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawDpmacOffer {
    /// The maximum supported rate in Mbps, from the `maximum supported rate N Mbps`
    /// line (which restool prints with the number embedded and no colon).
    pub max_rate: Option<i64>,
    /// The media type, from `DPMAC ethernet interface: DPMAC_ETH_IF_*`.
    pub eth_if: Option<EthInterface>,
    /// The link type, from `DPMAC link type: DPMAC_LINK_TYPE_*`.
    pub link_type: Option<DpmacLinkType>,
    /// The DPNI this dpmac anchors, from the lowercase `endpoint:` line. Only a
    /// `dpni.` peer parses; `No object associated` or a future dpdmux/dpsw peer
    /// leaves `None`. Feeds the ADR-0001 §4 foreign-ownership check in
    /// [`RestoolMc`](crate::RestoolMc)'s `read_inventory`.
    pub endpoint: Option<DpniId>,
}

/// One `DPMAC_LINK_TYPE_*` token and the typed link value each `dpmac info` reader
/// projects from it. restool spells the same four tokens for the inventory offer, the
/// topology read, and the observation; this is the one place they are spelled, so the
/// three readers cannot drift (review MERGED-6a; the [`OPTION_BITS`] single-source
/// precedent). The spellings mirror `models/board/baselines/reference.json` (DPMAC-I3:
/// the baseline is the spelling oracle).
pub(crate) struct DpmacLinkTypeToken {
    /// The token restool prints for this link type.
    pub token: &'static str,
    /// The inventory offer's media-complete view ([`parse_dpmac_offer`]).
    pub offer: DpmacLinkType,
    /// The topology read's PHY/FIXED view ([`parse_dpmac_info`]); `NONE`/`BACKPLANE`
    /// read PHY, matching the pre-fold default.
    pub topo: LinkType,
    /// The dpmac observation's typed view (`RestoolMc::observe_dpmac`); `NONE` has no
    /// typed home and reads `None` — a parse failure, never an invented variant.
    pub observed: Option<ObservedLinkType>,
}

/// The four `DPMAC_LINK_TYPE_*` tokens the corpus carries, with each reader's projection.
pub(crate) const DPMAC_LINK_TYPES: &[DpmacLinkTypeToken] = &[
    DpmacLinkTypeToken {
        token: "DPMAC_LINK_TYPE_NONE",
        offer: DpmacLinkType::None,
        topo: LinkType::Phy,
        observed: None,
    },
    DpmacLinkTypeToken {
        token: "DPMAC_LINK_TYPE_FIXED",
        offer: DpmacLinkType::Fixed,
        topo: LinkType::Fixed,
        observed: Some(ObservedLinkType::Fixed),
    },
    DpmacLinkTypeToken {
        token: "DPMAC_LINK_TYPE_PHY",
        offer: DpmacLinkType::Phy,
        topo: LinkType::Phy,
        observed: Some(ObservedLinkType::PhyManaged),
    },
    DpmacLinkTypeToken {
        token: "DPMAC_LINK_TYPE_BACKPLANE",
        offer: DpmacLinkType::Backplane,
        topo: LinkType::Phy,
        observed: Some(ObservedLinkType::Backplane),
    },
];

/// Looks up the [`DpmacLinkTypeToken`] for a raw `DPMAC_LINK_TYPE_*` token, or `None`
/// for a token outside the corpus.
#[must_use]
pub(crate) fn dpmac_link_type(token: &str) -> Option<&'static DpmacLinkTypeToken> {
    DPMAC_LINK_TYPES.iter().find(|e| e.token == token)
}

/// Maps a raw `DPMAC_ETH_IF_*` token to the inventory offer's [`EthInterface`], or `None`
/// for a media type this board never showed (dpmac-typestate design D4; ADR-0018). The
/// observation's `EthIf` view keeps its own USXGMII-vs-other split in the shim: it shares
/// no token spelling with these three, so there is nothing to single-source.
fn eth_interface(token: &str) -> Option<EthInterface> {
    match token {
        "DPMAC_ETH_IF_XFI" => Some(EthInterface::Xfi),
        "DPMAC_ETH_IF_CAUI" => Some(EthInterface::Caui),
        "DPMAC_ETH_IF_RGMII" => Some(EthInterface::Rgmii),
        _ => None,
    }
}

/// Projects the inventory offer from the raw observation (task 3.5, design D2; ADR-0002).
///
/// DPMAC-I3 attributes read once by `dpmac info`; unknown enum values parse to `None`
/// rather than a wrong variant. The `endpoint:` peer keeps only a `dpni.` reference;
/// `No object associated` (and any future dpdmux/dpsw peer) leaves `None`.
#[must_use]
pub fn parse_dpmac_offer(stdout: &str) -> RawDpmacOffer {
    let obs = parse_dpmac_observation(stdout);
    RawDpmacOffer {
        max_rate: obs.max_rate,
        eth_if: obs.eth_if.as_deref().and_then(eth_interface),
        link_type: obs
            .link_type
            .as_deref()
            .and_then(dpmac_link_type)
            .map(|e| e.offer),
        endpoint: obs
            .endpoint
            .as_deref()
            .and_then(|o| parse_indexed(o, "dpni.")),
    }
}

/// The raw `restool dpmac info dpmac.N` observation surface — tokens and rendered counter
/// rows, left untyped so the adapter owns the token→vocabulary mapping (dpmac-typestate
/// design D4; ADR-0018: policy stays in the southbound). Every attribute is optional so a
/// missing line is an honest gap the assembling caller judges, never a guess.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawDpmacObservation {
    /// The raw `DPMAC ethernet interface:` token (e.g. `DPMAC_ETH_IF_XFI`).
    pub eth_if: Option<String>,
    /// The raw `DPMAC link type:` token (e.g. `DPMAC_LINK_TYPE_PHY`).
    pub link_type: Option<String>,
    /// The burned-in MAC from `MAC address:`.
    pub mac: Option<MacAddr>,
    /// The rate in Mbps from `maximum supported rate N Mbps` (no colon in that line).
    pub max_rate: Option<i64>,
    /// The raw peer object reference before the comma on the lowercase `endpoint:` line
    /// (e.g. `dpni.0`), or `None` when the dpmac names no peer. Left untyped so the offer
    /// projection owns the `dpni.`-only filter.
    pub endpoint: Option<String>,
    /// The rendered counter rows in print order — the restool name and its u64 value
    /// (`dpmac_commands.c` `print_dpmac_counters`: a `Counters:` header then `<name>: <u64>`).
    pub counters: Vec<(String, u64)>,
}

/// Parses `restool dpmac info dpmac.N` into the raw observation surface (dpmac-typestate
/// spec "The restool shim reads the dpmac observation surface").
///
/// The attribute lines are read by prefix up to the `Counters:` header; the counter block
/// is then every following `<name>: <u64>` row until the first line that is not one. The
/// `--verbose` run prints an interrupt/region trailer AFTER the counters (board capture
/// 2026-10-02, dpmac-typestate task 5.3); those `number of …` / `interrupt…` lines end the
/// block, so a trailer is never misread as a deviating counter row (DPMAC-I7).
#[must_use]
pub fn parse_dpmac_observation(stdout: &str) -> RawDpmacObservation {
    let mut obs = RawDpmacObservation::default();
    let mut lines = stdout.lines();
    for raw in lines.by_ref() {
        let line = raw.trim();
        if line == "Counters:" {
            break;
        }
        if let Some(rest) = line.strip_prefix("DPMAC ethernet interface:") {
            obs.eth_if = Some(rest.trim().to_owned());
        } else if let Some(rest) = line.strip_prefix("DPMAC link type:") {
            obs.link_type = Some(rest.trim().to_owned());
        } else if let Some(rest) = line.strip_prefix("MAC address:") {
            obs.mac = rest.trim().parse::<MacAddr>().ok();
        } else if let Some(rest) = line.strip_prefix("maximum supported rate") {
            obs.max_rate = rest.split_whitespace().find_map(|t| t.parse::<i64>().ok());
        } else if let Some(rest) = line.strip_prefix("endpoint:") {
            // Lowercase where the dpmac's other fields capitalize — the baseline is the
            // spelling oracle, do not "align" it (`endpoint state:` is not this line).
            obs.endpoint = Some(rest.split(',').next().unwrap_or("").trim().to_owned());
        }
    }
    for raw in lines {
        let line = raw.trim();
        // The verbose trailer section ends the counter block (board capture 2026-10-02).
        if line.starts_with("number of") || line.starts_with("interrupt") {
            break;
        }
        match line
            .rsplit_once(':')
            .map(|(n, v)| (n.trim(), v.trim().parse::<u64>()))
        {
            Some((name, Ok(value))) => obs.counters.push((name.to_owned(), value)),
            _ => break,
        }
    }
    obs
}

/// Parses `restool dprc show <container> --resources` into a pool-name → count map
/// (task 3.5, ADR-0011; anchor `dprc.md` mc.global section: the listing carries the
/// MC-level pools `bp 63, mcp 203, swp 49, …`).
///
/// The column shape is pinned by the committed fixture
/// `tests/fixtures/mc_global_resources.txt` (V-ROLLBACK-1 rev 1 board capture, 2026-10;
/// one `name: count` per line, colon separator, dotted pool names). The parser reads the
/// last integer token on each line keyed by the first token, still tolerating the space
/// form `bp 63` alongside the board-true `bp: 63`.
#[must_use]
pub fn parse_resources(stdout: &str) -> BTreeMap<String, i64> {
    let mut pools = BTreeMap::new();
    for line in stdout.lines() {
        let mut toks = line.split_whitespace();
        let Some(name) = toks.next() else { continue };
        let name = name.trim_end_matches(':');
        if let Some(count) = line
            .split_whitespace()
            .rev()
            .find_map(|t| t.parse::<i64>().ok())
        {
            pools.insert(name.to_owned(), count);
        }
    }
    pools
}

/// Projects the topology read from the raw observation.
///
/// Only the PHY/FIXED distinction and the MAC matter here (DPMAC-I3; the baseline is the
/// spelling oracle, so the lowercase forms never appear). A link type outside the corpus,
/// or an absent line, reads PHY — the pre-fold default.
#[must_use]
pub fn parse_dpmac_info(stdout: &str) -> RawDpmacInfo {
    let obs = parse_dpmac_observation(stdout);
    RawDpmacInfo {
        link_type: obs
            .link_type
            .as_deref()
            .and_then(dpmac_link_type)
            .map_or(LinkType::Phy, |e| e.topo),
        mac: obs.mac,
    }
}

/// Builds a `restool dprc info dprc.N` body — the mask line then one tab-indented
/// token per set bit — the single fixture builder the shim and parser transcript
/// tests share (review M11; PASS3-F11).
#[cfg(test)]
pub(crate) fn dprc_info(tokens: &[&str]) -> String {
    let mut s = "container id: 2\nicid: 27\nportal id: 3\ndprc options: 0x603\n".to_owned();
    for t in tokens {
        s.push('\t');
        s.push_str(t);
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    // Canned `dpmac info` text, field spellings from
    // models/board/baselines/reference.json (dpmac.10 entry).
    const DPMAC_INFO_XFI: &str = "\
dpmac version: 4.10
dpmac object id/portal id: 10
DPMAC ethernet interface: DPMAC_ETH_IF_XFI
DPMAC link type: DPMAC_LINK_TYPE_PHY
MAC address: 00:11:22:33:44:55
endpoint: No object associated
endpoint state: -1
maximum supported rate 10000 Mbps
plugged state: plugged
";

    #[test]
    fn dpmac_offer_parses_all_three_attributes() {
        let o = parse_dpmac_offer(DPMAC_INFO_XFI);
        assert_eq!(o.max_rate, Some(10_000));
        assert_eq!(o.eth_if, Some(EthInterface::Xfi));
        assert_eq!(o.link_type, Some(DpmacLinkType::Phy));
    }

    #[test]
    fn dpmac_offer_maps_rgmii_and_caui() {
        let rgmii = parse_dpmac_offer(
            "DPMAC ethernet interface: DPMAC_ETH_IF_RGMII\nmaximum supported rate 1000 Mbps\n",
        );
        assert_eq!(rgmii.eth_if, Some(EthInterface::Rgmii));
        assert_eq!(rgmii.max_rate, Some(1000));
        let caui = parse_dpmac_offer("DPMAC ethernet interface: DPMAC_ETH_IF_CAUI\n");
        assert_eq!(caui.eth_if, Some(EthInterface::Caui));
    }

    #[test]
    fn dpmac_offer_unknown_values_are_none_not_a_wrong_variant() {
        let o = parse_dpmac_offer(
            "DPMAC ethernet interface: DPMAC_ETH_IF_SGMII\nDPMAC link type: DPMAC_LINK_TYPE_MISC\n",
        );
        assert_eq!(o.eth_if, None);
        assert_eq!(o.link_type, None);
        assert_eq!(o.max_rate, None);
    }

    #[test]
    fn dpmac_info_reads_baseline_mac_and_link_type() {
        let i = parse_dpmac_info(DPMAC_INFO_XFI);
        assert_eq!(i.mac, "00:11:22:33:44:55".parse::<MacAddr>().ok());
        assert_eq!(i.link_type, LinkType::Phy);
    }

    #[test]
    fn dpmac_info_reads_fixed_link_type() {
        // The case the prefix bug hid: a FIXED link must not fall to the PHY default.
        let i = parse_dpmac_info("DPMAC link type: DPMAC_LINK_TYPE_FIXED\n");
        assert_eq!(i.link_type, LinkType::Fixed);
    }

    #[test]
    fn dpmac_info_ignores_lowercase_spellings() {
        // The old assumed spelling is not what restool prints; it must not match.
        let i =
            parse_dpmac_info("link type: DPMAC_LINK_TYPE_FIXED\nmac address: 00:11:22:33:44:55\n");
        assert_eq!(i.mac, None);
        assert_eq!(i.link_type, LinkType::Phy);
    }

    #[test]
    fn dpni_info_reads_lowercase_mac_and_endpoint() {
        // restool spells dpni info fields lowercase, the inverse of dpmac info:
        // reference.json dpni.0 (~line 1410) prints `mac address:` / `endpoint:`,
        // while dpmac blocks print `MAC address:`. Do not "align" dpni to dpmac.
        let i = parse_dpni_info("endpoint: dpmac.7, link is up\nmac address: 00:00:00:00:00:29\n");
        assert_eq!(i.endpoint, Some(DpmacId::from(7)));
        assert_eq!(i.mac, "00:00:00:00:00:29".parse::<MacAddr>().ok());
    }

    #[test]
    fn dpni_endpoint_reads_dpmac_dpni_and_disconnected_peers() {
        // The idempotence read recovers ANY family peer (DPNI-I9 cross-container case).
        let dpmac = parse_dpni_endpoint("endpoint: dpmac.7, link is up\n");
        assert_eq!(dpmac, Some(ObjectRef::new(Family::Dpmac, 7)));
        let dpni = parse_dpni_endpoint("endpoint: dpni.5, link is up\n");
        assert_eq!(dpni, Some(ObjectRef::new(Family::Dpni, 5)));
        assert_eq!(
            parse_dpni_endpoint("endpoint: No object associated\n"),
            None
        );
        assert_eq!(parse_dpni_endpoint("mac address: absent\n"), None);
    }

    #[test]
    fn dpni_link_state_reads_up_down_and_refuses_a_deviating_token() {
        // Vocabulary up/down; a deviating token or the endpoint `link is up` suffix is None.
        assert_eq!(
            parse_dpni_link_state("link status: 1 - up\n"),
            Some(LinkState::Up)
        );
        assert_eq!(
            parse_dpni_link_state("link status: 0 - down\n"),
            Some(LinkState::Down)
        );
        assert_eq!(parse_dpni_link_state("link status: 2 - flapping\n"), None);
        assert_eq!(
            parse_dpni_link_state("endpoint: dpmac.7, link is up\n"),
            None
        );
    }

    #[test]
    fn dpni_info_ignores_capitalized_mac_spelling() {
        // dpmac's capitalized `MAC address:` is not what dpni info prints; it must
        // not match, or a real board's dpni mac would read absent.
        let i = parse_dpni_info("MAC address: 00:00:00:00:00:29\n");
        assert_eq!(i.mac, None);
    }

    #[test]
    fn dpmac_offer_reads_connected_and_unconnected_endpoint() {
        // reference.json dpmac.17: `endpoint: dpni.0, link is up`.
        let connected = parse_dpmac_offer("endpoint: dpni.0, link is up\n");
        assert_eq!(connected.endpoint, Some(DpniId::from(0)));
        // An unconnected dpmac reports `No object associated`.
        assert_eq!(parse_dpmac_offer(DPMAC_INFO_XFI).endpoint, None);
        // A non-dpni peer (a future dpdmux/dpsw) is not an owner signal here.
        assert_eq!(parse_dpmac_offer("endpoint: dpdmux.1\n").endpoint, None);
    }

    #[test]
    fn dprc_rows_surfaces_family_num_and_label() {
        let show = "\
dprc.1 contains 4 objects:
object          label           plugged-state
dpmac.17                        plugged
dpni.0          eth0            plugged
dpbp.0                          unplugged
";
        let rows = parse_dprc_rows(show);
        assert_eq!(
            rows,
            vec![
                DprcRow {
                    family: Family::Dpmac,
                    num: 17,
                    label: ConstructName::empty(),
                    plugged: true,
                },
                DprcRow {
                    family: Family::Dpni,
                    num: 0,
                    label: ConstructName::from("eth0"),
                    plugged: true,
                },
                DprcRow {
                    family: Family::Dpbp,
                    num: 0,
                    label: ConstructName::empty(),
                    plugged: false,
                },
            ]
        );
    }

    #[test]
    fn dprc_rows_skips_header_contains_and_unknown_family() {
        // Header and the `contains` line end in tokens that are neither
        // plugged/unplugged; a `dpfoo.` family is outside ALL_FAMILIES. All skipped.
        let show = "\
dprc.1 contains 2 objects:
object          label           plugged-state
dpfoo.2                         plugged
dpni.7          wan0            plugged
";
        let rows = parse_dprc_rows(show);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].family, Family::Dpni);
        assert_eq!(rows[0].num, 7);
    }

    #[test]
    fn dprc_info_decodes_the_default_mask() {
        // DPRC-I4 default; the IRQ_CFG token is outside the mask and ignored.
        let opts = parse_dprc_info(&dprc_info(&[
            "DPRC_CFG_OPT_SPAWN_ALLOWED",
            "DPRC_CFG_OPT_ALLOC_ALLOWED",
            "DPRC_CFG_OPT_OBJ_CREATE_ALLOWED",
            "DPRC_CFG_OPT_IRQ_CFG_ALLOWED",
        ]))
        .expect("options present");
        assert_eq!(opts, dprc::Options::DEFAULT);
    }

    #[test]
    fn dprc_info_decodes_a_nondefault_mask() {
        let opts = parse_dprc_info(&dprc_info(&[
            "DPRC_CFG_OPT_SPAWN_ALLOWED",
            "DPRC_CFG_OPT_ALLOC_ALLOWED",
            "DPRC_CFG_OPT_OBJ_CREATE_ALLOWED",
            "DPRC_CFG_OPT_TOPOLOGY_CHANGES_ALLOWED",
        ]))
        .expect("options present");
        assert!(opts.topology_changes);
        assert_eq!(
            opts,
            dprc::Options {
                topology_changes: true,
                ..dprc::Options::DEFAULT
            }
        );
    }

    #[test]
    fn dprc_info_absent_options_line_is_none() {
        // No `dprc options:` line (a refused/malformed read) => None, never a default.
        assert_eq!(parse_dprc_info("container id: 2\nicid: 27\n"), None);
    }

    #[test]
    fn dprc_id_parses_created_container() {
        assert_eq!(parse_dprc_id("dprc.3\n"), Some(DprcId::new(3)));
        // A portal-offset suffix on the line is ignored.
        assert_eq!(
            parse_dprc_id("dprc.4, portal offset 0x10\n"),
            Some(DprcId::new(4))
        );
        assert_eq!(parse_dprc_id("no container here"), None);
    }

    #[test]
    fn mc_status_extracts_the_parenthesized_byte() {
        // restool's printed shape, then the baseline shorthand (unknown-register #3).
        assert_eq!(
            parse_mc_status("MC error: Configuration error (status 0x6)"),
            Some(6)
        );
        assert_eq!(
            parse_mc_status("MC error: Device is busy (status 0xa)"),
            Some(0xa)
        );
        assert_eq!(parse_mc_status("No resources (0x8)"), Some(8));
        assert_eq!(parse_mc_status("No privilege (0x4)"), Some(4));
    }

    #[test]
    fn mc_status_absent_when_restool_prints_a_raw_errno() {
        // restool's default arm hands back -ENOENT, printed as an out-of-byte value.
        assert_eq!(
            parse_mc_status("MC error: Unknown MC error (status 0xfffffffe)"),
            None
        );
    }

    #[test]
    fn mc_status_absent_when_no_status_token() {
        // A restool client-side guard fires before any MC command: no status token.
        assert_eq!(
            parse_mc_status("error: cannot be moved because it is currently in plugged state"),
            None
        );
    }

    #[test]
    fn resources_parses_space_and_colon_forms() {
        let space = parse_resources("bp 63\nmcp 203\nswp 49\n");
        assert_eq!(space.get("bp"), Some(&63));
        assert_eq!(space.get("mcp"), Some(&203));
        let colon = parse_resources("bp: 63\nswpch.2wq: 112\n");
        assert_eq!(colon.get("bp"), Some(&63));
        assert_eq!(colon.get("swpch.2wq"), Some(&112));
    }

    #[test]
    fn resources_parses_the_board_fixture() {
        // V-ROLLBACK-1 rev 1 board capture: every non-empty line is one pool row.
        let fixture = include_str!("../tests/fixtures/mc_global_resources.txt");
        let pools = parse_resources(fixture);
        assert_eq!(pools.get("bp"), Some(&63));
        assert_eq!(pools.get("mcp"), Some(&203));
        assert_eq!(pools.get("swp"), Some(&49));
        assert_eq!(pools.get("swpch.2wq"), Some(&112));
        let rows = fixture.lines().filter(|l| !l.trim().is_empty()).count();
        assert_eq!(pools.len(), rows);
    }

    /// The `mac address:` line, built from the domain type so no MAC literal appears in
    /// source text (public-repo leak-scan); `MacAddr` Display renders the canonical form.
    fn mac_line() -> String {
        format!("mac address: {}\n", MacAddr::new([2, 0, 0, 0, 0, 7]))
    }

    #[test]
    fn dpni_info_parses_the_attr_block_with_split_tcs() {
        // The split read-back lands on the raw struct (num_rx_tcs distinct from num_tx_tcs).
        let body = format!(
            "endpoint: dpmac.7, link is up\n\
             {}\
             dpni_attr.options value is: 0x800003d0\n\
             num_queues: 16\n\
             num_cgs: 24\n\
             num_rx_tcs: 8\n\
             num_tx_tcs: 16\n\
             mac_entries: 16\n\
             vlan_entries: 16\n\
             qos_entries: 64\n\
             fs_entries: 1\n\
             qos_key_size: 24\n\
             fs_key_size: 24\n\
             num_channels: 1\n\
             num_opr: 0\n\
             wriop_version: 0xc00\n",
            mac_line()
        );
        let info = parse_dpni_info(&body);
        assert_eq!(info.endpoint, Some(DpmacId::new(7)));
        assert_eq!(info.mac, Some(MacAddr::new([2, 0, 0, 0, 0, 7])));
        let attr = info.attr.expect("attr block present");
        assert_eq!(attr.options, 0x8000_03d0);
        assert_eq!(attr.num_queues, Some(16));
        assert_eq!(attr.num_rx_tcs, Some(8));
        assert_eq!(attr.num_tx_tcs, Some(16));
        assert_eq!(attr.mac_entries, Some(16));
        assert_eq!(attr.vlan_entries, Some(16));
        assert_eq!(attr.num_channels, Some(1));
        assert_eq!(attr.num_opr, Some(0));
        // Informational read-back kept off the domain observation (baseline: 0xC00 = WRIOP 3.0.0).
        assert_eq!(attr.wriop_version, Some(0xc00));
    }

    #[test]
    fn dpseci_info_parses_counts_plugged_and_priorities_but_no_options() {
        // print_dpseci_attr order: id, plugged state, tx/rx counts, tx priorities CSV.
        // No options line to parse — DPSECI-I3 (dpseci-typestate design D5): no such field.
        let body = "\
dpseci version: 5.4
dpseci id: 3
plugged state: plugged
number of transmit queues: 3
number of receive queues: 3
tx priorities: 2,2,2
";
        let info = parse_dpseci_info(body);
        assert_eq!(info.id, Some(3));
        assert_eq!(info.plugged, Some(true));
        assert_eq!(info.num_tx_queues, Some(3));
        assert_eq!(info.num_rx_queues, Some(3));
        assert_eq!(info.tx_priorities, vec![2, 2, 2]);
    }

    #[test]
    fn dpseci_info_reads_unplugged_and_an_absent_priorities_line() {
        // An unplugged object and a truncated read: counts present, priorities an honest gap.
        let info = parse_dpseci_info("dpseci id: 0\nplugged state: unplugged\n");
        assert_eq!(info.id, Some(0));
        assert_eq!(info.plugged, Some(false));
        assert_eq!(info.tx_priorities, [] as [u8; 0]);
        assert_eq!(info.num_tx_queues, None);
    }

    #[test]
    fn dpni_info_without_the_attr_block_leaves_attr_none() {
        // Endpoint/mac still parse; the absent attr block is an honest None (no synthesis).
        let body = format!("endpoint: dpmac.7, link is up\n{}", mac_line());
        let info = parse_dpni_info(&body);
        assert_eq!(info.endpoint, Some(DpmacId::new(7)));
        assert_eq!(info.mac, Some(MacAddr::new([2, 0, 0, 0, 0, 7])));
        assert!(info.attr.is_none());
    }

    #[test]
    fn tier_c_info_reads_unprinted_or_undecodable_lines_as_none() {
        // `link status: %d - error state` for any value but 0 and 1.
        let dpci = parse_dpci_info("dpci id: 4\nlink status: 2 - error state\n");
        assert_eq!(
            (dpci.attributes.id, dpci.peer, dpci.up),
            (Some(4), None, None)
        );
        // A peer whose priorities line is cut keeps the peer and an honest gap.
        let cut = parse_dpci_info("connected peer: dpci.9\n").peer;
        assert_eq!(
            cut,
            Some(DpciPeer::Connected {
                id: 9,
                num_priorities: None
            })
        );
        let dpdcei = parse_dpdcei_info("dpdcei id: 2\nDPDCEI engine: DPDCEI_ENGINE_OTHER\n");
        assert_eq!((dpdcei.id, dpdcei.engine), (Some(2), None));
        // `%#llx` prints a zero mask as a bare `0`.
        let dpdmai = parse_dpdmai_info("dpdmai.options value is: 0\n");
        assert_eq!((dpdmai.options, dpdmai.num_queues), (Some(0), None));
        assert_eq!(parse_dprtc_info("plugged state: plugged\n").id, None);
        assert_eq!(
            parse_dprtc_info("dprtc version: 2.0\ndprtc id: 0\nplugged state: plugged\n"),
            DprtcAttributes {
                id: Some(0),
                version: Some((2, 0))
            }
        );
    }
}
