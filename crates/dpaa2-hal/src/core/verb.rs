//! Type-level MC verbs: each verb is a type that carries its command word,
//! its family, its operand encode, and the decode of its readback, so a
//! response read with another verb's layout does not compile
//! (mc-portal-backend design D12).
//!
//! A family declares its verbs once with `family_verbs!`, which generates
//! the verb types, their [`Verb`] impls, and the list the allowlist sweep
//! enumerates. Because the type and its sweep entry come from one list, no
//! verb exists unswept.

use crate::core::frame::{CommandId, FRAME_LEN, Frame, HEADER_TOKEN, ResponseFrame};
use crate::core::handle::{Family, sealed};

/// A capability set shaped like the kernel's bitmask (`include/uapi/linux/capability.h`):
/// bit N is capability N. A fact carrier, not a judgment (mc-portal-backend design D9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities(u64);

impl Capabilities {
    /// No capability.
    pub const NONE: Self = Self(0);
    /// `CAP_NET_ADMIN`, capability 12.
    pub const NET_ADMIN: Self = Self(1 << 12);

    /// The set whose raw kernel mask is `bits`.
    #[must_use]
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    /// Whether every capability in `required` is in this set.
    #[must_use]
    pub const fn contains(self, required: Self) -> bool {
        self.0 & required.0 == required.0
    }
}

/// One token-scoped MC verb of one family: a small `Copy` operand carrier.
/// Sealed: only `family_verbs!` declarations in this crate implement it.
pub trait Verb: sealed::Sealed + Copy {
    /// The family whose open handle carries this verb.
    type Family: Family;

    /// What the OK response decodes to.
    type Readback;

    /// The command word: base above the version nibble.
    const ID: CommandId;

    /// The verb half of the ledger id, as the IR spells it (`get_attr`).
    /// Captures and journals stamp it with no runtime lookup
    /// (mc-portal-backend design D10); the ledger check re-derives it (ADR-0026).
    const NAME: &'static str;

    /// The family half of the ledger id. Defaults to the carrying family; a
    /// dprc child create or destroy names its target family, as the ledger
    /// files it (mc-portal-backend design D4). The carrying token stays in the frame.
    const SUBJECT: &'static str = <Self::Family as Family>::NAME;

    /// The capabilities the kernel checks before it sends this verb, as its whitelist
    /// row states them.
    const REQUIRES: Capabilities;

    /// Write the operands into the params of `frame`; the header is already
    /// stamped.
    fn encode_operands(&self, frame: &mut Frame);

    /// Read the operands back from the params of a command `frame`: the
    /// inverse of [`Verb::encode_operands`] and the byte-differential's
    /// re-render source (mc-portal-backend design D12, D15; bead
    /// dpaa2-controlplane-lah.21). Reads declared operand bytes only. `None`
    /// when the declared operand bytes have no value of the operand type;
    /// never a guess.
    fn decode_operands(frame: &Frame) -> Option<Self>;

    /// Decode the OK `response`. Reads declared fields only: the uapi hands
    /// back the caller's buffer, so undeclared bytes echo the command
    /// (`docs/findings/mc-response-surface.md` §4.4).
    fn decode(response: &ResponseFrame) -> Self::Readback;
}

/// Declare a family's verbs: one entry per verb, giving its doc, its
/// operands (tuple fields, if any), its ledger name (and subject, when it
/// differs from the family), its command word, the capabilities it
/// requires, its readback type, an operand encode, its inverse operand
/// decode, and a response decode. The inverse arm is mandatory, so no verb
/// exists without it (bead dpaa2-controlplane-lah.21).
///
/// Generates one public struct and one [`Verb`] impl per entry, the
/// family's [`Rerender`] dispatcher `rerender`, plus a test-only `VERBS` list of `(ident, word, requires, subject, name)` that the allowlist sweep
/// enumerates. One layer deep, so compile-fail diagnostics name the real
/// types.
macro_rules! family_verbs {
    (
        family $family:ty;
        $(
            $(#[$meta:meta])*
            $verb:ident $( ( $( pub $field:ty ),+ ) )? as $name:literal $( of $subject:literal )? = $id:expr, $requires:expr => $readback:ty {
                encode |$this:pat_param, $frame:ident| $encode:block
                decode_operands |$command:ident| $operands:block
                decode |$response:ident| $decode:block
            }
        )+
    ) => {
        $(
            $(#[$meta])*
            #[derive(Debug, Clone, Copy, PartialEq, Eq)]
            pub struct $verb $( ( $( pub $field ),+ ) )?;

            impl $crate::core::handle::sealed::Sealed for $verb {}

            impl $crate::core::verb::Verb for $verb {
                type Family = $family;
                type Readback = $readback;
                const ID: $crate::core::frame::CommandId = $id;
                const REQUIRES: $crate::core::verb::Capabilities = $requires;
                const NAME: &'static str = $name;
                $( const SUBJECT: &'static str = $subject; )?

                fn encode_operands(&self, $frame: &mut $crate::core::frame::Frame) {
                    let $this = self;
                    $encode
                }

                fn decode_operands($command: &$crate::core::frame::Frame) -> Option<Self> $operands

                fn decode($response: &$crate::core::frame::ResponseFrame) -> $readback $decode
            }
        )+

        /// Re-render a captured command frame through this family's verbs:
        /// match its command base, decode its operands, and encode them back
        /// on the send path (mc-portal-backend design D15).
        #[must_use]
        pub fn rerender(command: &[u8; 64]) -> $crate::core::verb::Rerender {
            let frame = $crate::core::frame::Frame(*command);
            let base = frame.command_id().base();
            $(
                if base == <$verb as $crate::core::verb::Verb>::ID.base() {
                    return $crate::core::verb::rerendered::<$verb>(&frame);
                }
            )+
            $crate::core::verb::Rerender::NotInFamily
        }

        /// Every verb this family declares, as `(ident, word, requires,
        /// subject, name)`, for the allowlist sweep and the ledger check.
        #[cfg(test)]
        pub(crate) const VERBS: &[(&str, $crate::core::frame::CommandId, $crate::core::verb::Capabilities, &str, &str)] =
            &[$( (
                stringify!($verb),
                <$verb as $crate::core::verb::Verb>::ID,
                <$verb as $crate::core::verb::Verb>::REQUIRES,
                <$verb as $crate::core::verb::Verb>::SUBJECT,
                <$verb as $crate::core::verb::Verb>::NAME,
            ) ),+];
    };
}

pub(crate) use family_verbs;

/// One captured command frame re-rendered through its family's typed verbs,
/// the byte-differential's per-frame input (mc-portal-backend design D15;
/// bead dpaa2-controlplane-lah.21).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rerender {
    /// No verb of the family carries the frame's command base.
    NotInFamily,
    /// A verb matched, but its declared operand bytes have no value of its
    /// operand type ([`Verb::decode_operands`] answered `None`).
    OutOfDomain {
        /// The verb's ledger subject.
        subject: &'static str,
        /// The verb's ledger name.
        name: &'static str,
    },
    /// The verb matched and re-rendered.
    Rendered {
        /// The verb's ledger subject.
        subject: &'static str,
        /// The verb's ledger name.
        name: &'static str,
        /// The captured frame with its token re-encoded to the canonical 0.
        canonical: [u8; FRAME_LEN],
        /// The frame the verb sends under token 0, built from the decoded
        /// operands; the header carries the compiled command word, so a
        /// captured version nibble that differs diverges here.
        rendered: [u8; FRAME_LEN],
    },
}

/// Re-render `frame` as verb `C`: decode its operands and send-encode them
/// under token 0 beside the token-canonical capture.
pub(crate) fn rerendered<C: Verb>(frame: &Frame) -> Rerender {
    let Some(verb) = C::decode_operands(frame) else {
        return Rerender::OutOfDomain {
            subject: C::SUBJECT,
            name: C::NAME,
        };
    };
    let mut canonical = frame.0;
    canonical[HEADER_TOKEN..HEADER_TOKEN + 2].fill(0);
    Rerender::Rendered {
        subject: C::SUBJECT,
        name: C::NAME,
        canonical,
        rendered: encoded(&verb, 0).0,
    }
}

/// Build the frame a verb sends under `token`.
pub(crate) fn encoded<C: Verb>(verb: &C, token: u16) -> Frame {
    let mut frame = Frame::command(C::ID, token);
    verb.encode_operands(&mut frame);
    frame
}

/// An OK answer holding the captured `declared` bytes at params `at`. Every
/// other params byte is 0xa5, a stand-in for the command echo the uapi leaves
/// there, so a decode that reads an undeclared byte fails.
#[cfg(test)]
pub(crate) fn answer_with(at: usize, declared: &[u8]) -> ResponseFrame {
    let mut frame = ResponseFrame::new(crate::core::frame::STATUS_OK, 0);
    for offset in 0..56 {
        frame.set_param_u8(offset, 0xa5);
    }
    for (offset, byte) in declared.iter().enumerate() {
        frame.set_param_u8(at + offset, *byte);
    }
    frame
}
