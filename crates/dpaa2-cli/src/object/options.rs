//! The words a family's `create --options` takes: the named flags in the library's order, then
//! the raw bits the command also takes, each as the report prints it (object-mutations task
//! 3.2.1; object-mutations task 3.3).

use std::collections::BTreeSet;
use std::convert::Infallible;
use std::sync::LazyLock;

use dpaa2_api::families::{dpni, dpseci, dpsw};

use crate::report::cell::snake_case;

/// A family's create options value, as the words `--options` takes.
pub(crate) trait OptionWords: Default + 'static {
    /// A named flag of the family.
    type Flag: Copy + PartialEq;
    /// A raw bit of the family.
    type Escape: Copy;
    /// The named flags, in the library's order.
    const FLAGS: &'static [Self::Flag];
    /// The named flags the command does not take.
    const WITHHELD: &'static [Self::Flag];
    /// The raw bits the command also takes.
    const ESCAPES: &'static [Self::Escape];

    /// The library's name of `flag`.
    fn flag_name(flag: Self::Flag) -> &'static str;
    /// The bit `escape` carries.
    fn escape_bit(escape: Self::Escape) -> u32;
    /// The value with `flag` added.
    fn add_flag(self, flag: Self::Flag) -> Self;
    /// The value with `escape` added.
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

/// The named flags `O` takes: its library's flags but those it withholds.
fn offered<O: OptionWords>() -> impl Iterator<Item = O::Flag> {
    O::FLAGS
        .iter()
        .copied()
        .filter(|flag| !O::WITHHELD.contains(flag))
}

/// Each word `O` takes, as the report prints it: the named flags, then the raw bits.
fn spelled<O: OptionWords>() -> Vec<String> {
    let flags = offered::<O>().map(|flag| flag_word::<O>(flag));
    let escapes = O::ESCAPES.iter().map(|escape| escape_word::<O>(*escape));
    flags.chain(escapes).collect()
}

/// The value of the accepted `words`.
pub(crate) fn mask<O: OptionWords>(words: &[String]) -> O {
    let mask = offered::<O>()
        .filter(|flag| words.contains(&flag_word::<O>(*flag)))
        .fold(O::default(), O::add_flag);
    O::ESCAPES
        .iter()
        .filter(|escape| words.contains(&escape_word::<O>(**escape)))
        .fold(mask, |mask, escape| mask.add_escape(*escape))
}

/// `option_words!(Value: Flag => add, without [flag, ...], raw Escape [bit, ...] => add; ...)`
/// makes each family's create value `OptionWords` from its library vocabulary: a row says how a
/// flag is added to the value, the flags the command withholds, if any, and the raw bits the
/// command also takes with how each is added, if any.
macro_rules! option_words {
    (@escapes) => {
        type Escape = Infallible;
        const ESCAPES: &'static [Infallible] = &[];

        fn escape_bit(escape: Infallible) -> u32 {
            match escape {}
        }

        fn add_escape(self, escape: Infallible) -> Self {
            match escape {}
        }
    };
    (@escapes $escape:ty [$($raw:expr),*] => $add:expr) => {
        type Escape = $escape;
        const ESCAPES: &'static [$escape] = &[$($raw),*];

        fn escape_bit(escape: $escape) -> u32 {
            escape.raw_value()
        }

        fn add_escape(self, escape: $escape) -> Self {
            let add: fn(Self, $escape) -> Self = $add;
            add(self, escape)
        }
    };
    ($($value:ty: $flag:ty => $add:expr
        $(, without [$($withheld:expr),*])?
        $(, raw $escape:ty [$($raw:expr),* $(,)?] => $add_escape:expr)?;)*) => {$(
        impl OptionWords for $value {
            type Flag = $flag;
            const FLAGS: &'static [$flag] = &<$flag>::MC_VOCABULARY;
            const WITHHELD: &'static [$flag] = &[$($($withheld),*)?];

            fn flag_name(flag: $flag) -> &'static str {
                flag.name()
            }

            fn add_flag(self, flag: $flag) -> Self {
                let add: fn(Self, $flag) -> Self = $add;
                add(self, flag)
            }

            option_words!(@escapes $($escape [$($raw),*] => $add_escape)?);

            fn words() -> &'static [String] {
                static WORDS: LazyLock<Vec<String>> = LazyLock::new(spelled::<$value>);
                &WORDS
            }
        }
    )*};
}

// A switch create takes no ctrl_if_dis: the library refuses a switch without its control
// interface, which the kernel driver needs.
option_words! {
    dpni::OptionMask: dpni::DpniOpt => dpni::OptionMask::with_flag,
        raw dpni::RawEscape [dpni::RawEscape::PfdrInPeb, dpni::RawEscape::HasReplication]
            => dpni::OptionMask::with_escape;
    dpseci::OptionMask: dpseci::DpseciOpt => dpseci::OptionMask::with_flag,
        raw dpseci::RawEscape [] => dpseci::OptionMask::with_escape;
    BTreeSet<dpsw::DpswOpt>: dpsw::DpswOpt => |options, flag| &options | &BTreeSet::from([flag]),
        without [dpsw::DpswOpt::CtrlIfDis];
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use dpaa2_api::families::dpsw::{DpswOpt, ObservedOpts};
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
        prints_back::<BTreeSet<DpswOpt>>(|options| {
            let observed = options
                .iter()
                .fold(ObservedOpts::empty(), |observed, flag| {
                    observed.with_named(*flag)
                });
            ObjectOptions::dpsw(&observed)
        });
    }

    #[test]
    fn a_withheld_flag_is_no_word() {
        assert!(!BTreeSet::<DpswOpt>::words().contains(&"ctrl_if_dis".to_owned()));
        let words = ["ctrl_if_dis".to_owned()];
        assert_eq!(mask::<BTreeSet<DpswOpt>>(&words), BTreeSet::new());
    }
}
