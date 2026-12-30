//! The dprc family: its handle marker and every verb carried on a dprc token,
//! child object create/destroy included (mc-portal-backend design D4, D12).
//! Each id cites its own family's `restool/mc_v10/fsl_*_cmd.h`; operand
//! offsets cite the mirrored `struct *_cmd_*`. Operands carry only the fields
//! the banked captures exercise; every other C field encodes zero.

use crate::core::frame::{CommandId, Frame, ResponseFrame};
use crate::core::handle::{Family, sealed};
use crate::core::verb::{Capabilities, family_verbs};
use crate::families::dpdbg::DpdbgCreate;

/// The dprc family marker.
#[derive(Debug)]
pub enum Dprc {}

impl sealed::Sealed for Dprc {}

impl Family for Dprc {
    /// `DPRC_CMDID_OPEN` (`restool/mc_v10/fsl_dprc_cmd.h`).
    const OPEN: CommandId = CommandId::v1(0x805);
    const NAME: &'static str = "dprc";
}

/// Why text was refused as a 16-byte NUL-padded [`ResourceType`] or [`Label`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameRefusal {
    /// The text is empty.
    Empty,
    /// The text is longer than 15 bytes, leaving no room for the NUL.
    TooLong,
    /// The text holds a NUL byte, which would end it early on the wire.
    InteriorNul,
}

impl core::fmt::Display for NameRefusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Empty => "the name is empty",
            Self::TooLong => "the name is longer than 15 bytes",
            Self::InteriorNul => "the name holds a NUL byte",
        })
    }
}

impl std::error::Error for NameRefusal {}

/// A 16-byte NUL-padded name field: 1 to 15 bytes, no NUL.
fn name16(text: &str) -> Result<[u8; 16], NameRefusal> {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return Err(NameRefusal::Empty);
    }
    if bytes.len() > 15 {
        return Err(NameRefusal::TooLong);
    }
    if bytes.contains(&0) {
        return Err(NameRefusal::InteriorNul);
    }
    let mut field = [0u8; 16];
    field[..bytes.len()].copy_from_slice(bytes);
    Ok(field)
}

/// An MC object type operand, the closed vocabulary the dprc verbs name
/// (mc-portal-backend design D1). Encodes as its NUL-padded 16-byte name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectType {
    /// `"dpbp"`.
    Dpbp,
    /// `"dpcon"`.
    Dpcon,
    /// `"dpdmux"`.
    Dpdmux,
    /// `"dpio"`.
    Dpio,
    /// `"dpmac"`.
    Dpmac,
    /// `"dpmcp"`.
    Dpmcp,
    /// `"dpni"`.
    Dpni,
    /// `"dprc"`.
    Dprc,
    /// `"dpseci"`.
    Dpseci,
    /// `"dpsw"`.
    Dpsw,
    /// `"dpaiop"`.
    Dpaiop,
    /// `"dpci"`.
    Dpci,
    /// `"dpdcei"`.
    Dpdcei,
    /// `"dpdmai"`.
    Dpdmai,
    /// `"dprtc"`.
    Dprtc,
    /// `"dpdbg"`.
    Dpdbg,
}

impl ObjectType {
    /// Every object type, for the name-to-type operand decode.
    const ALL: [Self; 16] = [
        Self::Dpbp,
        Self::Dpcon,
        Self::Dpdmux,
        Self::Dpio,
        Self::Dpmac,
        Self::Dpmcp,
        Self::Dpni,
        Self::Dprc,
        Self::Dpseci,
        Self::Dpsw,
        Self::Dpaiop,
        Self::Dpci,
        Self::Dpdcei,
        Self::Dpdmai,
        Self::Dprtc,
        Self::Dpdbg,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Dpbp => "dpbp",
            Self::Dpcon => "dpcon",
            Self::Dpdmux => "dpdmux",
            Self::Dpio => "dpio",
            Self::Dpmac => "dpmac",
            Self::Dpmcp => "dpmcp",
            Self::Dpni => "dpni",
            Self::Dprc => "dprc",
            Self::Dpseci => "dpseci",
            Self::Dpsw => "dpsw",
            Self::Dpaiop => "dpaiop",
            Self::Dpci => "dpci",
            Self::Dpdcei => "dpdcei",
            Self::Dpdmai => "dpdmai",
            Self::Dprtc => "dprtc",
            Self::Dpdbg => "dpdbg",
        }
    }
}

/// A resource pool type name (`"bp"`, `"swpch.2wq"`, …) as `GET_RES_COUNT`
/// takes it. Data, not vocabulary: the firmware enumerates its pools at run
/// time (`GET_POOL` answers), so a closed enum would refuse a pool a future
/// firmware adds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceType([u8; 16]);

impl core::str::FromStr for ResourceType {
    type Err = NameRefusal;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        name16(text).map(Self)
    }
}

/// An object or container label, 1 to 15 bytes with no NUL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Label([u8; 16]);

impl core::str::FromStr for Label {
    type Err = NameRefusal;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        name16(text).map(Self)
    }
}

/// One end of a dprc link: object type, id, and interface (`struct
/// dprc_endpoint`, `restool/mc_v10/fsl_dprc.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    /// The object type.
    pub object: ObjectType,
    /// The object id.
    pub id: u32,
    /// The interface index on the object.
    pub interface: u16,
}

/// `enum dpio_channel_mode` (`restool/mc_v10/fsl_dpio.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DpioChannelMode {
    /// `DPIO_NO_CHANNEL`.
    NoChannel = 0,
    /// `DPIO_LOCAL_CHANNEL`.
    LocalChannel = 1,
}

/// dpio create config (`struct dpio_cmd_create`, `restool/mc_v10/fsl_dpio_cmd.h`).
/// Every field is captured; nothing is omitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpioCreate {
    /// The notification channel mode.
    pub channel_mode: DpioChannelMode,
    /// Number of priorities for the notification channel.
    pub num_priorities: u8,
}

/// dpni create config (`struct dpni_cmd_create`, `restool/mc_v10/fsl_dpni_cmd.h`).
/// Omitted, encoded zero: `num_rx_tcs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpniCreate {
    /// The raw `DPNI_OPT_*` mask (`restool/mc_v10/fsl_dpni.h`).
    pub options: u32,
    /// Queues per traffic class.
    pub num_queues: u8,
    /// Traffic classes.
    pub num_tcs: u8,
    /// MAC filter table entries.
    pub mac_filter_entries: u8,
    /// CEETM channels.
    pub num_ceetm_ch: u8,
    /// VLAN filter table entries.
    pub vlan_filter_entries: u8,
    /// Quality-of-service table entries.
    pub qos_entries: u8,
    /// Flow steering table entries.
    pub fs_entries: u16,
    /// Congestion groups.
    pub num_cgs: u8,
    /// Order point records.
    pub num_opr: u16,
    /// Distribution key size.
    pub dist_key_size: u8,
}

/// `enum dpsw_flooding_cfg` (`restool/mc_v10/fsl_dpsw.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DpswFlooding {
    /// `DPSW_FLOODING_PER_VLAN`.
    PerVlan = 0,
    /// `DPSW_FLOODING_PER_FDB`.
    PerFdb = 1,
}

/// `enum dpsw_broadcast_cfg` (`restool/mc_v10/fsl_dpsw.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DpswBroadcast {
    /// `DPSW_BROADCAST_PER_OBJECT`.
    PerObject = 0,
    /// `DPSW_BROADCAST_PER_FDB`.
    PerFdb = 1,
}

/// dpsw create config (`struct dpsw_cmd_create`, `restool/mc_v10/fsl_dpsw_cmd.h`).
/// Omitted, encoded zero: `max_meters_per_if`, `mem_size`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpswCreate {
    /// Number of interfaces.
    pub num_ifs: u16,
    /// Number of FDBs.
    pub max_fdbs: u8,
    /// The raw `enum dpsw_component_type` value (low 4 bits).
    pub component_type: u8,
    /// Flooding replicator allocation (`repl_cfg` bits 0..4).
    pub flooding: DpswFlooding,
    /// Broadcast replicator allocation (`repl_cfg` bits 4..8).
    pub broadcast: DpswBroadcast,
    /// Maximum VLANs.
    pub max_vlans: u16,
    /// Maximum entries per FDB.
    pub max_fdb_entries: u16,
    /// FDB aging time in seconds.
    pub fdb_aging_time: u16,
    /// Maximum multicast groups per FDB.
    pub max_fdb_mc_groups: u16,
    /// The raw `DPSW_OPT_*` mask (`restool/mc_v10/fsl_dpsw.h`).
    pub options: u64,
}

/// `enum dpdmux_method` (`restool/mc_v10/fsl_dpdmux.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DpdmuxMethod {
    /// `DPDMUX_METHOD_NONE`.
    None = 0,
    /// `DPDMUX_METHOD_C_VLAN_MAC`.
    CVlanMac = 1,
    /// `DPDMUX_METHOD_MAC`.
    Mac = 2,
    /// `DPDMUX_METHOD_C_VLAN`.
    CVlan = 3,
    /// `DPDMUX_METHOD_S_VLAN`.
    SVlan = 4,
    /// `DPDMUX_METHOD_CUSTOM`.
    Custom = 5,
}

/// dpdmux create config (`struct dpdmux_cmd_create`, `restool/mc_v10/fsl_dpdmux_cmd.h`).
/// Omitted, encoded zero: `manip`, `custom_key_size`, `adv_max_vlan_ids`, `mem_size`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpdmuxCreate {
    /// The classification method.
    pub method: DpdmuxMethod,
    /// Number of interfaces, uplink excluded.
    pub num_ifs: u16,
    /// The default interface (`fsl_dpdmux_cmd.h`:95).
    pub default_if: u16,
    /// Maximum address table entries.
    pub max_dmat_entries: u16,
    /// Maximum multicast groups.
    pub max_mc_groups: u16,
    /// The raw `DPDMUX_OPT_*` mask (`restool/mc_v10/fsl_dpdmux.h`).
    pub options: u64,
}

/// dpseci create config (`struct dpseci_cmd_create`, `restool/mc_v10/fsl_dpseci_cmd.h`:75).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpseciCreate {
    /// Priority 1 to 8 of each of the first eight tx queues; 0 leaves one unused.
    pub priorities: [u8; 8],
    /// Queues towards the SEC.
    pub num_tx_queues: u8,
    /// Queues back from the SEC.
    pub num_rx_queues: u8,
    /// The raw `DPSECI_OPT_*` mask (`fsl_dpseci_cmd.h`:80).
    pub options: u32,
    /// Priority of each of tx queues 9 to 16, zero when eight or fewer (`fsl_dpseci_cmd.h`:82).
    pub priorities2: [u8; 8],
}

/// dpaiop create config (`struct dpaiop_cmd_create`, `restool/mc_v10/fsl_dpaiop_cmd.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpaiopCreate {
    /// The AIOP id, le32 at params byte 0.
    pub aiop_id: u32,
    /// The AIOP container id, le32 at params byte 4.
    pub aiop_container_id: u32,
}

/// dpci create config (`struct dpci_cmd_create`, `restool/mc_v10/fsl_dpci_cmd.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpciCreate {
    /// Receive priorities, params byte 0.
    pub num_of_priorities: u8,
    /// The raw `DPCI_OPT_*` mask (`restool/mc_v10/fsl_dpci.h`), le32 at params byte 16.
    pub options: u32,
}

/// dpdcei create config (`struct dpdcei_cmd_create`, `restool/mc_v10/fsl_dpdcei_cmd.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpdceiCreate {
    /// The raw `enum dpdcei_engine` value, params byte 1.
    pub engine: u8,
    /// DCE processing priority 1 to 8, params byte 2.
    pub priority: u8,
}

/// dpdmai create config (`struct dpdmai_cmd_create`, `restool/mc_v10/fsl_dpdmai_cmd.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpdmaiCreate {
    /// Queues, params byte 0.
    pub num_queues: u8,
    /// Priority 1 to 8 of each DMA queue, params bytes 1 and 2; 0 ends the list.
    pub priorities: [u8; 2],
    /// The raw `DPDMAI_OPT_*` mask (`restool/mc_v10/fsl_dpdmai.h`), le32 at params byte 4.
    pub options: u32,
}

/// `struct dprc_rsp_get_attributes` (`restool/mc_v10/fsl_dprc_cmd.h`:116), each
/// field the le32 `dprc_get_attributes` reads (`restool/mc_v10/dprc.c`:217-220).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DprcAttributes {
    /// The container id, params byte 0.
    pub container_id: u32,
    /// The container's isolation context id, params byte 4.
    pub icid: u32,
    /// The raw `DPRC_CFG_OPT_*` mask (`restool/mc_v10/fsl_dprc.h`), params byte 8.
    pub options: u32,
    /// The container's portal id, params byte 12.
    pub portal_id: u32,
}

/// One object row of a container: `struct dprc_rsp_get_obj`
/// (`restool/mc_v10/fsl_dprc_cmd.h`:161), read as `dprc_get_obj` reads it
/// (`restool/mc_v10/dprc.c`:525-536).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DprcObject {
    /// The object id, le32 at params byte 4.
    pub id: u32,
    /// The vendor id, le16 at params byte 8.
    pub vendor: u16,
    /// The interrupt count, params byte 10.
    pub irq_count: u8,
    /// The MMIO region count, params byte 11.
    pub region_count: u8,
    /// The raw state mask, le32 at params byte 12. `fsl_dprc.h` names only
    /// `DPRC_OBJ_STATE_OPEN` 0x1 and `DPRC_OBJ_STATE_PLUGGED` 0x2
    /// (`restool/mc_v10/fsl_dprc.h`:239-241); the board also sets an
    /// undocumented 0x4, kept here, not refused.
    pub state: u32,
    /// The object API major version, le16 at params byte 16.
    pub version_major: u16,
    /// The object API minor version, le16 at params byte 18.
    pub version_minor: u16,
    /// The raw `DPRC_OBJ_FLAG_*` mask, le16 at params byte 20.
    pub flags: u16,
    /// The object type, NUL-padded, raw from params byte 24.
    pub obj_type: [u8; 16],
    /// The object label, NUL-padded, raw from params byte 40.
    pub label: [u8; 16],
}

/// The far end of a dprc link: `struct dprc_rsp_get_connection`
/// (`restool/mc_v10/fsl_dprc_cmd.h`:266), read as `dprc_get_connection` reads
/// it (`restool/mc_v10/dprc.c`:878-882).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DprcConnection {
    /// Endpoint 2's object id, le32 at params byte 24.
    pub ep2_id: u32,
    /// Endpoint 2's interface index, le16 at params byte 28.
    pub ep2_interface_id: u16,
    /// Endpoint 2's object type, NUL-padded, raw from params byte 32.
    pub ep2_type: [u8; 16],
    /// The link state, le32 at params byte 48 read into a signed `int`: 1 up,
    /// 0 down, -1 no connection, in which case the endpoint 2 fields are
    /// irrelevant (`restool/mc_v10/dprc.c`:842-845).
    pub state: i32,
}

/// The cursor `GET_RES_IDS` carries both ways: `struct dprc_res_ids_range_desc`
/// (`restool/mc_v10/fsl_dprc.h`:317), the caller sending back the previous
/// answer until the status reads last (`restool/dprc_commands.c`:629-652).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DprcResIdsRange {
    /// `enum dprc_iter_status` (`restool/mc_v10/fsl_dprc.h`:302): 0 first,
    /// 1 more, 2 last. The wire holds seven bits, six at params byte 5 bits
    /// 2-7 and one at params byte 6 bit 0 (`restool/mc_v10/fsl_dprc_cmd.h`:185-189);
    /// the encode writes the low seven.
    pub iter_status: u8,
    /// The range's first id, le32 at params byte 8.
    pub base_id: u32,
    /// The range's last id, le32 at params byte 12.
    pub last_id: u32,
}

/// Write a [`DprcResIdsRange`] at its `struct dprc_cmd_get_res_ids` offsets.
fn set_range(frame: &mut Frame, range: DprcResIdsRange) {
    frame.set_param_u8(5, (range.iter_status & 0x3f) << 2);
    frame.set_param_u8(6, (range.iter_status >> 6) & 0x1);
    frame.set_param_u32(8, range.base_id);
    frame.set_param_u32(12, range.last_id);
}

/// Write `bytes` from params offset `at`; a fresh frame's zeros pad the rest.
fn set_bytes(frame: &mut Frame, at: usize, bytes: &[u8]) {
    for (offset, &byte) in bytes.iter().enumerate() {
        frame.set_param_u8(at + offset, byte);
    }
}

/// Write `struct dprc_cmd_get_connection` / `dprc_cmd_connect` endpoint 1:
/// id at 0, interface at 4, type at `type_at`.
fn set_endpoint(frame: &mut Frame, at: usize, type_at: usize, endpoint: Endpoint) {
    frame.set_param_u32(at, endpoint.id);
    frame.set_param_u16(at + 4, endpoint.interface);
    set_bytes(frame, type_at, endpoint.object.name().as_bytes());
}

/// Read `struct dprc_cmd_get_connection` / `dprc_cmd_connect` endpoint 1
/// back, the inverse of [`set_endpoint`].
fn endpoint_at(frame: &Frame, at: usize, type_at: usize) -> Option<Endpoint> {
    Some(Endpoint {
        object: object_at(frame, type_at)?,
        id: frame.param_u32(at),
        interface: frame.param_u16(at + 4),
    })
}

/// The 16 raw bytes of a command's name field at params `at`.
fn field16(frame: &Frame, at: usize) -> [u8; 16] {
    core::array::from_fn(|offset| frame.param_u8(at + offset))
}

/// The text of a NUL-padded name field: the bytes before the first NUL, with
/// every byte after it zero, as the encode pads it. `None` when there is no
/// NUL, a non-zero pad byte, or non-UTF-8 text.
fn field_text(field: &[u8; 16]) -> Option<&str> {
    let len = field.iter().position(|&byte| byte == 0)?;
    field[len..].iter().all(|&byte| byte == 0).then_some(())?;
    core::str::from_utf8(&field[..len]).ok()
}

/// The object type named at params `at`, or `None` for a name outside the
/// closed vocabulary.
fn object_at(frame: &Frame, at: usize) -> Option<ObjectType> {
    let field = field16(frame, at);
    let text = field_text(&field)?;
    ObjectType::ALL
        .into_iter()
        .find(|object| object.name() == text)
}

/// The label at params `at`, through [`Label`]'s validated constructor.
fn label_at(frame: &Frame, at: usize) -> Option<Label> {
    field_text(&field16(frame, at))?.parse::<Label>().ok()
}

/// The 16 raw bytes of a NUL-padded name field at params `at`.
fn name_at(response: &ResponseFrame, at: usize) -> [u8; 16] {
    core::array::from_fn(|offset| response.param_u8(at + offset))
}

/// The new object's id: `struct mc_rsp_create` (`restool/mc_v10/fsl_mc_cmd.h`:77),
/// the le32 at params byte 0 `mc_cmd_read_object_id` reads
/// (`restool/mc_v10/fsl_mc_cmd.h`:130-136).
fn object_id(response: &ResponseFrame) -> u32 {
    response.param_u32(0)
}

// The allowlisted, capture- or header-cited verbs carried on a dprc token (descriptor
// IR allowlist rows, dprc; ADR-0026). A child create or destroy is a dprc verb
// whatever its id's family prefix (mc-portal-backend design D4). Readbacks
// decode only what dpaa2-mc consumes (`docs/findings/mc-response-surface.md`
// §2.2-2.3); status-only verbs read back `()`. Response layouts read from the
// pinned restool tag `lf-6.6.52-2.2.0` (mc-portal-backend design D12).
family_verbs! {
    family Dprc;

    /// `DPRC_CMDID_GET_ATTR`, no operands (`fsl_dprc_cmd.h`).
    GetAttributes as "get_attr" = CommandId::v1(0x004), Capabilities::NONE => DprcAttributes {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| {
            DprcAttributes {
                container_id: response.param_u32(0),
                icid: response.param_u32(4),
                options: response.param_u32(8),
                portal_id: response.param_u32(12),
            }
        }
    }

    /// `DPRC_CMDID_GET_OBJ_COUNT`, no operands (`fsl_dprc_cmd.h`). The count is
    /// the le32 at params byte 4 of `struct dprc_rsp_get_obj_count`
    /// (`restool/mc_v10/fsl_dprc_cmd.h`:152; `restool/mc_v10/dprc.c`:480).
    GetObjCount as "get_obj_count" = CommandId::v1(0x159), Capabilities::NONE => u32 {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| { response.param_u32(4) }
    }

    /// `DPRC_CMDID_GET_OBJ`: the object index at params 0 of `struct
    /// dprc_cmd_get_obj`, below the [`GetObjCount`] answer.
    GetObj(pub u32) as "get_obj" = CommandId::v1(0x15a), Capabilities::NONE => DprcObject {
        encode |GetObj(index), frame| {
            frame.set_param_u32(0, *index);
        }
        decode_operands |frame| { Some(GetObj(frame.param_u32(0))) }
        decode |response| {
            DprcObject {
                id: response.param_u32(4),
                vendor: response.param_u16(8),
                irq_count: response.param_u8(10),
                region_count: response.param_u8(11),
                state: response.param_u32(12),
                version_major: response.param_u16(16),
                version_minor: response.param_u16(18),
                flags: response.param_u16(20),
                obj_type: name_at(response, 24),
                label: name_at(response, 40),
            }
        }
    }

    /// `DPRC_CMDID_GET_POOL_COUNT`, no operands (`fsl_dprc_cmd.h`). The count
    /// is the le32 at params byte 0 of `struct dprc_rsp_get_pool_count`
    /// (`restool/mc_v10/fsl_dprc_cmd.h`:139; `restool/mc_v10/dprc.c`:400).
    GetPoolCount as "get_pool_count" = CommandId::v1(0x16a), Capabilities::NONE => u32 {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| { response.param_u32(0) }
    }

    /// `DPRC_CMDID_GET_POOL`: the pool index at params 0 of `struct
    /// dprc_cmd_get_pool`. The readback is the pool type, NUL-padded, raw from
    /// params byte 8 of `struct dprc_rsp_get_pool`
    /// (`restool/mc_v10/fsl_dprc_cmd.h`:147; `restool/mc_v10/dprc.c`:445-446).
    GetPool(pub u32) as "get_pool" = CommandId::v1(0x169), Capabilities::NONE => [u8; 16] {
        encode |GetPool(index), frame| {
            frame.set_param_u32(0, *index);
        }
        decode_operands |frame| { Some(GetPool(frame.param_u32(0))) }
        decode |response| { name_at(response, 8) }
    }

    /// `DPRC_CMDID_GET_RES_COUNT`: the type at params 8 of `struct
    /// dprc_cmd_get_res_count`. The count is the le32 at params byte 0 of
    /// `struct dprc_rsp_get_res_count` (`restool/mc_v10/fsl_dprc_cmd.h`:181;
    /// `restool/mc_v10/dprc.c`:578).
    GetResCount(pub ResourceType) as "get_res_count" = CommandId::v1(0x15b), Capabilities::NONE => u32 {
        encode |GetResCount(ResourceType(name)), frame| {
            set_bytes(frame, 8, name);
        }
        decode_operands |frame| {
            let field = field16(frame, 8);
            Some(GetResCount(field_text(&field)?.parse::<ResourceType>().ok()?))
        }
        decode |response| { response.param_u32(0) }
    }

    /// `DPRC_CMDID_GET_RES_IDS`: the cursor and the type of `struct
    /// dprc_cmd_get_res_ids` (`restool/mc_v10/fsl_dprc_cmd.h`:191), the type at
    /// params 16 (`restool/mc_v10/dprc.c`:609-618). The readback is the next
    /// cursor, `struct dprc_rsp_get_res_ids` at the same offsets
    /// (`restool/mc_v10/fsl_dprc_cmd.h`:201; `restool/mc_v10/dprc.c`:627-631).
    /// restool masks the high status bit with 0x40 before a one-bit shift-0
    /// field, so it always sends 0 there; the encode places it as the decode
    /// reads it, the same bytes for every enum value.
    GetResIds(pub ResourceType, pub DprcResIdsRange) as "get_res_ids" = CommandId::v1(0x15c), Capabilities::NONE => DprcResIdsRange {
        encode |GetResIds(ResourceType(name), range), frame| {
            set_range(frame, *range);
            set_bytes(frame, 16, name);
        }
        decode_operands |frame| {
            // Status bits outside the seven-bit field are pad the encode never writes.
            if frame.param_u8(5) & 0x3 != 0 || frame.param_u8(6) & !0x1 != 0 {
                return None;
            }
            let field = field16(frame, 16);
            Some(GetResIds(
                field_text(&field)?.parse::<ResourceType>().ok()?,
                DprcResIdsRange {
                    iter_status: (frame.param_u8(6) << 6) | (frame.param_u8(5) >> 2),
                    base_id: frame.param_u32(8),
                    last_id: frame.param_u32(12),
                },
            ))
        }
        decode |response| {
            DprcResIdsRange {
                iter_status: ((response.param_u8(6) & 0x1) << 6) | (response.param_u8(5) >> 2),
                base_id: response.param_u32(8),
                last_id: response.param_u32(12),
            }
        }
    }

    /// `DPRC_CMDID_GET_CONNECTION`: endpoint 1 in `struct
    /// dprc_cmd_get_connection`.
    GetConnection(pub Endpoint) as "get_connection" = CommandId::v1(0x16c), Capabilities::NONE => DprcConnection {
        encode |GetConnection(endpoint), frame| {
            set_endpoint(frame, 0, 8, *endpoint);
        }
        decode_operands |frame| { Some(GetConnection(endpoint_at(frame, 0, 8)?)) }
        decode |response| {
            DprcConnection {
                ep2_id: response.param_u32(24),
                ep2_interface_id: response.param_u16(28),
                ep2_type: name_at(response, 32),
                state: response.param_u32(48).cast_signed(),
            }
        }
    }

    /// `DPRC_CMDID_ASSIGN` of one object by id; operands: receiving container,
    /// object type, object id (`id_base_align`), and whether to add
    /// `DPRC_RES_REQ_OPT_PLUGGED`. `struct dprc_cmd_assign` with
    /// `DPRC_RES_REQ_OPT_EXPLICIT` and `num` 0 (`fsl_dprc.h`). Omitted:
    /// `DPRC_RES_REQ_OPT_ALIGNED` and counted resource assigns.
    Assign(pub u32, pub ObjectType, pub u32, pub bool) as "assign" = CommandId::v1(0x157), Capabilities::NET_ADMIN => () {
        encode |Assign(container, object, id, plugged), frame| {
            // DPRC_RES_REQ_OPT_EXPLICIT 0x1, DPRC_RES_REQ_OPT_PLUGGED 0x4 (fsl_dprc.h).
            frame.set_param_u32(0, *container);
            frame.set_param_u32(4, if *plugged { 0x5 } else { 0x1 });
            frame.set_param_u32(12, *id);
            set_bytes(frame, 16, object.name().as_bytes());
        }
        decode_operands |frame| {
            let plugged = match frame.param_u32(4) {
                0x5 => true,
                0x1 => false,
                _ => return None,
            };
            Some(Assign(frame.param_u32(0), object_at(frame, 16)?, frame.param_u32(12), plugged))
        }
        decode |_response| {}
    }

    /// `DPRC_CMDID_UNASSIGN` of one object by id; operands: the child
    /// container giving it back, object type, object id (`id_base_align`).
    /// `struct dprc_cmd_unassign` with `DPRC_RES_REQ_OPT_EXPLICIT` and `num` 0
    /// (`fsl_dprc.h`). Omitted: other options and counted resource unassigns.
    Unassign(pub u32, pub ObjectType, pub u32) as "unassign" = CommandId::v1(0x158), Capabilities::NET_ADMIN => () {
        encode |Unassign(container, object, id), frame| {
            frame.set_param_u32(0, *container);
            frame.set_param_u32(4, 0x1); // DPRC_RES_REQ_OPT_EXPLICIT (fsl_dprc.h)
            frame.set_param_u32(12, *id);
            set_bytes(frame, 16, object.name().as_bytes());
        }
        decode_operands |frame| {
            Some(Unassign(frame.param_u32(0), object_at(frame, 16)?, frame.param_u32(12)))
        }
        decode |_response| {}
    }

    /// `DPRC_CMDID_SET_OBJ_LABEL`; operands: object type, object id, new label
    /// (`struct dprc_cmd_set_obj_label`).
    SetObjLabel(pub ObjectType, pub u32, pub Label) as "set_obj_label" = CommandId::v1(0x161), Capabilities::NET_ADMIN => () {
        encode |SetObjLabel(object, id, label), frame| {
            frame.set_param_u32(0, *id);
            set_bytes(frame, 8, &label.0);
            set_bytes(frame, 24, object.name().as_bytes());
        }
        decode_operands |frame| {
            Some(SetObjLabel(object_at(frame, 24)?, frame.param_u32(0), label_at(frame, 8)?))
        }
        decode |_response| {}
    }

    /// `DPRC_CMDID_SET_LOCKED`; operands: child container id, locked. `struct
    /// dprc_cmd_set_locked`: `locked` u8 at params 0, `child_container_id` le32
    /// at params 4 (`restool/mc_v10/fsl_dprc_cmd.h`:110; `restool/mc_v10/dprc.c`:253).
    SetLocked(pub u32, pub bool) as "set_locked" = CommandId::v1(0x16b), Capabilities::NET_ADMIN => () {
        encode |SetLocked(child, locked), frame| {
            frame.set_param_u8(0, u8::from(*locked));
            frame.set_param_u32(4, *child);
        }
        decode_operands |frame| {
            let locked = match frame.param_u8(0) {
                1 => true,
                0 => false,
                _ => return None,
            };
            Some(SetLocked(frame.param_u32(4), locked))
        }
        decode |_response| {}
    }

    /// `DPRC_CMDID_CONNECT`: `struct dprc_cmd_connect`. Omitted, encoded
    /// zero: `max_rate`, `committed_rate`.
    Connect(pub Endpoint, pub Endpoint) as "connect" = CommandId::v1(0x167), Capabilities::NET_ADMIN => () {
        encode |Connect(first, second), frame| {
            set_endpoint(frame, 0, 16, *first);
            set_endpoint(frame, 8, 40, *second);
        }
        decode_operands |frame| {
            Some(Connect(endpoint_at(frame, 0, 16)?, endpoint_at(frame, 8, 40)?))
        }
        decode |_response| {}
    }

    /// `DPRC_CMDID_DISCONNECT`: `struct dprc_cmd_disconnect`.
    Disconnect(pub Endpoint) as "disconnect" = CommandId::v1(0x168), Capabilities::NET_ADMIN => () {
        encode |Disconnect(endpoint), frame| {
            // struct dprc_cmd_disconnect widens interface_id to u32.
            frame.set_param_u32(0, endpoint.id);
            frame.set_param_u32(4, u32::from(endpoint.interface));
            set_bytes(frame, 8, endpoint.object.name().as_bytes());
        }
        decode_operands |frame| {
            // A non-zero high half has no u16 interface; refuse, never truncate.
            Some(Disconnect(Endpoint {
                object: object_at(frame, 8)?,
                id: frame.param_u32(0),
                interface: u16::try_from(frame.param_u32(4)).ok()?,
            }))
        }
        decode |_response| {}
    }

    /// `DPRC_CMDID_CREATE_CONT` (`DPRC_CMD_V2`); operands: the raw
    /// `DPRC_CFG_OPT_*` mask (`fsl_dprc.h`) and the child label. `struct
    /// dprc_cmd_create_container` with icid and portal id from the pool
    /// (`DPRC_GET_ICID_FROM_POOL`, `DPRC_GET_PORTAL_ID_FROM_POOL`, `fsl_dprc.h`).
    /// Omitted: explicit icid and portal id. The readback is the child
    /// container id, the le32 at params byte 8 of `struct
    /// dprc_rsp_create_container` (`restool/mc_v10/fsl_dprc_cmd.h`:99;
    /// `restool/mc_v10/dprc.c`:141). The firmware accepts an empty label, so
    /// `None` is the all-zero label field (bead dpaa2-controlplane-0gc).
    CreateContainer(pub u32, pub Option<Label>) as "create_cont" = CommandId::versioned(0x151, 2), Capabilities::NET_ADMIN => u32 {
        encode |CreateContainer(options, label), frame| {
            frame.set_param_u32(0, *options);
            frame.set_param_u32(4, u32::from(u16::MAX)); // DPRC_GET_ICID_FROM_POOL
            frame.set_param_u32(12, u32::MAX); // DPRC_GET_PORTAL_ID_FROM_POOL
            set_bytes(frame, 16, &label.map_or([0; 16], |label| label.0));
        }
        decode_operands |frame| {
            let field = field16(frame, 16);
            let text = field_text(&field)?;
            let label = if text.is_empty() { None } else { Some(text.parse::<Label>().ok()?) };
            Some(CreateContainer(frame.param_u32(0), label))
        }
        decode |response| { response.param_u32(8) }
    }

    /// `DPRC_CMDID_DESTROY_CONT`: the child container id in `struct
    /// dprc_cmd_destroy_container`.
    DestroyContainer(pub u32) as "destroy_cont" = CommandId::v1(0x152), Capabilities::NET_ADMIN => () {
        encode |DestroyContainer(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyContainer(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPBP_CMDID_CREATE`, no operands (`fsl_dpbp_cmd.h`); reads back the new id.
    CreateDpbp as "create" of "dpbp" = CommandId::v1(0x904), Capabilities::NET_ADMIN => u32 {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| { object_id(response) }
    }

    /// `DPBP_CMDID_DESTROY`: `struct dpbp_cmd_destroy` object id.
    DestroyDpbp(pub u32) as "destroy" of "dpbp" = CommandId::v1(0x984), Capabilities::NET_ADMIN => () {
        encode |DestroyDpbp(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDpbp(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPCON_CMDID_CREATE`: the number of priorities in `struct
    /// dpcon_cmd_create` (`fsl_dpcon_cmd.h`); reads back the new id.
    CreateDpcon(pub u8) as "create" of "dpcon" = CommandId::v1(0x908), Capabilities::NET_ADMIN => u32 {
        encode |CreateDpcon(num_priorities), frame| {
            frame.set_param_u8(0, *num_priorities);
        }
        decode_operands |frame| { Some(CreateDpcon(frame.param_u8(0))) }
        decode |response| { object_id(response) }
    }

    /// `DPCON_CMDID_DESTROY`: `struct dpcon_cmd_destroy` object id.
    DestroyDpcon(pub u32) as "destroy" of "dpcon" = CommandId::v1(0x988), Capabilities::NET_ADMIN => () {
        encode |DestroyDpcon(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDpcon(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPMCP_CMDID_CREATE` (`DPMCP_CMD_V2`): `struct dpmcp_cmd_create` with
    /// `DPMCP_GET_PORTAL_ID_FROM_POOL` (`fsl_dpmcp.h`); reads back the new id.
    /// Omitted: explicit portal id, `options`.
    CreateDpmcp as "create" of "dpmcp" = CommandId::versioned(0x90b, 2), Capabilities::NET_ADMIN => u32 {
        encode |_, frame| {
            // DPMCP_GET_PORTAL_ID_FROM_POOL (-1) at portal_id.
            frame.set_param_u32(0, u32::MAX);
        }
        decode_operands |_frame| { Some(Self) }
        decode |response| { object_id(response) }
    }

    /// `DPMCP_CMDID_DESTROY`: `struct dpmcp_cmd_destroy` object id.
    DestroyDpmcp(pub u32) as "destroy" of "dpmcp" = CommandId::v1(0x98b), Capabilities::NET_ADMIN => () {
        encode |DestroyDpmcp(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDpmcp(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPIO_CMDID_CREATE`: `struct dpio_cmd_create` (`fsl_dpio_cmd.h`); reads
    /// back the new id.
    CreateDpio(pub DpioCreate) as "create" of "dpio" = CommandId::v1(0x903), Capabilities::NET_ADMIN => u32 {
        encode |CreateDpio(cfg), frame| {
            frame.set_param_u8(2, cfg.channel_mode as u8);
            frame.set_param_u8(4, cfg.num_priorities);
        }
        decode_operands |frame| {
            let channel_mode = match frame.param_u8(2) {
                0 => DpioChannelMode::NoChannel,
                1 => DpioChannelMode::LocalChannel,
                _ => return None,
            };
            Some(CreateDpio(DpioCreate {
                channel_mode,
                num_priorities: frame.param_u8(4),
            }))
        }
        decode |response| { object_id(response) }
    }

    /// `DPIO_CMDID_DESTROY`: `struct dpio_cmd_destroy` object id (`fsl_dpio_cmd.h`).
    DestroyDpio(pub u32) as "destroy" of "dpio" = CommandId::v1(0x983), Capabilities::NET_ADMIN => () {
        encode |DestroyDpio(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDpio(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPMAC_CMDID_CREATE`: `struct dpmac_cmd_create` mac id
    /// (`fsl_dpmac_cmd.h`); reads back the new id. The DPL instantiates every
    /// DPC-enabled MAC, so the only banked create is the V-FLIP-DPMAC-1 probe
    /// rev1 recreate (mc-portal-backend design D8).
    CreateDpmac(pub u32) as "create" of "dpmac" = CommandId::v1(0x90c), Capabilities::NET_ADMIN => u32 {
        encode |CreateDpmac(mac_id), frame| {
            frame.set_param_u32(0, *mac_id);
        }
        decode_operands |frame| { Some(CreateDpmac(frame.param_u32(0))) }
        decode |response| { object_id(response) }
    }

    /// `DPMAC_CMDID_DESTROY`: `struct dpmac_cmd_destroy` object id (`fsl_dpmac_cmd.h`).
    DestroyDpmac(pub u32) as "destroy" of "dpmac" = CommandId::v1(0x98c), Capabilities::NET_ADMIN => () {
        encode |DestroyDpmac(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDpmac(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPNI_CMDID_CREATE` (`DPNI_CMD_V7`): `struct dpni_cmd_create`
    /// (`fsl_dpni_cmd.h`); reads back the new id.
    CreateDpni(pub DpniCreate) as "create" of "dpni" = CommandId::versioned(0x901, 7), Capabilities::NET_ADMIN => u32 {
        encode |CreateDpni(cfg), frame| {
            frame.set_param_u32(0, cfg.options);
            frame.set_param_u8(4, cfg.num_queues);
            frame.set_param_u8(5, cfg.num_tcs);
            frame.set_param_u8(6, cfg.mac_filter_entries);
            frame.set_param_u8(7, cfg.num_ceetm_ch);
            frame.set_param_u8(8, cfg.vlan_filter_entries);
            frame.set_param_u8(10, cfg.qos_entries);
            frame.set_param_u16(12, cfg.fs_entries);
            frame.set_param_u8(16, cfg.num_cgs);
            // Unaligned: the struct sits under `#pragma pack(push, 1)` (`fsl_dpni_cmd.h`:82).
            frame.set_param_u16(17, cfg.num_opr);
            frame.set_param_u8(19, cfg.dist_key_size);
        }
        decode_operands |frame| {
            Some(CreateDpni(DpniCreate {
                options: frame.param_u32(0),
                num_queues: frame.param_u8(4),
                num_tcs: frame.param_u8(5),
                mac_filter_entries: frame.param_u8(6),
                num_ceetm_ch: frame.param_u8(7),
                vlan_filter_entries: frame.param_u8(8),
                qos_entries: frame.param_u8(10),
                fs_entries: frame.param_u16(12),
                num_cgs: frame.param_u8(16),
                num_opr: frame.param_u16(17),
                dist_key_size: frame.param_u8(19),
            }))
        }
        decode |response| { object_id(response) }
    }

    /// `DPNI_CMDID_DESTROY`: `struct dpni_cmd_destroy` object id.
    DestroyDpni(pub u32) as "destroy" of "dpni" = CommandId::v1(0x981), Capabilities::NET_ADMIN => () {
        encode |DestroyDpni(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDpni(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPSW_CMDID_CREATE` (`DPSW_CMD_V3`): `struct dpsw_cmd_create`
    /// (`fsl_dpsw_cmd.h`); reads back the new id.
    CreateDpsw(pub DpswCreate) as "create" of "dpsw" = CommandId::versioned(0x902, 3), Capabilities::NET_ADMIN => u32 {
        encode |CreateDpsw(cfg), frame| {
            frame.set_param_u16(0, cfg.num_ifs);
            frame.set_param_u8(2, cfg.max_fdbs);
            // DPSW_COMPONENT_TYPE_SIZE 4 (fsl_dpsw_cmd.h:85).
            frame.set_param_u8(4, cfg.component_type & 0xf);
            // DPSW_FLOODING_CFG_SHIFT 0, DPSW_BROADCAST_CFG_SHIFT 4 (fsl_dpsw_cmd.h).
            frame.set_param_u8(5, cfg.flooding as u8 | (cfg.broadcast as u8) << 4);
            frame.set_param_u16(8, cfg.max_vlans);
            frame.set_param_u16(10, cfg.max_fdb_entries);
            frame.set_param_u16(12, cfg.fdb_aging_time);
            frame.set_param_u16(14, cfg.max_fdb_mc_groups);
            for (at, byte) in cfg.options.to_le_bytes().into_iter().enumerate() {
                frame.set_param_u8(16 + at, byte);
            }
        }
        decode_operands |frame| {
            let repl_cfg = frame.param_u8(5);
            let flooding = match repl_cfg & 0xf {
                0 => DpswFlooding::PerVlan,
                1 => DpswFlooding::PerFdb,
                _ => return None,
            };
            let broadcast = match repl_cfg >> 4 {
                0 => DpswBroadcast::PerObject,
                1 => DpswBroadcast::PerFdb,
                _ => return None,
            };
            Some(CreateDpsw(DpswCreate {
                num_ifs: frame.param_u16(0),
                max_fdbs: frame.param_u8(2),
                component_type: frame.param_u8(4) & 0xf,
                flooding,
                broadcast,
                max_vlans: frame.param_u16(8),
                max_fdb_entries: frame.param_u16(10),
                fdb_aging_time: frame.param_u16(12),
                max_fdb_mc_groups: frame.param_u16(14),
                options: u64::from_le_bytes(std::array::from_fn(|at| frame.param_u8(16 + at))),
            }))
        }
        decode |response| { object_id(response) }
    }

    /// `DPSW_CMDID_DESTROY`: `struct dpsw_cmd_destroy` object id.
    DestroyDpsw(pub u32) as "destroy" of "dpsw" = CommandId::v1(0x982), Capabilities::NET_ADMIN => () {
        encode |DestroyDpsw(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDpsw(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPDMUX_CMDID_CREATE` (`DPDMUX_CMD_V4`): `struct dpdmux_cmd_create`
    /// (`fsl_dpdmux_cmd.h`); reads back the new id.
    CreateDpdmux(pub DpdmuxCreate) as "create" of "dpdmux" = CommandId::versioned(0x906, 4), Capabilities::NET_ADMIN => u32 {
        encode |CreateDpdmux(cfg), frame| {
            frame.set_param_u8(0, cfg.method as u8);
            frame.set_param_u16(2, cfg.num_ifs);
            frame.set_param_u16(4, cfg.default_if);
            frame.set_param_u16(8, cfg.max_dmat_entries);
            frame.set_param_u16(10, cfg.max_mc_groups);
            set_bytes(frame, 16, &cfg.options.to_le_bytes());
        }
        decode_operands |frame| {
            let method = match frame.param_u8(0) {
                0 => DpdmuxMethod::None,
                1 => DpdmuxMethod::CVlanMac,
                2 => DpdmuxMethod::Mac,
                3 => DpdmuxMethod::CVlan,
                4 => DpdmuxMethod::SVlan,
                5 => DpdmuxMethod::Custom,
                _ => return None,
            };
            Some(CreateDpdmux(DpdmuxCreate {
                method,
                num_ifs: frame.param_u16(2),
                default_if: frame.param_u16(4),
                max_dmat_entries: frame.param_u16(8),
                max_mc_groups: frame.param_u16(10),
                options: u64::from_le_bytes(core::array::from_fn(|at| frame.param_u8(16 + at))),
            }))
        }
        decode |response| { object_id(response) }
    }

    /// `DPDMUX_CMDID_DESTROY`: `struct dpdmux_cmd_destroy` object id.
    DestroyDpdmux(pub u32) as "destroy" of "dpdmux" = CommandId::v1(0x986), Capabilities::NET_ADMIN => () {
        encode |DestroyDpdmux(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDpdmux(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPSECI_CMDID_CREATE` (`DPSECI_CMD_V3`): `struct dpseci_cmd_create`
    /// (`fsl_dpseci_cmd.h`); reads back the new id.
    CreateDpseci(pub DpseciCreate) as "create" of "dpseci" = CommandId::versioned(0x909, 3), Capabilities::NET_ADMIN => u32 {
        encode |CreateDpseci(cfg), frame| {
            set_bytes(frame, 0, &cfg.priorities);
            frame.set_param_u8(8, cfg.num_tx_queues);
            frame.set_param_u8(9, cfg.num_rx_queues);
            frame.set_param_u32(16, cfg.options);
            set_bytes(frame, 24, &cfg.priorities2);
        }
        decode_operands |frame| {
            Some(CreateDpseci(DpseciCreate {
                priorities: core::array::from_fn(|at| frame.param_u8(at)),
                num_tx_queues: frame.param_u8(8),
                num_rx_queues: frame.param_u8(9),
                options: frame.param_u32(16),
                priorities2: core::array::from_fn(|at| frame.param_u8(24 + at)),
            }))
        }
        decode |response| { object_id(response) }
    }

    /// `DPSECI_CMDID_DESTROY`: `struct dpseci_cmd_destroy` object id.
    DestroyDpseci(pub u32) as "destroy" of "dpseci" = CommandId::v1(0x989), Capabilities::NET_ADMIN => () {
        encode |DestroyDpseci(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDpseci(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPAIOP_CMDID_CREATE`: `struct dpaiop_cmd_create` (`fsl_dpaiop_cmd.h`);
    /// reads back the new id.
    CreateDpaiop(pub DpaiopCreate) as "create" of "dpaiop" = CommandId::v1(0x90a), Capabilities::NET_ADMIN => u32 {
        encode |CreateDpaiop(cfg), frame| {
            frame.set_param_u32(0, cfg.aiop_id);
            frame.set_param_u32(4, cfg.aiop_container_id);
        }
        decode_operands |frame| {
            Some(CreateDpaiop(DpaiopCreate {
                aiop_id: frame.param_u32(0),
                aiop_container_id: frame.param_u32(4),
            }))
        }
        decode |response| { object_id(response) }
    }

    /// `DPAIOP_CMDID_DESTROY`: `struct dpaiop_cmd_destroy` object id.
    DestroyDpaiop(pub u32) as "destroy" of "dpaiop" = CommandId::v1(0x98a), Capabilities::NET_ADMIN => () {
        encode |DestroyDpaiop(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDpaiop(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPCI_CMDID_CREATE` (`DPCI_CMD_V2`): `struct dpci_cmd_create`
    /// (`fsl_dpci_cmd.h`); reads back the new id.
    CreateDpci(pub DpciCreate) as "create" of "dpci" = CommandId::versioned(0x907, 2), Capabilities::NET_ADMIN => u32 {
        encode |CreateDpci(cfg), frame| {
            frame.set_param_u8(0, cfg.num_of_priorities);
            frame.set_param_u32(16, cfg.options);
        }
        decode_operands |frame| {
            Some(CreateDpci(DpciCreate {
                num_of_priorities: frame.param_u8(0),
                options: frame.param_u32(16),
            }))
        }
        decode |response| { object_id(response) }
    }

    /// `DPCI_CMDID_DESTROY`: `struct dpci_cmd_destroy` object id.
    DestroyDpci(pub u32) as "destroy" of "dpci" = CommandId::v1(0x987), Capabilities::NET_ADMIN => () {
        encode |DestroyDpci(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDpci(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPDCEI_CMDID_CREATE`: `struct dpdcei_cmd_create` (`fsl_dpdcei_cmd.h`);
    /// reads back the new id.
    CreateDpdcei(pub DpdceiCreate) as "create" of "dpdcei" = CommandId::v1(0x90d), Capabilities::NET_ADMIN => u32 {
        encode |CreateDpdcei(cfg), frame| {
            frame.set_param_u8(1, cfg.engine);
            frame.set_param_u8(2, cfg.priority);
        }
        decode_operands |frame| {
            Some(CreateDpdcei(DpdceiCreate {
                engine: frame.param_u8(1),
                priority: frame.param_u8(2),
            }))
        }
        decode |response| { object_id(response) }
    }

    /// `DPDCEI_CMDID_DESTROY`: `struct dpdcei_cmd_destroy` object id.
    DestroyDpdcei(pub u32) as "destroy" of "dpdcei" = CommandId::v1(0x98d), Capabilities::NET_ADMIN => () {
        encode |DestroyDpdcei(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDpdcei(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPDMAI_CMDID_CREATE` (`DPDMAI_CMD_V3`): `struct dpdmai_cmd_create`
    /// (`fsl_dpdmai_cmd.h`); reads back the new id.
    CreateDpdmai(pub DpdmaiCreate) as "create" of "dpdmai" = CommandId::versioned(0x90e, 3), Capabilities::NET_ADMIN => u32 {
        encode |CreateDpdmai(cfg), frame| {
            frame.set_param_u8(0, cfg.num_queues);
            set_bytes(frame, 1, &cfg.priorities);
            frame.set_param_u32(4, cfg.options);
        }
        decode_operands |frame| {
            Some(CreateDpdmai(DpdmaiCreate {
                num_queues: frame.param_u8(0),
                priorities: [frame.param_u8(1), frame.param_u8(2)],
                options: frame.param_u32(4),
            }))
        }
        decode |response| { object_id(response) }
    }

    /// `DPDMAI_CMDID_DESTROY`: `struct dpdmai_cmd_destroy` object id.
    DestroyDpdmai(pub u32) as "destroy" of "dpdmai" = CommandId::v1(0x98e), Capabilities::NET_ADMIN => () {
        encode |DestroyDpdmai(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDpdmai(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPRTC_CMDID_CREATE`, no operands (`fsl_dprtc_cmd.h`; `dprtc_create_v10`
    /// sends none); reads back the new id.
    CreateDprtc as "create" of "dprtc" = CommandId::v1(0x910), Capabilities::NET_ADMIN => u32 {
        encode |_, _frame| {}
        decode_operands |_frame| { Some(Self) }
        decode |response| { object_id(response) }
    }

    /// `DPRTC_CMDID_DESTROY`: `struct dprtc_cmd_destroy` object id.
    DestroyDprtc(pub u32) as "destroy" of "dprtc" = CommandId::v1(0x990), Capabilities::NET_ADMIN => () {
        encode |DestroyDprtc(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDprtc(frame.param_u32(0))) }
        decode |_response| {}
    }

    /// `DPDBG_CMDID_CREATE`: `struct dpdbg_cmd_create` (`fsl_dpdbg_cmd.h`);
    /// reads back the new id.
    CreateDpdbg(pub DpdbgCreate) as "create" of "dpdbg" = CommandId::v1(0x90f), Capabilities::NET_ADMIN => u32 {
        encode |CreateDpdbg(cfg), frame| {
            frame.set_param_u32(0, cfg.dpdbg_id);
            frame.set_param_u32(4, cfg.dpdbg_container_id);
        }
        decode_operands |frame| {
            Some(CreateDpdbg(DpdbgCreate {
                dpdbg_id: frame.param_u32(0),
                dpdbg_container_id: frame.param_u32(4),
            }))
        }
        decode |response| { object_id(response) }
    }

    /// `DPDBG_CMDID_DESTROY`: `struct dpdbg_cmd_destroy` object id.
    DestroyDpdbg(pub u32) as "destroy" of "dpdbg" = CommandId::v1(0x98f), Capabilities::NET_ADMIN => () {
        encode |DestroyDpdbg(id), frame| {
            frame.set_param_u32(0, *id);
        }
        decode_operands |frame| { Some(DestroyDpdbg(frame.param_u32(0))) }
        decode |_response| {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::frame::STATUS_OK;
    use crate::core::handle::{Carrier, Handle};
    use crate::core::portal::TransportRefusal;
    use crate::core::verb::{Verb, answer_with, encoded};

    /// Records every sent frame and answers each one OK under `token`.
    struct Recorder {
        token: u16,
        sent: Vec<Frame>,
    }

    impl Carrier for Recorder {
        fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
            self.sent.push(frame);
            Ok(ResponseFrame::new(STATUS_OK, self.token))
        }
    }

    /// The header token of a captured command frame.
    fn token_of(captured: &[u8; 64]) -> u16 {
        u16::from_le_bytes([captured[4], captured[5]])
    }

    /// Open dprc `id` under `token`, run `send` on the handle, close, and
    /// return every frame the handle sent.
    fn session(
        id: u32,
        token: u16,
        send: impl FnOnce(&mut Handle<Dprc>, &mut Recorder),
    ) -> Vec<Frame> {
        let mut recorder = Recorder {
            token,
            sent: Vec::new(),
        };
        let mut handle = Handle::<Dprc>::open(&mut recorder, id).unwrap().unwrap();
        send(&mut handle, &mut recorder);
        handle.close(&mut recorder).unwrap().unwrap();
        recorder.sent
    }

    /// The frame `verb` sends inside a dprc session under `token`.
    fn sent<C: Verb<Family = Dprc> + core::fmt::Debug + PartialEq>(token: u16, verb: C) -> Frame {
        let frame = session(1, token, |handle, recorder| {
            handle.send(recorder, verb).unwrap().unwrap();
        })[1];
        // The inverse, pinned against the same bytes the fixture pins the
        // encode to (bead dpaa2-controlplane-lah.21).
        assert_eq!(C::decode_operands(&frame), Some(verb));
        frame
    }

    /// A fixture's verb, sent under the token the fixture's capture names.
    type Send = fn(u16) -> Frame;

    /// A create verb's decode.
    type Decode = fn(&ResponseFrame) -> u32;

    fn ep(object: ObjectType, id: u32, interface: u16) -> Endpoint {
        Endpoint {
            object,
            id,
            interface,
        }
    }

    fn label(text: &str) -> Label {
        text.parse::<Label>().unwrap()
    }

    // Each fixture names its capture by evidence id `<suite>/<stem>@L<line>`.
    #[test]
    fn open_matches_the_captured_frames() {
        let fixtures: [(&str, [u8; 64]); 3] = [
            (
                "V-DPDMUX-4/capture-00-selftest@L4",
                [
                    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x51, 0x80, 0x01, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1018",
                [
                    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x51, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L12760",
                [
                    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x51, 0x80, 0x02, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
        ];
        for (at, captured) in fixtures {
            let id = u32::from_le_bytes([captured[8], captured[9], captured[10], captured[11]]);
            assert_eq!(session(id, 0, |_, _| {})[0].0, captured, "{at}");
        }
    }

    #[test]
    fn close_matches_the_captured_frames() {
        let fixtures: [(&str, [u8; 64]); 3] = [
            (
                "V-DPDMUX-4/capture-00-selftest@L202",
                [
                    0x00, 0x00, 0x01, 0x00, 0xe6, 0x00, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L202",
                [
                    0x00, 0x00, 0x01, 0x00, 0xc3, 0x00, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L284",
                [
                    0x00, 0x00, 0x01, 0x00, 0x93, 0x00, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
            ),
        ];
        for (at, captured) in fixtures {
            assert_eq!(
                session(1, token_of(&captured), |_, _| {})[1].0,
                captured,
                "{at}"
            );
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)] // one row per captured fixture
    fn token_scoped_verbs_match_the_captured_frames() {
        let fixtures: &[(&str, [u8; 64], Send)] = &[
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L12762",
                [
                    0x00, 0x00, 0x01, 0x00, 0x3a, 0x01, 0x41, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetAttributes),
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L13328",
                [
                    0x00, 0x00, 0x01, 0x00, 0x99, 0x02, 0x41, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetAttributes),
            ),
            (
                "V-DPDMUX-4/capture-00-selftest@L6",
                [
                    0x00, 0x00, 0x01, 0x00, 0xe6, 0x00, 0x91, 0x15, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetObjCount),
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L6",
                [
                    0x00, 0x00, 0x01, 0x00, 0xc3, 0x00, 0x91, 0x15, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetObjCount),
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1020",
                [
                    0x00, 0x00, 0x01, 0x00, 0x21, 0x00, 0xa1, 0x16, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetPoolCount),
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L3208",
                [
                    0x00, 0x00, 0x01, 0x00, 0x85, 0x02, 0xa1, 0x16, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetPoolCount),
            ),
            (
                "V-DPDMUX-4/capture-00-selftest@L8",
                [
                    0x00, 0x00, 0x01, 0x00, 0xe6, 0x00, 0xa1, 0x15, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetObj(0)),
            ),
            (
                "V-DPDMUX-4/capture-00-selftest@L22",
                [
                    0x00, 0x00, 0x01, 0x00, 0xe6, 0x00, 0xa1, 0x15, 0x07, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetObj(7)),
            ),
            (
                "V-DPDMUX-4/capture-00-selftest@L90",
                [
                    0x00, 0x00, 0x01, 0x00, 0xe6, 0x00, 0xa1, 0x15, 0x29, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetObj(41)),
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1022",
                [
                    0x00, 0x00, 0x01, 0x00, 0x21, 0x00, 0x91, 0x16, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetPool(0)),
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1026",
                [
                    0x00, 0x00, 0x01, 0x00, 0x21, 0x00, 0x91, 0x16, 0x01, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetPool(1)),
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1024",
                [
                    0x00, 0x00, 0x01, 0x00, 0x21, 0x00, 0xb1, 0x15, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x62, 0x70, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetResCount("bp".parse::<ResourceType>().unwrap())),
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1028",
                [
                    0x00, 0x00, 0x01, 0x00, 0x21, 0x00, 0xb1, 0x15, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x63, 0x71, 0x63, 0x68, 0x2e, 0x63, 0x74, 0x6d, 0x30, 0x2e,
                    0x69, 0x6e, 0x73, 0x31, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        GetResCount("cqch.ctm0.ins1".parse::<ResourceType>().unwrap()),
                    )
                },
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1124",
                [
                    0x00, 0x00, 0x01, 0x00, 0x21, 0x00, 0xb1, 0x15, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x73, 0x77, 0x70, 0x63, 0x68, 0x2e, 0x32, 0x77, 0x71, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetResCount("swpch.2wq".parse::<ResourceType>().unwrap())),
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L224",
                [
                    0x00, 0x00, 0x01, 0x00, 0x93, 0x00, 0xc1, 0x16, 0x11, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x64, 0x70, 0x6d, 0x61, 0x63, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetConnection(ep(ObjectType::Dpmac, 17, 0))),
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1356",
                [
                    0x00, 0x00, 0x01, 0x00, 0x87, 0x01, 0xc1, 0x16, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x64, 0x70, 0x6e, 0x69, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetConnection(ep(ObjectType::Dpni, 0, 0))),
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2792",
                [
                    0x00, 0x00, 0x01, 0x00, 0x7f, 0x01, 0xc1, 0x16, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x64, 0x70, 0x64, 0x6d, 0x75, 0x78, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetConnection(ep(ObjectType::Dpdmux, 0, 0))),
            ),
            (
                "V-DPSW-2/capture-03-DPSW-I3-I9--pre-bind-dpsw-info--reset-scope-BEFORE----bou@L228",
                [
                    0x00, 0x00, 0x01, 0x00, 0xbf, 0x02, 0xc1, 0x16, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x64, 0x70, 0x73, 0x77, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, GetConnection(ep(ObjectType::Dpsw, 0, 0))),
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L5442",
                [
                    0x00, 0x00, 0x01, 0x00, 0xa7, 0x01, 0x71, 0x15, 0x01, 0x00, 0x00, 0x00, 0x05,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x35, 0x00, 0x00, 0x00, 0x64, 0x70,
                    0x6d, 0x63, 0x70, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, Assign(1, ObjectType::Dpmcp, 53, true)),
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L14290",
                [
                    0x00, 0x00, 0x01, 0x00, 0x2d, 0x03, 0x71, 0x15, 0x02, 0x00, 0x00, 0x00, 0x05,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x64, 0x70,
                    0x6e, 0x69, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, Assign(2, ObjectType::Dpni, 1, true)),
            ),
            (
                "V-DPDMUX-4/capture-06-step-7-typed-teardown@L10038",
                [
                    0x00, 0x00, 0x01, 0x00, 0x5d, 0x02, 0x71, 0x15, 0x02, 0x00, 0x00, 0x00, 0x01,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20, 0x00, 0x00, 0x00, 0x64, 0x70,
                    0x63, 0x6f, 0x6e, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, Assign(2, ObjectType::Dpcon, 32, false)),
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L18708",
                [
                    0x00, 0x00, 0x01, 0x00, 0xc8, 0x01, 0x71, 0x16, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x64, 0x70,
                    0x64, 0x6d, 0x75, 0x78, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x64, 0x70, 0x6d, 0x61,
                    0x63, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        Connect(ep(ObjectType::Dpdmux, 0, 0), ep(ObjectType::Dpmac, 7, 0)),
                    )
                },
            ),
            (
                "V-DPSW-5/capture-02-step-1-flat-converge@L5940",
                [
                    0x00, 0x00, 0x01, 0x00, 0x75, 0x01, 0x71, 0x16, 0x01, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x64, 0x70,
                    0x6e, 0x69, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x64, 0x70, 0x6d, 0x61,
                    0x63, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        Connect(ep(ObjectType::Dpni, 1, 0), ep(ObjectType::Dpmac, 7, 0)),
                    )
                },
            ),
            (
                "V-DPSW-5/capture-04-step-3-switched-converge@L21462",
                [
                    0x00, 0x00, 0x01, 0x00, 0xb3, 0x00, 0x71, 0x16, 0x00, 0x00, 0x00, 0x00, 0x01,
                    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x64, 0x70,
                    0x73, 0x77, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x64, 0x70, 0x6e, 0x69,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        Connect(ep(ObjectType::Dpsw, 0, 1), ep(ObjectType::Dpni, 2, 0)),
                    )
                },
            ),
            (
                "V-DPSW-5/capture-04-step-3-switched-converge@L21362",
                [
                    0x00, 0x00, 0x01, 0x00, 0x21, 0x00, 0x81, 0x16, 0x01, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x64, 0x70, 0x6e, 0x69, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, Disconnect(ep(ObjectType::Dpni, 1, 0))),
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L12210",
                [
                    0x00, 0x00, 0x01, 0x00, 0xbf, 0x01, 0x12, 0x15, 0x47, 0x00, 0x00, 0x00, 0xff,
                    0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0x72, 0x65,
                    0x6d, 0x6f, 0x74, 0x65, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, CreateContainer(0x47, Some(label("remote")))),
            ),
            (
                "V-DPSW-5/capture-02-step-1-flat-converge@L4340",
                [
                    0x00, 0x00, 0x01, 0x00, 0x63, 0x01, 0x12, 0x15, 0x47, 0x00, 0x00, 0x00, 0xff,
                    0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0x65, 0x64,
                    0x67, 0x65, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, CreateContainer(0x47, Some(label("edge")))),
            ),
            (
                "V-DPDMUX-4/capture-06-step-7-typed-teardown@L10332",
                [
                    0x00, 0x00, 0x01, 0x00, 0xd6, 0x03, 0x21, 0x15, 0x02, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyContainer(2)),
            ),
            (
                "V-DPSW-2/capture-09-teardown--label-scoped--judged---allocator-unbind---unplu@L1966",
                [
                    0x00, 0x00, 0x01, 0x00, 0x8c, 0x01, 0x21, 0x15, 0x02, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyContainer(2)),
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L6608",
                [
                    0x00, 0x00, 0x01, 0x00, 0x14, 0x02, 0x41, 0x90, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, CreateDpbp),
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L14632",
                [
                    0x00, 0x00, 0x01, 0x00, 0x79, 0x01, 0x41, 0x90, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, CreateDpbp),
            ),
            (
                "V-DPSW-2/capture-09-teardown--label-scoped--judged---allocator-unbind---unplu@L756",
                [
                    0x00, 0x00, 0x01, 0x00, 0x33, 0x00, 0x41, 0x98, 0x01, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpbp(1)),
            ),
            (
                "V-DPSW-2/capture-09-teardown--label-scoped--judged---allocator-unbind---unplu@L994",
                [
                    0x00, 0x00, 0x01, 0x00, 0xaa, 0x02, 0x41, 0x98, 0x02, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpbp(2)),
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L6878",
                [
                    0x00, 0x00, 0x01, 0x00, 0x4a, 0x03, 0x81, 0x90, 0x02, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, CreateDpcon(2)),
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L7106",
                [
                    0x00, 0x00, 0x01, 0x00, 0x96, 0x03, 0x81, 0x90, 0x02, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, CreateDpcon(2)),
            ),
            (
                "V-DPSW-5/capture-04-step-3-switched-converge@L10102",
                [
                    0x00, 0x00, 0x01, 0x00, 0xa5, 0x02, 0x81, 0x98, 0x2f, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpcon(47)),
            ),
            (
                "V-DPSW-5/capture-04-step-3-switched-converge@L10632",
                [
                    0x00, 0x00, 0x01, 0x00, 0x89, 0x00, 0x81, 0x98, 0x2e, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpcon(46)),
            ),
            (
                "V-DPSW-5/capture-04-step-3-switched-converge@L11162",
                [
                    0x00, 0x00, 0x01, 0x00, 0x4d, 0x01, 0x81, 0x98, 0x2d, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpcon(45)),
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L5434",
                [
                    0x00, 0x00, 0x01, 0x00, 0x38, 0x01, 0xb2, 0x90, 0xff, 0xff, 0xff, 0xff, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, CreateDpmcp),
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L5486",
                [
                    0x00, 0x00, 0x01, 0x00, 0xf1, 0x03, 0xb2, 0x90, 0xff, 0xff, 0xff, 0xff, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, CreateDpmcp),
            ),
            (
                "V-DPSW-2/capture-09-teardown--label-scoped--judged---allocator-unbind---unplu@L1278",
                [
                    0x00, 0x00, 0x01, 0x00, 0x5d, 0x00, 0xb1, 0x98, 0x36, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpmcp(54)),
            ),
            (
                "V-DPSW-2/capture-09-teardown--label-scoped--judged---allocator-unbind---unplu@L1556",
                [
                    0x00, 0x00, 0x01, 0x00, 0xbe, 0x01, 0xb1, 0x98, 0x37, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpmcp(55)),
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L15644",
                [
                    0x00, 0x00, 0x01, 0x00, 0xcf, 0x03, 0x31, 0x90, 0x00, 0x00, 0x01, 0x00, 0x08,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        CreateDpio(DpioCreate {
                            channel_mode: DpioChannelMode::LocalChannel,
                            num_priorities: 8,
                        }),
                    )
                },
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L15964",
                [
                    0x00, 0x00, 0x01, 0x00, 0x72, 0x01, 0x31, 0x90, 0x00, 0x00, 0x01, 0x00, 0x08,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        CreateDpio(DpioCreate {
                            channel_mode: DpioChannelMode::LocalChannel,
                            num_priorities: 8,
                        }),
                    )
                },
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L13990",
                [
                    0x00, 0x00, 0x01, 0x00, 0x2c, 0x03, 0x17, 0x90, 0xd0, 0x03, 0x00, 0x80, 0x01,
                    0x10, 0x00, 0x01, 0x10, 0x00, 0x40, 0x00, 0x01, 0x00, 0x00, 0x00, 0x09, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        CreateDpni(DpniCreate {
                            options: 0x8000_03d0,
                            num_queues: 1,
                            num_tcs: 16,
                            mac_filter_entries: 0,
                            num_ceetm_ch: 1,
                            vlan_filter_entries: 16,
                            qos_entries: 64,
                            fs_entries: 1,
                            num_cgs: 9,
                            num_opr: 0,
                            dist_key_size: 0,
                        }),
                    )
                },
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L17214",
                [
                    0x00, 0x00, 0x01, 0x00, 0xa1, 0x03, 0x17, 0x90, 0x10, 0x00, 0x00, 0x00, 0x10,
                    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        CreateDpni(DpniCreate {
                            options: 0x10,
                            num_queues: 16,
                            num_tcs: 1,
                            mac_filter_entries: 0,
                            num_ceetm_ch: 0,
                            vlan_filter_entries: 0,
                            qos_entries: 0,
                            fs_entries: 0,
                            num_cgs: 0,
                            num_opr: 0,
                            dist_key_size: 0,
                        }),
                    )
                },
            ),
            (
                "V-DPDMUX-4/capture-06-step-7-typed-teardown@L12962",
                [
                    0x00, 0x00, 0x01, 0x00, 0x47, 0x03, 0x11, 0x98, 0x02, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpni(2)),
            ),
            (
                "V-DPSW-2/capture-02-DPSW-I3-I9-defer-face--create-the-bindable-reference-dpsw@L50",
                [
                    0x00, 0x00, 0x01, 0x00, 0xa8, 0x02, 0x23, 0x90, 0x02, 0x00, 0x00, 0x00, 0x00,
                    0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        CreateDpsw(DpswCreate {
                            num_ifs: 2,
                            max_fdbs: 0,
                            component_type: 0,
                            flooding: DpswFlooding::PerFdb,
                            broadcast: DpswBroadcast::PerFdb,
                            max_vlans: 0,
                            max_fdb_entries: 0,
                            fdb_aging_time: 0,
                            max_fdb_mc_groups: 0,
                            options: 0,
                        }),
                    )
                },
            ),
            (
                "V-DPSW-2/capture-07-FDB-budget--dpsw.md-unknown-6--create-visible-half---a-ti@L218",
                [
                    0x00, 0x00, 0x01, 0x00, 0x46, 0x03, 0x23, 0x90, 0x04, 0x00, 0x04, 0x00, 0x00,
                    0x11, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        CreateDpsw(DpswCreate {
                            num_ifs: 4,
                            max_fdbs: 4,
                            component_type: 0,
                            flooding: DpswFlooding::PerFdb,
                            broadcast: DpswBroadcast::PerFdb,
                            max_vlans: 0,
                            max_fdb_entries: 4,
                            fdb_aging_time: 0,
                            max_fdb_mc_groups: 0,
                            options: 0,
                        }),
                    )
                },
            ),
            (
                "V-DPSW-2/capture-08-FDB-budget--dpsw.md-unknown-6--bind-outcome-half---a-spli@L76",
                [
                    0x00, 0x00, 0x01, 0x00, 0xa0, 0x01, 0x23, 0x90, 0x04, 0x00, 0x04, 0x00, 0x00,
                    0x11, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        CreateDpsw(DpswCreate {
                            num_ifs: 4,
                            max_fdbs: 4,
                            component_type: 0,
                            flooding: DpswFlooding::PerFdb,
                            broadcast: DpswBroadcast::PerFdb,
                            max_vlans: 0,
                            max_fdb_entries: 2,
                            fdb_aging_time: 0,
                            max_fdb_mc_groups: 0,
                            options: 0,
                        }),
                    )
                },
            ),
            (
                "V-DPSW-5/capture-04-step-3-switched-converge@L21370",
                [
                    0x00, 0x00, 0x01, 0x00, 0x37, 0x01, 0x23, 0x90, 0x02, 0x00, 0x02, 0x00, 0x00,
                    0x11, 0x00, 0x00, 0x10, 0x00, 0x00, 0x02, 0x2c, 0x01, 0x20, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        CreateDpsw(DpswCreate {
                            num_ifs: 2,
                            max_fdbs: 2,
                            component_type: 0,
                            flooding: DpswFlooding::PerFdb,
                            broadcast: DpswBroadcast::PerFdb,
                            max_vlans: 16,
                            max_fdb_entries: 512,
                            fdb_aging_time: 300,
                            max_fdb_mc_groups: 32,
                            options: 0,
                        }),
                    )
                },
            ),
            (
                "V-DPSW-2/capture-09-teardown--label-scoped--judged---allocator-unbind---unplu@L258",
                [
                    0x00, 0x00, 0x01, 0x00, 0xab, 0x03, 0x21, 0x98, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpsw(0)),
            ),
            (
                "V-DPSW-2/capture-09-teardown--label-scoped--judged---allocator-unbind---unplu@L512",
                [
                    0x00, 0x00, 0x01, 0x00, 0x52, 0x03, 0x21, 0x98, 0x02, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpsw(2)),
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L18680",
                [
                    0x00, 0x00, 0x01, 0x00, 0xf1, 0x03, 0x64, 0x90, 0x02, 0x00, 0x02, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x40, 0x00, 0x20, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        CreateDpdmux(DpdmuxCreate {
                            method: DpdmuxMethod::Mac,
                            num_ifs: 2,
                            default_if: 0,
                            max_dmat_entries: 64,
                            max_mc_groups: 32,
                            options: 2,
                        }),
                    )
                },
            ),
            (
                "V-DPDMUX-4/capture-06-step-7-typed-teardown@L10916",
                [
                    0x00, 0x00, 0x01, 0x00, 0xff, 0x02, 0x61, 0x98, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpdmux(0)),
            ),
            (
                "V-HARVEST-1/capture-phase-3-dprc-wiring@L72",
                [
                    0x00, 0x00, 0x01, 0x00, 0xa1, 0x02, 0x81, 0x15, 0x02, 0x00, 0x00, 0x00, 0x01,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x64, 0x70,
                    0x62, 0x70, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, Unassign(2, ObjectType::Dpbp, 1)),
            ),
            (
                "V-HARVEST-1/capture-phase-3-dprc-wiring@L452",
                [
                    0x00, 0x00, 0x01, 0x00, 0x02, 0x01, 0x81, 0x15, 0x02, 0x00, 0x00, 0x00, 0x01,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x64, 0x70,
                    0x62, 0x70, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, Unassign(2, ObjectType::Dpbp, 1)),
            ),
            (
                "V-HARVEST-1/capture-phase-3-dprc-wiring@L822",
                [
                    0x00, 0x00, 0x01, 0x00, 0x1c, 0x01, 0x81, 0x15, 0x02, 0x00, 0x00, 0x00, 0x01,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x64, 0x70,
                    0x62, 0x70, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, Unassign(2, ObjectType::Dpbp, 1)),
            ),
            (
                "V-HARVEST-1/capture-phase-4-dpio-dpseci@L342",
                [
                    0x00, 0x00, 0x01, 0x00, 0x2c, 0x03, 0x31, 0x98, 0x10, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpio(16)),
            ),
            (
                "V-HARVEST-1/capture-phase-4-dpio-dpseci@L698",
                [
                    0x00, 0x00, 0x01, 0x00, 0xdc, 0x00, 0x31, 0x98, 0x11, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpio(17)),
            ),
            (
                "V-HARVEST-1/capture-phase-4-dpio-dpseci@L1042",
                [
                    0x00, 0x00, 0x01, 0x00, 0x48, 0x00, 0x31, 0x98, 0x12, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpio(18)),
            ),
            (
                "V-HARVEST-1/capture-phase-4-dpio-dpseci@L14",
                [
                    0x00, 0x00, 0x01, 0x00, 0xe1, 0x00, 0x93, 0x90, 0x02, 0x04, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x02, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        CreateDpseci(DpseciCreate {
                            priorities: [2, 4, 0, 0, 0, 0, 0, 0],
                            num_tx_queues: 2,
                            num_rx_queues: 2,
                            options: 0,
                            priorities2: [0; 8],
                        }),
                    )
                },
            ),
            (
                "V-HARVEST-1/capture-phase-4-dpio-dpseci@L30",
                [
                    0x00, 0x00, 0x01, 0x00, 0x9b, 0x00, 0x93, 0x90, 0x02, 0x04, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x02, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        CreateDpseci(DpseciCreate {
                            priorities: [2, 4, 0, 0, 0, 0, 0, 0],
                            num_tx_queues: 2,
                            num_rx_queues: 2,
                            options: 0,
                            priorities2: [0; 8],
                        }),
                    )
                },
            ),
            (
                "V-HARVEST-1/capture-phase-4-dpio-dpseci@L46",
                [
                    0x00, 0x00, 0x01, 0x00, 0x26, 0x01, 0x93, 0x90, 0x02, 0x04, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x02, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| {
                    sent(
                        t,
                        CreateDpseci(DpseciCreate {
                            priorities: [2, 4, 0, 0, 0, 0, 0, 0],
                            num_tx_queues: 2,
                            num_rx_queues: 2,
                            options: 0,
                            priorities2: [0; 8],
                        }),
                    )
                },
            ),
            (
                "V-HARVEST-1/capture-phase-4-dpio-dpseci@L410",
                [
                    0x00, 0x00, 0x01, 0x00, 0x61, 0x01, 0x91, 0x98, 0x01, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpseci(1)),
            ),
            (
                "V-HARVEST-1/capture-phase-4-dpio-dpseci@L762",
                [
                    0x00, 0x00, 0x01, 0x00, 0x62, 0x02, 0x91, 0x98, 0x02, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpseci(2)),
            ),
            (
                "V-HARVEST-1/capture-phase-4-dpio-dpseci@L1102",
                [
                    0x00, 0x00, 0x01, 0x00, 0x6d, 0x02, 0x91, 0x98, 0x03, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpseci(3)),
            ),
        ];
        for (at, captured, send) in fixtures {
            assert_eq!(send(token_of(captured)).0, *captured, "{at}");
        }
    }

    // Label-field mask rule: restool copies all 16 bytes of its label and type
    // buffers, so captured frames carry stack garbage past each NUL. The board
    // accepted 108 distinct garbage tails, so the firmware reads to the NUL;
    // a fixture compares through each NUL and our tail must be all zeros.
    #[test]
    fn set_obj_label_matches_the_captured_frames_under_the_label_field_mask() {
        let fixtures: [(&str, [u8; 64], Send); 3] = [
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L5478",
                [
                    0x00, 0x00, 0x01, 0x00, 0xbf, 0x00, 0x11, 0x16, 0x35, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x6b, 0x65, 0x72, 0x6e, 0x65, 0x6c, 0x00, 0x53, 0x55, 0x44,
                    0x4f, 0x5f, 0x47, 0x49, 0x44, 0x3d, 0x64, 0x70, 0x6d, 0x63, 0x70, 0x00, 0x00,
                    0x00, 0xe0, 0xc0, 0xdb, 0xd3, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, SetObjLabel(ObjectType::Dpmcp, 53, label("kernel"))),
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L18700",
                [
                    0x00, 0x00, 0x01, 0x00, 0x15, 0x02, 0x11, 0x16, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x77, 0x61, 0x6e, 0x00, 0x53, 0x55, 0x44, 0x4f, 0x5f, 0x47,
                    0x49, 0x44, 0x3d, 0x31, 0x30, 0x30, 0x64, 0x70, 0x64, 0x6d, 0x75, 0x78, 0x00,
                    0x00, 0xb0, 0x26, 0x81, 0xf0, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, SetObjLabel(ObjectType::Dpdmux, 0, label("wan"))),
            ),
            (
                "V-DPSW-2/capture-01-create---label-scratch-child-dprc-as-vdpsw2@L212",
                [
                    0x00, 0x00, 0x01, 0x00, 0x3a, 0x01, 0x11, 0x16, 0x02, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x76, 0x64, 0x70, 0x73, 0x77, 0x32, 0x00, 0x53, 0x55, 0x44,
                    0x4f, 0x5f, 0x47, 0x49, 0x44, 0x3d, 0x64, 0x70, 0x72, 0x63, 0x00, 0xaa, 0x00,
                    0x00, 0x50, 0xae, 0xe5, 0xcc, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, SetObjLabel(ObjectType::Dprc, 2, label("vdpsw2"))),
            ),
        ];
        // struct dprc_cmd_set_obj_label: label at params 8, obj_type at params 24.
        let fields = [16..32, 32..48];
        for (at, captured, send) in fixtures {
            let sent = send(token_of(&captured)).0;
            let mut masked = captured;
            for field in fields.clone() {
                let nul = field.start
                    + captured[field.clone()]
                        .iter()
                        .position(|&b| b == 0)
                        .unwrap();
                assert!(sent[nul..field.end].iter().all(|&b| b == 0), "{at}");
                masked[nul..field.end].fill(0);
            }
            assert_eq!(sent, masked, "{at}");
        }
    }

    #[test]
    fn set_locked_matches_the_header_layout() {
        // No banked capture carries 0x16b1; layout-backed until harvested (precedent: bead dpaa2-controlplane-vum).
        let layout: [u8; 64] = [
            0x00, 0x00, 0x01, 0x00, 0x3a, 0x01, 0xb1, 0x16, 0x01, 0x00, 0x00, 0x00, 0x02, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        assert_eq!(sent(token_of(&layout), SetLocked(2, true)).0, layout);
    }

    #[test]
    fn get_res_ids_matches_the_header_layout() {
        // No banked capture carries 0x15c1; layout-backed by ruling until a sitting
        // banks one (bead dpaa2-controlplane-lah.28.6): status 1 at params byte 5 bits
        // 2-7, base 0x10 at 8, last 0x1f at 12, type at 16 (`fsl_dprc_cmd.h`:191).
        let layout: [u8; 64] = [
            0x00, 0x00, 0x01, 0x00, 0x3a, 0x01, 0xc1, 0x15, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04,
            0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x00, 0x62, 0x70, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        let range = DprcResIdsRange {
            iter_status: 1,
            base_id: 0x10,
            last_id: 0x1f,
        };
        let bp = "bp".parse::<ResourceType>().unwrap();
        assert_eq!(sent(token_of(&layout), GetResIds(bp, range)).0, layout);
        // The seventh status bit rides params byte 6 bit 0 (`fsl_dprc_cmd.h`:188-189).
        let high = DprcResIdsRange {
            iter_status: 0x41,
            ..range
        };
        let frame = sent(token_of(&layout), GetResIds(bp, high));
        assert_eq!((frame.param_u8(5), frame.param_u8(6)), (0x04, 0x01));
    }

    #[test]
    fn get_res_ids_decodes_the_header_cursor() {
        // `struct dprc_rsp_get_res_ids` (`restool/mc_v10/fsl_dprc_cmd.h`:201): status 2
        // read over set pad bits in bytes 5-6, pad byte 7 left at the echo, base 0x20,
        // last 0x3e.
        let declared = [
            0x0b, 0xfe, 0xa5, 0x20, 0x00, 0x00, 0x00, 0x3e, 0x00, 0x00, 0x00,
        ];
        assert_eq!(
            GetResIds::decode(&answer_with(5, &declared)),
            DprcResIdsRange {
                iter_status: 2,
                base_id: 0x20,
                last_id: 0x3e,
            }
        );
    }

    #[test]
    fn create_dpni_places_the_filter_opr_and_key_operands() {
        // No banked capture sets these nonzero; offsets follow the packed
        // `struct dpni_cmd_create` (`fsl_dpni_cmd.h`:82-107) until the dpni sitting banks one.
        let frame = sent(
            1,
            CreateDpni(DpniCreate {
                options: 0,
                num_queues: 0,
                num_tcs: 0,
                mac_filter_entries: 16,
                num_ceetm_ch: 0,
                vlan_filter_entries: 0,
                qos_entries: 0,
                fs_entries: 0,
                num_cgs: 0,
                num_opr: 0x0102,
                dist_key_size: 24,
            }),
        );
        let params: Vec<u8> = (0..20).map(|at| frame.param_u8(at)).collect();
        let mut expected = [0u8; 20];
        expected[6] = 16;
        expected[17] = 0x02;
        expected[18] = 0x01;
        expected[19] = 24;
        assert_eq!(params, expected);
    }

    #[test]
    fn create_dpsw_places_the_component_type_and_options() {
        // The banked captures carry zeros here; offsets follow `struct dpsw_cmd_create`
        // (`fsl_dpsw_cmd.h`:93-112), `component_type` its low nibble (`dpsw.c`:154-156).
        let frame = sent(
            1,
            CreateDpsw(DpswCreate {
                num_ifs: 0,
                max_fdbs: 0,
                component_type: 1,
                flooding: DpswFlooding::PerVlan,
                broadcast: DpswBroadcast::PerObject,
                max_vlans: 0,
                max_fdb_entries: 0,
                fdb_aging_time: 0,
                max_fdb_mc_groups: 0,
                options: 0x0102_0304_0000_0180,
            }),
        );
        let params: Vec<u8> = (0..24).map(|at| frame.param_u8(at)).collect();
        let mut expected = [0u8; 24];
        expected[4] = 0x01;
        expected[16..].copy_from_slice(&[0x80, 0x01, 0x00, 0x00, 0x04, 0x03, 0x02, 0x01]);
        assert_eq!(params, expected);
    }

    #[test]
    fn create_dpseci_places_the_options_and_priorities2() {
        // Banked captures carry zeros here; the offsets follow `fsl_dpseci_cmd.h`:80-82.
        let frame = sent(
            1,
            CreateDpseci(DpseciCreate {
                priorities: [0; 8],
                num_tx_queues: 0,
                num_rx_queues: 0,
                options: 0x0403_0201,
                priorities2: [1, 2, 3, 4, 5, 6, 7, 8],
            }),
        );
        let params: Vec<u8> = (0..32).map(|at| frame.param_u8(at)).collect();
        let mut expected = [0u8; 32];
        expected[16..20].copy_from_slice(&[0x01, 0x02, 0x03, 0x04]);
        expected[24..32].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(params, expected);
    }

    #[test]
    fn create_dpdmux_places_the_default_if() {
        // Banked captures carry zeros here; the offset follows `fsl_dpdmux_cmd.h`:95.
        let frame = sent(
            1,
            CreateDpdmux(DpdmuxCreate {
                method: DpdmuxMethod::None,
                num_ifs: 0,
                default_if: 0x0102,
                max_dmat_entries: 0,
                max_mc_groups: 0,
                options: 0,
            }),
        );
        let params: Vec<u8> = (0..24).map(|at| frame.param_u8(at)).collect();
        let mut expected = [0u8; 24];
        expected[4..6].copy_from_slice(&[0x02, 0x01]);
        assert_eq!(params, expected);
    }

    /// Synthetic: no tier-C capture is banked yet. Each arm carries its
    /// catalogued word, places its operands at its header offsets, and decodes
    /// back to itself (through `sent`).
    #[test]
    fn tier_c_child_arms_carry_the_catalogued_words_and_layouts() {
        let fixtures: [(u16, &[u8], Frame); 12] = [
            (
                0x90a1,
                &[1, 0, 0, 0, 2, 0, 0, 0],
                sent(
                    1,
                    CreateDpaiop(DpaiopCreate {
                        aiop_id: 1,
                        aiop_container_id: 2,
                    }),
                ),
            ),
            (0x98a1, &[3, 0, 0, 0], sent(1, DestroyDpaiop(3))),
            (
                0x9072,
                &[
                    4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0,
                ],
                sent(
                    1,
                    CreateDpci(DpciCreate {
                        num_of_priorities: 4,
                        options: 0xc0,
                    }),
                ),
            ),
            (0x9871, &[5, 0, 0, 0], sent(1, DestroyDpci(5))),
            (
                0x90d1,
                &[0, 1, 8],
                sent(
                    1,
                    CreateDpdcei(DpdceiCreate {
                        engine: 1,
                        priority: 8,
                    }),
                ),
            ),
            (0x98d1, &[6, 0, 0, 0], sent(1, DestroyDpdcei(6))),
            (
                0x90e3,
                &[2, 1, 2, 0, 0x04, 0x03, 0x02, 0x01],
                sent(
                    1,
                    CreateDpdmai(DpdmaiCreate {
                        num_queues: 2,
                        priorities: [1, 2],
                        options: 0x0102_0304,
                    }),
                ),
            ),
            (0x98e1, &[7, 0, 0, 0], sent(1, DestroyDpdmai(7))),
            (0x9101, &[0, 0, 0, 0], sent(1, CreateDprtc)),
            (0x9901, &[8, 0, 0, 0], sent(1, DestroyDprtc(8))),
            (
                0x90f1,
                &[9, 0, 0, 0, 1, 0, 0, 0],
                sent(
                    1,
                    CreateDpdbg(DpdbgCreate {
                        dpdbg_id: 9,
                        dpdbg_container_id: 1,
                    }),
                ),
            ),
            (0x98f1, &[10, 0, 0, 0], sent(1, DestroyDpdbg(10))),
        ];
        for (word, params, frame) in fixtures {
            assert_eq!(frame.command_id().raw(), word, "{word:#06x}");
            let sent: Vec<u8> = (0..56).map(|at| frame.param_u8(at)).collect();
            let mut expected = [0u8; 56];
            expected[..params.len()].copy_from_slice(params);
            assert_eq!(sent, expected, "{word:#06x}");
        }
    }

    #[test]
    fn dpmac_create_and_destroy_match_the_captured_frames() {
        let fixtures: [(&str, [u8; 64], Send); 3] = [
            (
                "V-FLIP-DPMAC-1/capture-probe-recreate@L256",
                [
                    0x00, 0x00, 0x01, 0x00, 0xa6, 0x01, 0xc1, 0x90, 0x05, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, CreateDpmac(5)),
            ),
            (
                "V-FLIP-DPMAC-1/capture-probe-recreate@L264",
                [
                    0x00, 0x00, 0x01, 0x00, 0x3a, 0x01, 0xc1, 0x90, 0x0b, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, CreateDpmac(11)),
            ),
            (
                "V-FLIP-DPMAC-1/capture-probe-recreate@L248",
                [
                    0x00, 0x00, 0x01, 0x00, 0x74, 0x02, 0xc1, 0x98, 0x05, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                |t| sent(t, DestroyDpmac(5)),
            ),
        ];
        for (at, captured, send) in fixtures {
            assert_eq!(send(token_of(&captured)).0, captured, "{at}");
        }
        // The answer carries the new id, equal to the mac id.
        assert_eq!(CreateDpmac::decode(&ResponseFrame(CREATE_DPMAC_ANSWER)), 5);
    }

    /// evidence `V-FLIP-DPMAC-1/capture-probe-recreate@L257`.
    const CREATE_DPMAC_ANSWER: [u8; 64] = [
        0xf0, 0x00, 0x00, 0x00, 0xa6, 0x01, 0xc1, 0x90, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    // Under the label-field mask the empty label is the all-zero field `None` encodes (0gc).
    #[test]
    fn an_unlabeled_create_cont_matches_the_captured_frame_under_the_mask() {
        // V-DPSW-2/capture-01-create---label-scratch-child-dprc-as-vdpsw2@L6.
        let captured: [u8; 64] = [
            0x00, 0x00, 0x01, 0x00, 0xa6, 0x01, 0x12, 0x15, 0x47, 0x00, 0x00, 0x00, 0xff, 0xff,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0x00, 0x4f, 0x90, 0xc8,
            0xff, 0xff, 0x00, 0x00, 0x64, 0x70, 0x72, 0x63, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        let mut masked = captured;
        masked[24..40].fill(0);
        assert_eq!(
            sent(token_of(&captured), CreateContainer(0x47, None)).0,
            masked
        );
    }

    /// A NUL-padded 16-byte name field holding `text`.
    fn name(text: &str) -> [u8; 16] {
        let mut field = [0; 16];
        field[..text.len()].copy_from_slice(text.as_bytes());
        field
    }

    // Decode fixtures: the declared response bytes of each capture, cited by
    // the evidence id of its RSP line, sit in a 0xa5-poisoned answer.
    #[test]
    fn get_attributes_decodes_the_captured_fields() {
        // V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L12763.
        let declared = [
            0x02, 0x00, 0x00, 0x00, 0x18, 0x00, 0x00, 0x00, 0x47, 0x00, 0x00, 0x00, 0x47, 0x00,
            0x00, 0x00,
        ];
        assert_eq!(
            GetAttributes::decode(&answer_with(0, &declared)),
            DprcAttributes {
                container_id: 2,
                icid: 0x18,
                options: 0x47,
                portal_id: 0x47,
            }
        );
    }

    #[test]
    fn get_obj_count_decodes_the_captured_count() {
        let fixtures = [
            ("V-DPDMUX-4/capture-00-selftest@L7", 0x61, 97),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L12775",
                0x00,
                0,
            ),
        ];
        for (evidence, count, decoded) in fixtures {
            let declared = [count, 0x00, 0x00, 0x00];
            assert_eq!(
                GetObjCount::decode(&answer_with(4, &declared)),
                decoded,
                "{evidence}"
            );
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)] // one row per captured fixture
    fn get_obj_decodes_the_captured_rows() {
        // Declared bytes from params 4 (id) through the label's end at 56.
        let fixtures: [(&str, [u8; 52], DprcObject); 4] = [
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L18407",
                [
                    0x02, 0x00, 0x00, 0x00, 0x57, 0x19, 0x01, 0x00, 0x07, 0x00, 0x00, 0x00, 0x08,
                    0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x64, 0x70, 0x6e, 0x69, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x77, 0x61, 0x6e,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                DprcObject {
                    id: 2,
                    vendor: 0x1957,
                    irq_count: 1,
                    region_count: 0,
                    // OPEN | PLUGGED | the undocumented 0x4, kept.
                    state: 7,
                    version_major: 8,
                    version_minor: 5,
                    flags: 0,
                    obj_type: name("dpni"),
                    label: name("wan"),
                },
            ),
            (
                "V-DPDMUX-4/capture-00-selftest@L139",
                [
                    0x0f, 0x00, 0x00, 0x00, 0x57, 0x19, 0x01, 0x03, 0x06, 0x00, 0x00, 0x00, 0x04,
                    0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x64, 0x70, 0x69, 0x6f, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                DprcObject {
                    id: 15,
                    vendor: 0x1957,
                    irq_count: 1,
                    region_count: 3,
                    // PLUGGED | the undocumented 0x4, without OPEN.
                    state: 6,
                    version_major: 4,
                    version_minor: 3,
                    flags: 0,
                    obj_type: name("dpio"),
                    label: [0; 16],
                },
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L12485",
                [
                    0x02, 0x00, 0x00, 0x00, 0x57, 0x19, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x06,
                    0x00, 0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x64, 0x70, 0x72, 0x63, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x72, 0x65, 0x6d,
                    0x6f, 0x74, 0x65, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                DprcObject {
                    id: 2,
                    vendor: 0x1957,
                    irq_count: 1,
                    region_count: 1,
                    state: 0,
                    version_major: 6,
                    version_minor: 7,
                    flags: 0,
                    obj_type: name("dprc"),
                    label: name("remote"),
                },
            ),
            (
                "V-DPDMUX-4/capture-00-selftest@L13",
                [
                    0x11, 0x00, 0x00, 0x00, 0x57, 0x19, 0x01, 0x00, 0x03, 0x00, 0x00, 0x00, 0x04,
                    0x00, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x64, 0x70, 0x6d, 0x61, 0x63, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                ],
                DprcObject {
                    id: 17,
                    vendor: 0x1957,
                    irq_count: 1,
                    region_count: 0,
                    state: 3,
                    version_major: 4,
                    version_minor: 10,
                    flags: 0,
                    obj_type: name("dpmac"),
                    label: [0; 16],
                },
            ),
        ];
        for (evidence, declared, object) in fixtures {
            assert_eq!(
                GetObj::decode(&answer_with(4, &declared)),
                object,
                "{evidence}"
            );
        }
    }

    #[test]
    fn pool_reads_decode_the_captured_fields() {
        // V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1021.
        assert_eq!(
            GetPoolCount::decode(&answer_with(0, &[0x1c, 0x00, 0x00, 0x00])),
            28
        );
        let pools = [
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1023",
                [
                    0x62, 0x70, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00,
                ],
                "bp",
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1027",
                [
                    0x63, 0x71, 0x63, 0x68, 0x2e, 0x63, 0x74, 0x6d, 0x30, 0x2e, 0x69, 0x6e, 0x73,
                    0x31, 0x00, 0x00,
                ],
                "cqch.ctm0.ins1",
            ),
        ];
        for (evidence, declared, pool) in pools {
            assert_eq!(
                GetPool::decode(&answer_with(8, &declared)),
                name(pool),
                "{evidence}"
            );
        }
        let counts = [
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1025",
                0x3f,
                63,
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1037",
                0xfd,
                253,
            ),
        ];
        for (evidence, count, decoded) in counts {
            assert_eq!(
                GetResCount::decode(&answer_with(0, &[count, 0x00, 0x00, 0x00])),
                decoded,
                "{evidence}"
            );
        }
    }

    #[test]
    fn get_connection_decodes_the_captured_far_end() {
        // Declared bytes from params 24 (ep2_id) through the state's end at 52.
        let fixtures: [(&str, [u8; 28], DprcConnection); 5] = [
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L225",
                [
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x64, 0x70, 0x6e, 0x69, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00,
                    0x00, 0x00,
                ],
                DprcConnection {
                    ep2_id: 0,
                    ep2_interface_id: 0,
                    ep2_type: name("dpni"),
                    state: 1,
                },
            ),
            (
                "V-DPDMUX-4/capture-01-step-1-staging-dry-run@L309",
                [
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff,
                    0xff, 0xff,
                ],
                DprcConnection {
                    ep2_id: 0,
                    ep2_interface_id: 0,
                    ep2_type: [0; 16],
                    state: -1,
                },
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L20193",
                [
                    0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x64, 0x70, 0x64, 0x6d, 0x75,
                    0x78, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00,
                    0x00, 0x00,
                ],
                DprcConnection {
                    ep2_id: 0,
                    ep2_interface_id: 1,
                    ep2_type: name("dpdmux"),
                    state: 1,
                },
            ),
            (
                "V-DPSW-5/capture-04-step-3-switched-converge@L28603",
                [
                    0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x64, 0x70, 0x73, 0x77, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                    0x00, 0x00,
                ],
                DprcConnection {
                    ep2_id: 0,
                    ep2_interface_id: 1,
                    ep2_type: name("dpsw"),
                    state: 0,
                },
            ),
            (
                "V-DPDMUX-4/capture-03-step-5-status-detail@L2793",
                [
                    0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x64, 0x70, 0x6d, 0x61, 0x63,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00,
                    0x00, 0x00,
                ],
                DprcConnection {
                    ep2_id: 7,
                    ep2_interface_id: 0,
                    ep2_type: name("dpmac"),
                    state: 1,
                },
            ),
        ];
        for (evidence, declared, connection) in fixtures {
            assert_eq!(
                GetConnection::decode(&answer_with(24, &declared)),
                connection,
                "{evidence}"
            );
        }
    }

    #[test]
    fn creates_decode_the_captured_new_id() {
        // V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L12211.
        assert_eq!(
            CreateContainer::decode(&answer_with(8, &[0x02, 0x00, 0x00, 0x00])),
            2
        );
        let fixtures: [(&str, Decode, u8); 8] = [
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L6609",
                CreateDpbp::decode,
                0x01,
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L6879",
                CreateDpcon::decode,
                0x10,
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L5435",
                CreateDpmcp::decode,
                0x35,
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L15645",
                CreateDpio::decode,
                0x10,
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L13991",
                CreateDpni::decode,
                0x01,
            ),
            (
                "V-DPSW-2/capture-07-FDB-budget--dpsw.md-unknown-6--create-visible-half---a-ti@L219",
                CreateDpsw::decode,
                0x01,
            ),
            (
                "V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L18681",
                CreateDpdmux::decode,
                0x00,
            ),
            (
                "V-HARVEST-1/capture-phase-4-dpio-dpseci@L15",
                CreateDpseci::decode,
                0x01,
            ),
        ];
        for (evidence, decode, id) in fixtures {
            assert_eq!(
                decode(&answer_with(0, &[id, 0x00, 0x00, 0x00])),
                u32::from(id),
                "{evidence}"
            );
        }
    }

    #[test]
    fn send_decodes_the_answer_into_the_verb_readback() {
        // V-DPDMUX-4/capture-00-selftest@L7.
        let mut carrier = Answering(answer_with(4, &[0x61, 0x00, 0x00, 0x00]));
        let mut handle = Handle::<Dprc>::open(&mut carrier, 1).unwrap().unwrap();
        assert_eq!(handle.send(&mut carrier, GetObjCount).unwrap().unwrap(), 97);
        handle.close(&mut carrier).unwrap().unwrap();
    }

    /// Answers every frame with one fixed response.
    struct Answering(ResponseFrame);

    impl Carrier for Answering {
        fn carry(&mut self, _frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
            Ok(self.0)
        }
    }

    #[test]
    fn names_refuse_empty_sixteen_bytes_and_interior_nuls() {
        assert!("fifteen-bytes-x".parse::<Label>().is_ok());
        assert_eq!("".parse::<Label>(), Err(NameRefusal::Empty));
        assert_eq!(
            "sixteen-bytes-xx".parse::<Label>(),
            Err(NameRefusal::TooLong)
        );
        assert_eq!(
            "b\0p".parse::<ResourceType>(),
            Err(NameRefusal::InteriorNul)
        );
    }

    /// Declared bytes outside an operand's domain decode to `None`, never a
    /// guess (bead dpaa2-controlplane-lah.21).
    #[test]
    fn out_of_domain_operand_bytes_decode_to_none() {
        let dpni = Endpoint {
            object: ObjectType::Dpni,
            id: 1,
            interface: 0,
        };
        // A name outside the closed object vocabulary.
        let mut frame = encoded(&Disconnect(dpni), 0);
        set_bytes(&mut frame, 8, b"dpsparser");
        assert_eq!(Disconnect::decode_operands(&frame), None);
        // A wire interface id past u16.
        let mut frame = encoded(&Disconnect(dpni), 0);
        frame.set_param_u32(4, 0x1_0000);
        assert_eq!(Disconnect::decode_operands(&frame), None);
        // An options word neither Assign encode writes.
        let mut frame = encoded(&Assign(1, ObjectType::Dpni, 2, false), 0);
        frame.set_param_u32(4, 0x3);
        assert_eq!(Assign::decode_operands(&frame), None);
        // A locked byte past the 0/1 bit.
        let mut frame = encoded(&SetLocked(2, true), 0);
        frame.set_param_u8(0, 2);
        assert_eq!(SetLocked::decode_operands(&frame), None);
        // Status pad bits around the seven-bit cursor field.
        let range = DprcResIdsRange {
            iter_status: 0,
            base_id: 0,
            last_id: 0,
        };
        let bp = "bp".parse::<ResourceType>().unwrap();
        for (at, pad) in [(5, 0x01), (6, 0x02)] {
            let mut frame = encoded(&GetResIds(bp, range), 0);
            frame.set_param_u8(at, pad);
            assert_eq!(GetResIds::decode_operands(&frame), None);
        }
        // A label field with no NUL.
        let mut frame = encoded(&CreateContainer(0, "x".parse::<Label>().ok()), 0);
        set_bytes(&mut frame, 16, &[b'x'; 16]);
        assert_eq!(CreateContainer::decode_operands(&frame), None);
        // A channel mode past the enum.
        let cfg = DpioCreate {
            channel_mode: DpioChannelMode::NoChannel,
            num_priorities: 1,
        };
        let mut frame = encoded(&CreateDpio(cfg), 0);
        frame.set_param_u8(2, 2);
        assert_eq!(CreateDpio::decode_operands(&frame), None);
    }
}
