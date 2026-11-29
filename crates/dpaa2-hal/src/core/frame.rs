//! The 64-byte MC v10 command frame codec (ADR-0021): header stamping and
//! little-endian param access over `struct mc_command`. Pure, stack-only, no
//! I/O — the portal module owns the ioctl that carries a [`Frame`].

/// `struct mc_command` size: `u64 header` + `u64 params[7]` (`restool/mc_v10/fsl_mc_cmd.h`:76).
pub(crate) const FRAME_LEN: usize = 64;

// mc_cmd_header byte offsets within the 8-byte header (fsl_mc_cmd.h `struct
// mc_cmd_header`): status is byte 2, token bytes 4..6, command_id bytes 6..8, all
// little-endian on the board.
pub(crate) const HEADER_STATUS: usize = 2;
pub(crate) const HEADER_TOKEN: usize = 4;
pub(crate) const HEADER_COMMAND_ID: usize = 6;
/// First byte of `params[]` — the header is bytes 0..8.
pub(crate) const PARAMS: usize = 8;

// Pin the offsets to the `struct mc_command` / `mc_cmd_header` layout
// (`restool/mc_v10/fsl_mc_cmd.h`:76): token and command_id are adjacent le16
// words closing the u64 header, and the frame is eight u64 words.
const _: () = assert!(FRAME_LEN == size_of::<[u64; 8]>());
const _: () = assert!(HEADER_STATUS == 2);
const _: () = assert!(HEADER_TOKEN + 2 == HEADER_COMMAND_ID);
const _: () = assert!(HEADER_COMMAND_ID + 2 == PARAMS);
const _: () = assert!(PARAMS == size_of::<u64>());

/// `MC_CMD_STATUS_READY`, the status the encoder stamps on an outgoing command
/// (`fsl_mc_cmd.h` `mc_encode_cmd_header`).
pub(crate) const STATUS_READY: u8 = 0x1;
/// `MC_CMD_STATUS_OK`: the firmware's completed-successfully status.
pub(crate) const STATUS_OK: u8 = 0x0;

/// An MC command-id word: command bits above a 4-bit version nibble
/// (`restool/mc_v10/fsl_dpseci_cmd.h` `DPSECI_CMD_V1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandId(u16);

impl CommandId {
    /// The version-1 command id `(base << 4) | 1`, the `CMD_V1` macro shape
    /// (`restool/mc_v10/fsl_dpseci_cmd.h`).
    #[must_use]
    pub const fn v1(base: u16) -> Self {
        Self::versioned(base, 1)
    }

    /// The command id `(base << 4) | version`, the `*_CMD_Vn` macro family
    /// (`restool/mc_v10/fsl_dprc_cmd.h` `DPRC_CMD_V2`, `fsl_dpni_cmd.h` `DPNI_CMD_V7`).
    /// Only the low nibble of `version` fits the word.
    #[must_use]
    pub const fn versioned(base: u16, version: u8) -> Self {
        Self((base << 4) | (version & 0xf) as u16)
    }

    /// The raw 16-bit word as it sits in the header.
    #[must_use]
    pub const fn raw(self) -> u16 {
        self.0
    }

    /// The command bits, without the version nibble.
    #[must_use]
    pub const fn base(self) -> u16 {
        self.0 >> 4
    }

    /// The version nibble.
    #[must_use]
    pub const fn version(self) -> u8 {
        (self.0 & 0xf) as u8
    }
}

/// An MC authentication token, returned in the header of an OPEN answer and
/// carried by the [`crate::Handle`] that sends the token-scoped verbs. Distinct
/// from a raw `u16` so a token is never confused with an object id or a queue
/// index; it is only ever minted from an `Open` response, never fabricated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token(pub(crate) u16);

impl Token {
    /// The raw 16-bit token value, for carrying it back into a later command.
    #[must_use]
    pub fn value(self) -> u16 {
        self.0
    }
}

/// The MC command status, mirroring `enum mc_cmd_status` (`fsl_mc_cmd.h`) and the
/// register in `docs/baseline/mc-status.md`. An unlisted firmware code is carried
/// verbatim as [`McStatus::Unknown`] so no refusal is silently dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McStatus {
    /// `0x1` ready to be processed.
    Ready,
    /// `0x3` authentication error.
    AuthError,
    /// `0x4` no privilege.
    NoPrivilege,
    /// `0x5` DMA or I/O error.
    DmaError,
    /// `0x6` configuration error.
    ConfigError,
    /// `0x7` operation timed out.
    Timeout,
    /// `0x8` no resources.
    NoResource,
    /// `0x9` no memory available.
    NoMemory,
    /// `0xA` device is busy.
    Busy,
    /// `0xB` unsupported operation.
    UnsupportedOp,
    /// `0xC` invalid state.
    InvalidState,
    /// A status code outside the known vocabulary, carried verbatim.
    Unknown(u8),
}

impl McStatus {
    /// Decodes a STATUS byte; an unlisted code lands in [`McStatus::Unknown`].
    #[must_use]
    pub const fn from_code(code: u8) -> Self {
        match code {
            0x1 => Self::Ready,
            0x3 => Self::AuthError,
            0x4 => Self::NoPrivilege,
            0x5 => Self::DmaError,
            0x6 => Self::ConfigError,
            0x7 => Self::Timeout,
            0x8 => Self::NoResource,
            0x9 => Self::NoMemory,
            0xA => Self::Busy,
            0xB => Self::UnsupportedOp,
            0xC => Self::InvalidState,
            other => Self::Unknown(other),
        }
    }

    /// The STATUS byte this status carries; the exact inverse of [`McStatus::from_code`]
    /// (mc-portal-backend design D9).
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Ready => 0x1,
            Self::AuthError => 0x3,
            Self::NoPrivilege => 0x4,
            Self::DmaError => 0x5,
            Self::ConfigError => 0x6,
            Self::Timeout => 0x7,
            Self::NoResource => 0x8,
            Self::NoMemory => 0x9,
            Self::Busy => 0xA,
            Self::UnsupportedOp => 0xB,
            Self::InvalidState => 0xC,
            Self::Unknown(raw) => raw,
        }
    }
}

/// One 64-byte `struct mc_command` (`restool/mc_v10/fsl_mc_cmd.h`:76), sent and
/// answered in place by the portal ioctl.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame(pub(crate) [u8; FRAME_LEN]);

impl Frame {
    /// A ready-to-send command: status READY, token and cmd id little-endian,
    /// flags and params zero (`fsl_mc_cmd.h` `mc_encode_cmd_header`).
    #[must_use]
    pub(crate) fn command(command_id: CommandId, token: u16) -> Self {
        let mut bytes = [0u8; FRAME_LEN];
        bytes[HEADER_STATUS] = STATUS_READY;
        bytes[HEADER_TOKEN..HEADER_TOKEN + 2].copy_from_slice(&token.to_le_bytes());
        bytes[HEADER_COMMAND_ID..HEADER_COMMAND_ID + 2]
            .copy_from_slice(&command_id.0.to_le_bytes());
        Self(bytes)
    }

    /// The whole frame as sent, for a wire witness (ADR-0027). A read of a value,
    /// not an observer seam (mc-portal-backend design D10); it mints nothing, so
    /// `Frame::command` stays the only way to build a command (ADR-0021).
    #[must_use]
    pub fn bytes(&self) -> [u8; FRAME_LEN] {
        self.0
    }

    /// The header status byte.
    #[must_use]
    pub fn status(&self) -> u8 {
        self.0[HEADER_STATUS]
    }

    /// The header token word.
    #[must_use]
    pub fn token(&self) -> u16 {
        le16(&self.0, HEADER_TOKEN)
    }

    /// The header command-id word.
    #[must_use]
    pub fn command_id(&self) -> CommandId {
        CommandId(le16(&self.0, HEADER_COMMAND_ID))
    }

    /// The params byte at `at` (offset from the start of `params[]`).
    #[must_use]
    pub fn param_u8(&self, at: usize) -> u8 {
        self.0[PARAMS + at]
    }

    /// The little-endian params word at `at`.
    #[must_use]
    pub fn param_u16(&self, at: usize) -> u16 {
        le16(&self.0, PARAMS + at)
    }

    /// The little-endian params double word at `at`.
    #[must_use]
    pub fn param_u32(&self, at: usize) -> u32 {
        le32(&self.0, PARAMS + at)
    }

    /// Write the params byte at `at`.
    pub(crate) fn set_param_u8(&mut self, at: usize, value: u8) {
        self.0[PARAMS + at] = value;
    }

    /// Write the little-endian params word at `at`.
    pub(crate) fn set_param_u16(&mut self, at: usize, value: u16) {
        self.0[PARAMS + at..PARAMS + at + 2].copy_from_slice(&value.to_le_bytes());
    }

    /// Write the little-endian params double word at `at`.
    pub(crate) fn set_param_u32(&mut self, at: usize, value: u32) {
        self.0[PARAMS + at..PARAMS + at + 4].copy_from_slice(&value.to_le_bytes());
    }
}

/// One 64-byte MC answer to a [`Frame`]. Answers are freely constructible
/// because they can never be sent; commands are unmintable outside the crate
/// (ADR-0021).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResponseFrame(pub(crate) [u8; FRAME_LEN]);

impl ResponseFrame {
    /// An answer with header `status` and `token`, every other byte zero.
    #[must_use]
    pub fn new(status: u8, token: u16) -> Self {
        let mut bytes = [0u8; FRAME_LEN];
        bytes[HEADER_STATUS] = status;
        bytes[HEADER_TOKEN..HEADER_TOKEN + 2].copy_from_slice(&token.to_le_bytes());
        Self(bytes)
    }

    /// The whole answer as received, header flags included, for a wire witness
    /// (ADR-0027).
    #[must_use]
    pub fn bytes(&self) -> [u8; FRAME_LEN] {
        self.0
    }

    /// The header status byte.
    #[must_use]
    pub fn status(&self) -> u8 {
        self.0[HEADER_STATUS]
    }

    /// The header token word.
    #[must_use]
    pub fn token(&self) -> u16 {
        le16(&self.0, HEADER_TOKEN)
    }

    /// The params byte at `at` (offset from the start of `params[]`).
    #[must_use]
    pub fn param_u8(&self, at: usize) -> u8 {
        self.0[PARAMS + at]
    }

    /// The little-endian params word at `at`.
    #[must_use]
    pub fn param_u16(&self, at: usize) -> u16 {
        le16(&self.0, PARAMS + at)
    }

    /// The little-endian params double word at `at`.
    #[must_use]
    pub fn param_u32(&self, at: usize) -> u32 {
        le32(&self.0, PARAMS + at)
    }

    /// The little-endian params quad word at `at`.
    #[must_use]
    pub fn param_u64(&self, at: usize) -> u64 {
        u64::from(self.param_u32(at)) | (u64::from(self.param_u32(at + 4)) << 32)
    }

    /// Write the params byte at `at`.
    pub fn set_param_u8(&mut self, at: usize, value: u8) {
        self.0[PARAMS + at] = value;
    }

    /// Write the little-endian params double word at `at`.
    pub fn set_param_u32(&mut self, at: usize, value: u32) {
        self.0[PARAMS + at..PARAMS + at + 4].copy_from_slice(&value.to_le_bytes());
    }
}

fn le16(frame: &[u8; FRAME_LEN], at: usize) -> u16 {
    u16::from_le_bytes([frame[at], frame[at + 1]])
}

fn le32(frame: &[u8; FRAME_LEN], at: usize) -> u32 {
    u32::from_le_bytes([frame[at], frame[at + 1], frame[at + 2], frame[at + 3]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmd_id_v1_round_trips_base_and_version() {
        let id = CommandId::v1(0x809);
        assert_eq!(id.raw(), 0x8091);
        assert_eq!(id.base(), 0x809);
        assert_eq!(id.version(), 1);
    }

    #[test]
    fn command_stamps_the_ready_header() {
        let frame = Frame::command(CommandId::v1(0x197), 0xABCD);
        assert_eq!(&frame.0[..8], &[0, 0, 0x1, 0, 0xCD, 0xAB, 0x71, 0x19]);
        assert_eq!(frame.status(), STATUS_READY);
        assert_eq!(frame.token(), 0xABCD);
        assert_eq!(frame.command_id(), CommandId::v1(0x197));
        assert!(frame.0[PARAMS..].iter().all(|&b| b == 0));
    }

    #[test]
    fn params_round_trip_at_params_relative_offsets() {
        let mut frame = Frame::command(CommandId::v1(0), 0);
        frame.set_param_u32(4, 0xdead_beef);
        frame.set_param_u8(9, 0x5a);
        assert_eq!(frame.param_u32(4), 0xdead_beef);
        assert_eq!(frame.param_u16(4), 0xbeef);
        assert_eq!(frame.param_u8(9), 0x5a);
        assert_eq!(&frame.0[PARAMS + 4..PARAMS + 8], &[0xef, 0xbe, 0xad, 0xde]);
    }

    #[test]
    fn status_code_round_trips_every_byte() {
        for code in std::iter::once(0x1).chain(0x3..=0xC) {
            let status = McStatus::from_code(code);
            assert!(!matches!(status, McStatus::Unknown(_)), "code {code:#x}");
            assert_eq!(status.code(), code);
        }
        for code in [0x0, 0x2, 0x10, 0xFF] {
            assert_eq!(McStatus::from_code(code), McStatus::Unknown(code));
            assert_eq!(McStatus::from_code(code).code(), code);
        }
    }

    // Property round-trips over the whole codec domain: the lean substitute
    // for miri and fuzzing (ADR-0004 §6).
    proptest::proptest! {
        #[test]
        fn status_code_inverts_from_code_for_every_byte(code: u8) {
            proptest::prop_assert_eq!(McStatus::from_code(code).code(), code);
        }

        #[test]
        fn cmd_id_v1_recovers_base_and_version(base in 0u16..=0xfff) {
            let id = CommandId::v1(base);
            proptest::prop_assert_eq!(id.raw(), (base << 4) | 1);
            proptest::prop_assert_eq!(id.base(), base);
            proptest::prop_assert_eq!(id.version(), 1);
        }

        #[test]
        fn cmd_id_versioned_recovers_base_and_version(base in 0u16..=0xfff, version in 0u8..=0xf) {
            let id = CommandId::versioned(base, version);
            proptest::prop_assert_eq!(id.raw(), (base << 4) | u16::from(version));
            proptest::prop_assert_eq!(id.base(), base);
            proptest::prop_assert_eq!(id.version(), version);
        }

        #[test]
        fn command_reads_back_its_header_with_zero_params(base in 0u16..=0xfff, token: u16) {
            let frame = Frame::command(CommandId::v1(base), token);
            proptest::prop_assert_eq!(frame.status(), STATUS_READY);
            proptest::prop_assert_eq!(frame.token(), token);
            proptest::prop_assert_eq!(frame.command_id(), CommandId::v1(base));
            proptest::prop_assert!(frame.0[PARAMS..].iter().all(|&b| b == 0));
        }

        #[test]
        fn params_read_back_and_leave_other_bytes_zero(
            word_at in 0usize..=52,
            word: u32,
            byte_at in 0usize..FRAME_LEN - PARAMS,
            byte: u8,
        ) {
            proptest::prop_assume!(!(word_at..word_at + 4).contains(&byte_at));
            let mut frame = Frame::command(CommandId::v1(0), 0);
            frame.set_param_u32(word_at, word);
            frame.set_param_u8(byte_at, byte);
            proptest::prop_assert_eq!(frame.param_u32(word_at), word);
            proptest::prop_assert_eq!(frame.param_u8(byte_at), byte);
            for at in 0..FRAME_LEN - PARAMS {
                if at != byte_at && !(word_at..word_at + 4).contains(&at) {
                    proptest::prop_assert_eq!(frame.param_u8(at), 0, "params byte {}", at);
                }
            }
        }
    }
}
