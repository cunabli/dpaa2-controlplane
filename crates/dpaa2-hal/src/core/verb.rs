//! Type-level MC verbs: each verb is a type that carries its command word,
//! its family, its operand encode, and the decode of its readback, so a
//! response read with another verb's layout does not compile
//! (mc-portal-backend design D12).
//!
//! A family declares its verbs once with `family_verbs!`, which generates
//! the verb types, their [`Verb`] impls, and the list the allowlist sweep
//! enumerates. Because the type and its sweep entry come from one list, no
//! verb exists unswept.

use crate::core::frame::{CommandId, Frame, ResponseFrame};
use crate::core::handle::{Family, sealed};

/// One token-scoped MC verb of one family: a small `Copy` operand carrier.
/// Sealed: only `family_verbs!` declarations in this crate implement it.
pub trait Verb: sealed::Sealed + Copy {
    /// The family whose open handle carries this verb.
    type Family: Family;

    /// What the OK response decodes to.
    type Readback;

    /// The command word: base above the version nibble.
    const ID: CommandId;

    /// Write the operands into the params of `frame`; the header is already
    /// stamped.
    fn encode_operands(&self, frame: &mut Frame);

    /// Decode the OK `response`. Reads declared fields only: the uapi hands
    /// back the caller's buffer, so undeclared bytes echo the command
    /// (`docs/findings/mc-response-surface.md` §4.4).
    fn decode(response: &ResponseFrame) -> Self::Readback;
}

/// Declare a family's verbs: one entry per verb, giving its doc, its
/// operands (tuple fields, if any), its command word, its readback type, an
/// operand encode, and a response decode.
///
/// Generates one public struct and one [`Verb`] impl per entry, plus a
/// test-only `VERBS` list of `(name, word)` that the allowlist sweep
/// enumerates. One layer deep, so compile-fail diagnostics name the real
/// types.
macro_rules! family_verbs {
    (
        family $family:ty;
        $(
            $(#[$meta:meta])*
            $verb:ident $( ( $( pub $field:ty ),+ ) )? = $id:expr => $readback:ty {
                encode |$this:pat_param, $frame:ident| $encode:block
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

                fn encode_operands(&self, $frame: &mut $crate::core::frame::Frame) {
                    let $this = self;
                    $encode
                }

                fn decode($response: &$crate::core::frame::ResponseFrame) -> $readback $decode
            }
        )+

        /// Every verb this family declares, as `(name, word)`, for the
        /// allowlist sweep.
        #[cfg(test)]
        pub(crate) const VERBS: &[(&str, $crate::core::frame::CommandId)] =
            &[$( (stringify!($verb), <$verb as $crate::core::verb::Verb>::ID) ),+];
    };
}

pub(crate) use family_verbs;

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
