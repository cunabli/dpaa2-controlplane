//! Every library error and refusal mapped to its public code, by type
//! (nested-cli task 2.4; nested-cli design D7).

use std::fmt;

use dpaa2_api::core::error::Error;
use dpaa2_api::families::dpni::DeadOptionRefusal;
use dpaa2_api::families::dprc::MC_STATUS_NO_RESOURCES;
use dpaa2_api::families::verbs::VerbFailure;
use dpaa2_api::families::{dpdmux, dpio, dpseci, dpsw, pool_lifecycle};
use dpaa2_api::intent::refuse::Refusal;
use dpaa2_api::plan::RebuildRefusal;
use dpaa2_api::plan::admission::AdmissionRefusal;
use dpaa2_api::plan::connect::WireHeldRefusal;
use dpaa2_api::plan::dpdmux::MuxRefusal;
use dpaa2_api::plan::dprc::Attribution;
use dpaa2_api::plan::dpsw::PortOverflow;
use dpaa2_api::plan::rollback_exec::FailureDisposition;
use dpaa2_tools::orchestration::passes::{
    ContainerOutcome, DemuxOutcome, DriftCause, FamilyPruneOutcome, LinkOutcome, Outcome,
    PoolOutcome, PopulationOutcome, PruneOutcome, ReifyRefusal, RootDpniPruneOutcome,
    SwitchOutcome,
};
use dpaa2_tools::{Gate, GateRefusal};

use super::catalogue::{self, Entry};

/// A public error code, such as `E0101`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, serde::Serialize)]
pub struct Code(&'static str);

impl Code {
    /// The code's catalogue entry.
    ///
    /// # Panics
    /// Never: a unit test proves every code the table gives is in the catalogue.
    #[must_use]
    pub fn entry(self) -> &'static Entry {
        catalogue::lookup(self.0).expect("every mapped code is catalogued")
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// A failure with exactly one code.
pub trait Coded {
    /// The failure's code.
    fn code(&self) -> Code;
}

/// A result that holds no failure, one, or several: no code, or one code per failure.
pub trait Codes {
    /// The codes of the failures held, in the order the value holds them.
    fn codes(&self) -> Vec<Code>;
}

/// A single failure has its one code.
impl<T: Coded> Codes for T {
    fn codes(&self) -> Vec<Code> {
        vec![self.code()]
    }
}

/// The code a failure gets when it happened while acting on the board: the firmware's
/// no-resources status then means admission passed but the budget ran out mid-run.
#[must_use]
pub fn code_while_acting(error: &Error) -> Code {
    match error {
        Error::McStatus {
            status: MC_STATUS_NO_RESOURCES,
        }
        | Error::PortalAmbiguous {
            status: Some(MC_STATUS_NO_RESOURCES),
            ..
        } => MID_RUN_OVERCOMMIT,
        Error::Stopped(failure) => code_while_acting(&failure.cause),
        other => other.code(),
    }
}

/// The code of a failure the table cannot classify.
pub(crate) const UNCLASSIFIED: Code = Code("E0001");

/// The code of a firmware no-resources refusal while acting, chosen by [`code_while_acting`].
const MID_RUN_OVERCOMMIT: Code = Code("E0500");

/// The code of a failure of the host step after the board converged: raised by the call site,
/// so a host error never takes a board code (nested-cli task 4.2).
pub const HOST_NAMING_FAILED: Code = Code("E0505");

/// The code of a read whose object the board does not hold: raised by the object command that
/// looked it up (nested-cli task 5.1).
pub const OBJECT_NOT_FOUND: Code = Code("E0415");

/// The code of a read the board refused through the container's device: raised by the object
/// command that read it (nested-cli task 5.5).
pub const BOARD_NOT_ACCESSIBLE: Code = Code("E0416");

/// The code of a hold value the board witness build refuses: raised where the value is read
/// (R23; ADR-0024).
pub const WITNESS_HOLD_INVALID: Code = Code("E0006");

/// The codes no table row gives: the caller raises them from what it knows about the failure.
#[cfg(test)]
const RAISED_BY_CONTEXT: [Code; 6] = [
    UNCLASSIFIED,
    MID_RUN_OVERCOMMIT,
    HOST_NAMING_FAILED,
    OBJECT_NOT_FOUND,
    BOARD_NOT_ACCESSIBLE,
    WITNESS_HOLD_INVALID,
];

/// `error_codes!` holds the whole mapping, in four kinds of section, in this order:
///
/// - `open Type as LIST { rows }`: a library type open to new variants. Its match ends in
///   one catch-all arm giving `E0001` (unclassified), so a CLI built against an older table
///   still reports; `LIST` names the variants the rows cover, for the test against the
///   library's own list.
/// - `closed Type { rows }`: an exhaustive match with no catch-all, so a new variant fails
///   the build.
/// - `struct Type => CODE;`: a single-shape failure.
/// - `outcome Type { rows }`: a result whose variants are not all failures; implements
///   [`Codes`], and lists its successes as `none`.
///
/// A row is `Variant pattern => answer`; the variant is matched as `Self::Variant`, so a
/// variant the library removed fails the build. The answer is a code (`E0101`), `from x`
/// (the codes of the carried value `x`), `each x` (one code per element of `x`), a code and a
/// list (`E0414 x`: that code once per element of `x`), or `none`.
macro_rules! error_codes {
    (
        $(open $open:path as $covered:ident {
            $($open_variant:ident $(($($open_tuple:tt)*))? $({$($open_fields:tt)*})?
                => $open_answer:ident $($open_binding:ident)?),* $(,)?
        })*
        $(closed $closed:path {
            $($closed_variant:ident $(($($closed_tuple:tt)*))? $({$($closed_fields:tt)*})?
                => $closed_answer:ident $($closed_binding:ident)?),* $(,)?
        })*
        $(struct $single:path => $single_code:ident;)*
        $(outcome $outcome:path {
            $($outcome_variant:ident $(($($outcome_tuple:tt)*))? $({$($outcome_fields:tt)*})?
                => $outcome_answer:ident $($outcome_binding:ident)?),* $(,)?
        })*
    ) => {
        $(
            impl Coded for $open {
                fn code(&self) -> Code {
                    match self {
                        $(Self::$open_variant $(($($open_tuple)*))? $({$($open_fields)*})?
                            => error_codes!(@code $open_answer $($open_binding)?),)*
                        _ => UNCLASSIFIED,
                    }
                }
            }

            #[cfg(test)]
            const $covered: &[&str] = &[$(stringify!($open_variant)),*];
        )*
        $(
            impl Coded for $closed {
                fn code(&self) -> Code {
                    match self {
                        $(Self::$closed_variant $(($($closed_tuple)*))? $({$($closed_fields)*})?
                            => error_codes!(@code $closed_answer $($closed_binding)?),)*
                    }
                }
            }
        )*
        $(
            impl Coded for $single {
                fn code(&self) -> Code {
                    Code(stringify!($single_code))
                }
            }
        )*
        $(
            impl Codes for $outcome {
                fn codes(&self) -> Vec<Code> {
                    match self {
                        $(Self::$outcome_variant $(($($outcome_tuple)*))? $({$($outcome_fields)*})?
                            => error_codes!(@codes $outcome_answer $($outcome_binding)?),)*
                    }
                }
            }
        )*

        /// Every code a row gives directly, for the catalogue test.
        #[cfg(test)]
        const ROW_CODES: &[Option<&str>] = &[
            $($(error_codes!(@listed $open_answer),)*)*
            $($(error_codes!(@listed $closed_answer),)*)*
            $(Some(stringify!($single_code)),)*
            $($(error_codes!(@listed $outcome_answer),)*)*
        ];
    };
    (@code from $binding:ident) => { Coded::code($binding) };
    (@code $code:ident) => { Code(stringify!($code)) };
    (@codes none) => { Vec::new() };
    (@codes from $binding:ident) => { Codes::codes($binding) };
    (@codes each $binding:ident) => { $binding.iter().map(Coded::code).collect() };
    (@codes $code:ident) => { vec![Code(stringify!($code))] };
    (@codes $code:ident $binding:ident) => { vec![Code(stringify!($code)); $binding.len()] };
    (@listed none) => { None };
    (@listed from) => { None };
    (@listed each) => { None };
    (@listed $code:ident) => { Some(stringify!($code)) };
}

error_codes! {
    open Error as ERROR_ROWS {
        Backend(_) => E0003,
        Parse(_) => E0004,
        // Shared by every validation that carries its reason as text.
        Config(_) => E0100,
        // Mid-run, the no-resources status is the caller's: see `code_while_acting`.
        McStatus { .. } => E0400,
        RestoolGuard { .. } => E0401,
        PortalBusy { .. } => E0402,
        PortalAmbiguous { .. } => E0403,
        NotCarried { .. } => E0005,
        Io(_) => E0002,
        KernelBind { .. } => E0002,
        DpswRefusal(refusal) => from refusal,
        DpseciRefusal(refusal) => from refusal,
        DeadOption(refusal) => from refusal,
        SeatCeilingExceeded(refusal) => from refusal,
        ShrinkBelowDraw(refusal) => from refusal,
        SwitchPortOverflow(overflow) => from overflow,
        DemuxIllegalEdge(edge) => from edge,
        DemuxInterfaceOverflow(overflow) => from overflow,
        ContainerDenied { attribution, .. } => from attribution,
        InterfaceNotBound { .. } => E0417,
        InterfaceBindDeferred { .. } => E0418,
        StillBound { .. } => E0419,
        MacNotTaken { .. } => E0420,
        LabelNotTaken { .. } => E0421,
        PlacementNotTaken { .. } => E0422,
        ConnectionNotTaken { .. } => E0423,
        StillConnected { .. } => E0424,
        EdgeDestroyOnly { .. } => E0427,
        DriverNotTaken { .. } => E0425,
        DriverOverrideNotTaken { .. } => E0426,
        SingleObjectExists { .. } => E0428,
        DriverTakesNoNewObject { .. } => E0430,
        PriorityCountsDiffer { .. } => E0429,
        ConnectedToItself { .. } => E0149,
        // A stopped verb's code is its cause's.
        Stopped(failure) => from failure,
    }
    open Refusal as REFUSAL_ROWS {
        // Shared by every site that names an undeclared tenant.
        TenantAbsent { .. } => E0101,
        MemberUnresolved { .. } => E0102,
        SelfMember { .. } => E0103,
        CoLocatedConstruct { .. } => E0104,
        Unanchored { .. } => E0105,
        Reserved { .. } => E0106,
        Foreign { .. } => E0107,
        DoubleClaimed { .. } => E0108,
        OverRate { .. } => E0109,
        FabricNotKernelForwarded { .. } => E0110,
        PortTenantMismatch { .. } => E0111,
        UnsupportedEdge { .. } => E0112,
        MacTableOverflow { .. } => E0113,
        FabricMemberOverflow { .. } => E0114,
        MacTableOnSoftwareFabric { .. } => E0115,
        EmptyFabric { .. } => E0116,
        UnknownRateClass { .. } => E0117,
        CoreBudgetExceeded { .. } => E0118,
        QueueEnvelopeExceeded { .. } => E0119,
        ExtraNotCompanion { .. } => E0120,
        ExtraNotPositive { .. } => E0121,
        CryptoFlowsNotPositive { .. } => E0122,
        CryptoFlowsOverDevice { .. } => E0123,
        Infeasible { .. } => E0124,
        UnpricedDataplane { .. } => E0125,
        HolderNotPublic { .. } => E0126,
        PoolChain { .. } => E0127,
        PoolDataplaneMismatch { .. } => E0128,
        LinkSelfLoop { .. } => E0129,
        RenameDoubleClaim { .. } => E0130,
        KernelDeclared => E0131,
        SteeringTenantUnresolved { .. } => E0132,
        UplinkUnresolved { .. } => E0133,
        ConsumerUnresolved { .. } => E0134,
        EmptySharedUplink { .. } => E0135,
        DuplicateConsumer { .. } => E0136,
        ConsumerOverflow { .. } => E0137,
        UplinkTenantMismatch { .. } => E0138,
    }
    closed dpsw::Refusal {
        VendorRecipeShape => E0140,
        UnbindableCfg => E0141,
    }
    closed dpseci::Refusal {
        QueueCountOutOfRange => E0143,
        PriorityCountMismatch => E0144,
        PriorityOutOfRange => E0145,
    }
    closed MuxRefusal {
        IllegalEdge(edge) => from edge,
        UplinkHeld { .. } => E0411,
        Drift(refusal) => from refusal,
    }
    closed dpdmux::Refusal {
        ImmutableDrift => E0412,
    }
    closed AdmissionRefusal {
        Pool { .. } => E0200,
        GlobalPool { .. } => E0201,
        Fdb { .. } => E0202,
    }
    closed Attribution {
        // Shared by the three option bits.
        PermissionGap { .. } => E0404,
        PoolExhaustion => E0405,
        LockGate => E0406,
        PluggedMove => E0407,
        FaceNotAssignable => E0408,
        ResidentPlugged => E0409,
        // The same restool check as `Error::RestoolGuard`, attributed to a container.
        RestoolClientGuard { .. } => E0401,
    }
    closed DriftCause {
        RebindDeclined => E0301,
        KernelChildBoundToVfio => E0413,
    }
    closed FailureDisposition {
        RolledBack(_) => E0501,
        Aborted { .. } => E0502,
    }
    // Shared by every unrepresentable option.
    struct DeadOptionRefusal => E0146;
    struct dpio::SeatCeilingExceeded => E0203;
    // Shared by the root and the child pools.
    struct pool_lifecycle::ShrinkBelowDraw => E0204;
    struct PortOverflow => E0142;
    // Shared by a plan's demux edge and a library connect's.
    struct dpdmux::IllegalEdge => E0147;
    struct dpdmux::InterfaceOverflow => E0148;
    struct ReifyRefusal => E0139;
    struct WireHeldRefusal => E0410;
    struct RebuildRefusal => E0504;
    // The disruption refusal is shared by every pass: the pass differs, not the reason.
    outcome Outcome {
        Converged => none,
        DeadlineExceeded { .. } => E0503,
        DisruptionRefused { .. } => E0300,
        RebuildRefused { refusals } => each refusals,
    }
    outcome ContainerOutcome {
        Converged => none,
        DisruptionRefused { .. } => E0300,
    }
    outcome PruneOutcome {
        Clean => none,
        ReportOnly { .. } => none,
        DisruptionRefused { .. } => E0300,
        Pruned { .. } => none,
        Refused { attribution, .. } => from attribution,
    }
    outcome RootDpniPruneOutcome {
        Clean => none,
        ReportOnly { .. } => none,
        DisruptionRefused { .. } => E0300,
        Pruned { .. } => none,
    }
    outcome SwitchOutcome {
        Converged => none,
        DisruptionRefused { .. } => E0300,
    }
    outcome DemuxOutcome {
        Converged => none,
        DisruptionRefused { .. } => E0300,
        Refused { refusal, .. } => from refusal,
        Unobservable { labels } => E0414 labels,
    }
    outcome FamilyPruneOutcome {
        Clean { .. } => none,
        ReportOnly { .. } => none,
        DisruptionRefused { .. } => E0300,
        Pruned { .. } => none,
    }
    outcome PoolOutcome {
        Converged => none,
        DisruptionRefused { .. } => E0300,
        ShrinkRefused { refusal } => from refusal,
    }
    outcome PopulationOutcome {
        Converged => none,
        DisruptionRefused { .. } => E0300,
        DriftRefused { cause, .. } => from cause,
        ShrinkRefused { refusal, .. } => from refusal,
    }
    outcome LinkOutcome {
        Converged => none,
        DisruptionRefused { .. } => E0300,
        RewireRefused { refusals } => each refusals,
    }
    outcome Gate {
        Admitted(..) => none,
        Refused(refusal) => from refusal,
    }
    outcome GateRefusal {
        Compile(refusals) => each refusals,
        Incomplete(refusal) => from refusal,
        Admission(refusals) => each refusals,
    }
}

/// A verb that stopped after its create landed has the code of the cause that stopped it.
impl Coded for Box<VerbFailure> {
    fn code(&self) -> Code {
        self.cause.code()
    }
}

// The catch-all arm of an open type cannot be reached from here: every variant the library
// publishes has a row, as the list comparisons below prove. It answers only for a variant the
// library adds after this table was built.
#[cfg(test)]
mod tests {
    use dpaa2_api::core::error::{ERROR_VARIANTS, Error};
    use dpaa2_api::core::family::Family;
    use dpaa2_api::families::dpsw;
    use dpaa2_api::intent::refuse::{REFUSAL_VARIANTS, Refusal};
    use dpaa2_api::plan::Class;
    use dpaa2_api::plan::admission::AdmissionRefusal;
    use dpaa2_api::plan::dprc::{Attribution, OptionBit};
    use dpaa2_tools::GateRefusal;
    use dpaa2_tools::orchestration::passes::{DriftCause, LinkOutcome, Outcome};

    use super::{Code, Coded, Codes, ERROR_ROWS, RAISED_BY_CONTEXT, REFUSAL_ROWS, ROW_CODES};
    use crate::error::catalogue;

    /// The names of `published` that `covered` lacks.
    fn uncovered<'a>(published: &[&'a str], covered: &[&str]) -> Vec<&'a str> {
        published
            .iter()
            .copied()
            .filter(|name| !covered.contains(name))
            .collect()
    }

    #[test]
    fn every_error_variant_has_a_row() {
        let missing = uncovered(&ERROR_VARIANTS, ERROR_ROWS);
        assert!(
            missing.is_empty(),
            "Error variants with no row: {missing:?}"
        );
    }

    #[test]
    fn every_refusal_variant_has_a_row() {
        let missing = uncovered(&REFUSAL_VARIANTS, REFUSAL_ROWS);
        assert!(
            missing.is_empty(),
            "Refusal variants with no row: {missing:?}"
        );
    }

    #[test]
    fn the_comparison_names_a_variant_with_no_row() {
        assert_eq!(
            uncovered(&["Backend", "Parse", "Config"], &["Backend", "Config"]),
            ["Parse"]
        );
    }

    #[test]
    fn every_row_code_is_catalogued() {
        let codes = ROW_CODES.iter().flatten().copied();
        for code in codes.chain(RAISED_BY_CONTEXT.iter().map(|code| code.0)) {
            assert!(
                catalogue::lookup(code).is_some(),
                "{code} is not catalogued"
            );
        }
    }

    #[test]
    fn every_catalogue_code_is_given() {
        for entry in catalogue::entries() {
            let code = entry.code.as_str();
            let given = ROW_CODES.contains(&Some(code))
                || RAISED_BY_CONTEXT.iter().any(|raised| raised.0 == code);
            assert!(given, "{code} is given by no row and raised by no context");
        }
    }

    #[test]
    fn library_values_get_their_codes() {
        assert_eq!(Refusal::KernelDeclared.code().to_string(), "E0131");
        assert_eq!(
            Attribution::LockGate.code().entry().title,
            "container-locked"
        );
        assert_eq!(
            Error::from(dpsw::Refusal::UnbindableCfg).code(),
            dpsw::Refusal::UnbindableCfg.code()
        );
        let denied = Error::ContainerDenied {
            label: "router".into(),
            attribution: Attribution::PermissionGap {
                bit: OptionBit::Alloc,
            },
        };
        assert_eq!(denied.code(), Code("E0404"));
        assert_eq!(Error::Config("bad".into()).code(), Code("E0100"));
    }

    #[test]
    fn each_admission_refusal_has_its_own_code() {
        let pool = AdmissionRefusal::Pool {
            family: Family::Dpbp,
            draw: 2,
            headroom: 1,
        };
        let board = AdmissionRefusal::GlobalPool {
            family: Family::Dpbp,
            draw: 2,
            headroom: 1,
        };
        let fdb = AdmissionRefusal::Fdb {
            draw: 2,
            headroom: 1,
        };
        assert_eq!(pool.code(), Code("E0200"));
        assert_eq!(board.code(), Code("E0201"));
        assert_ne!(pool.code(), board.code());
        assert_eq!(fdb.code(), Code("E0202"));
        assert_eq!(
            GateRefusal::Admission(vec![board, pool]).codes(),
            [Code("E0201"), Code("E0200")]
        );
    }

    #[test]
    fn a_disruption_refusal_has_one_code_in_every_pass() {
        let headline = Class::Disruptive;
        let allowed = Class::Hitless;
        let run = Outcome::DisruptionRefused { headline, allowed };
        let link = LinkOutcome::DisruptionRefused { headline, allowed };
        assert_eq!(run.codes(), [Code("E0300")]);
        assert_eq!(link.codes(), run.codes());
        assert_eq!(Outcome::Converged.codes(), Vec::new());
    }

    #[test]
    fn the_two_drift_causes_have_different_codes() {
        assert_eq!(DriftCause::RebindDeclined.code(), Code("E0301"));
        assert_eq!(DriftCause::KernelChildBoundToVfio.code(), Code("E0413"));
    }

    #[test]
    fn a_no_resources_status_while_acting_is_an_overcommit() {
        let status = Error::McStatus { status: 0x8 };
        let inferred = Error::PortalAmbiguous {
            errno: 12,
            status: Some(0x8),
        };
        let other = Error::McStatus { status: 0x4 };
        assert_eq!(super::code_while_acting(&status), Code("E0500"));
        assert_eq!(super::code_while_acting(&inferred), Code("E0500"));
        assert_eq!(status.code(), Code("E0400"));
        assert_eq!(inferred.code(), Code("E0403"));
        assert_eq!(super::code_while_acting(&other), Code("E0400"));
    }
}
