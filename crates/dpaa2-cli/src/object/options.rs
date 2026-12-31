//! The words a family's `create --options` takes: the named flags in the library's order, then
//! the raw bits the command also takes, each as the report prints it (object-mutations task
//! 3.2.1).

use std::sync::LazyLock;

use dpaa2_api::families::{dpni, dpseci};

use crate::report::cell::snake_case;

/// A family's create options mask, as the words `--options` takes.
pub(crate) trait OptionWords: Default + 'static {
    /// A named flag of the family.
    type Flag: Copy;
    /// A raw bit of the family.
    type Escape: Copy;
    /// The named flags, in the library's order.
    const FLAGS: &'static [Self::Flag];
    /// The raw bits the command also takes.
    const ESCAPES: &'static [Self::Escape];

    /// The library's name of `flag`.
    fn flag_name(flag: Self::Flag) -> &'static str;
    /// The bit `escape` carries.
    fn escape_bit(escape: Self::Escape) -> u32;
    /// The mask with `flag` added.
    fn add_flag(self, flag: Self::Flag) -> Self;
    /// The mask with `escape` added.
    fn add_escape(self, escape: Self::Escape) -> Self;
    /// Each word the family takes, as the report prints it, kept for the command's parser.
    fn words() -> &'static [String];
}

/// `flag` as the report prints it.
fn flag_word<O: OptionWords>(flag: O::Flag) -> String {
    snake_case(O::flag_name(flag))
}

/// `escape` as the report prints it.
fn escape_word<O: OptionWords>(escape: O::Escape) -> String {
    format!("{:#x}", O::escape_bit(escape))
}

/// Each word `O` takes, as the report prints it: the named flags, then the raw bits.
fn spelled<O: OptionWords>() -> Vec<String> {
    let flags = O::FLAGS.iter().map(|flag| flag_word::<O>(*flag));
    let escapes = O::ESCAPES.iter().map(|escape| escape_word::<O>(*escape));
    flags.chain(escapes).collect()
}

/// The mask of the accepted `words`.
pub(crate) fn mask<O: OptionWords>(words: &[String]) -> O {
    let mask = O::FLAGS
        .iter()
        .filter(|flag| words.contains(&flag_word::<O>(**flag)))
        .fold(O::default(), |mask, flag| mask.add_flag(*flag));
    O::ESCAPES
        .iter()
        .filter(|escape| words.contains(&escape_word::<O>(**escape)))
        .fold(mask, |mask, escape| mask.add_escape(*escape))
}

/// `option_words!(Mask: Flag, Escape, [raw bit, ...]; ...)` makes each family's mask
/// `OptionWords` from its library vocabulary and the raw bits the command takes.
macro_rules! option_words {
    ($($mask:ty: $flag:ty, $escape:ty, [$($raw:expr),* $(,)?];)*) => {$(
        impl OptionWords for $mask {
            type Flag = $flag;
            type Escape = $escape;
            const FLAGS: &'static [$flag] = &<$flag>::MC_VOCABULARY;
            const ESCAPES: &'static [$escape] = &[$($raw),*];

            fn flag_name(flag: $flag) -> &'static str {
                flag.name()
            }

            fn escape_bit(escape: $escape) -> u32 {
                escape.raw_value()
            }

            fn add_flag(self, flag: $flag) -> Self {
                self.with_flag(flag)
            }

            fn add_escape(self, escape: $escape) -> Self {
                self.with_escape(escape)
            }

            fn words() -> &'static [String] {
                static WORDS: LazyLock<Vec<String>> = LazyLock::new(spelled::<$mask>);
                &WORDS
            }
        }
    )*};
}

option_words! {
    dpni::OptionMask: dpni::DpniOpt, dpni::RawEscape,
        [dpni::RawEscape::PfdrInPeb, dpni::RawEscape::HasReplication];
    dpseci::OptionMask: dpseci::DpseciOpt, dpseci::RawEscape, [];
}

#[cfg(test)]
mod tests {
    use dpaa2_api::families::{dpni, dpseci};

    use super::{OptionWords, mask};
    use crate::report::Value;
    use crate::report::cell::ObjectOptions;

    /// Each word `O` takes names one option, which `report` prints as that word.
    fn prints_back<O: OptionWords>(report: fn(&O) -> ObjectOptions) {
        for word in O::words() {
            let options = report(&mask::<O>(std::slice::from_ref(word)));
            assert_eq!(options.cell(), *word);
        }
    }

    #[test]
    fn every_accepted_option_word_prints_back_as_itself() {
        prints_back::<dpni::OptionMask>(ObjectOptions::dpni);
        prints_back::<dpseci::OptionMask>(ObjectOptions::dpseci);
    }
}
