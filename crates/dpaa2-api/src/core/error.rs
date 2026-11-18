//! The shared error type for backend and config operations.

use thiserror::Error;

/// Errors surfaced by the southbound and northbound ports.
///
/// The pure reconciler itself performs no I/O and does not fail; this type is for
/// the adapters (`McControl`, `KernelControl`, `ConfigSource`) and the shell.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// An underlying command or backend invocation failed.
    #[error("backend failure: {0}")]
    Backend(String),

    /// The backend produced output that could not be parsed.
    #[error("failed to parse backend output: {0}")]
    Parse(String),

    /// The configuration was malformed or failed validation.
    #[error("invalid configuration: {0}")]
    Config(String),

    /// An MC firmware command was refused with a non-OK status. Carries the raw MC
    /// status byte for the core to judge — the adapter reports it, it does not classify
    /// (design D4; ADR-0003). The status→cause mapping lives once, core-side, in
    /// [`dprc::Refusal::mc_status`](crate::families::dprc::Refusal::mc_status) and
    /// [`dprc_plan::attribute_mc`](crate::plan::dprc::attribute_mc).
    #[error("MC command refused with status {status:#04x}")]
    McStatus {
        /// The raw MC status byte restool surfaced (e.g. `0x4`/`0x6`/`0x8`).
        status: u8,
    },

    /// restool refused an operation with its own client-side guard, before issuing any
    /// MC command (e.g. the plugged-move guard, `docs/baseline/dprc.md` DPRC-I3).
    /// Kept distinct from [`Error::McStatus`] so the core can attribute it to
    /// [`dprc_plan::Attribution::RestoolClientGuard`](crate::plan::dprc::Attribution::RestoolClientGuard)
    /// (design D4; ADR-0003).
    #[error("restool client-side refusal: {detail}")]
    RestoolGuard {
        /// The restool guard message, verbatim for the operator.
        detail: String,
    },

    /// The MC portal stayed busy for the whole bounded retry window, on either backend.
    /// restool fails at `open()` while a concurrent opener holds the root `/dev/dprc.N`
    /// (V-CONC-1 rev 1; ADR-0006 single-writer); the ioctl path sees `EBUSY` from the
    /// kernel portal or the MC (mc-portal-backend design D9). Either way nothing ran on the
    /// MC, so the backend resent the identical command (ADR-0018 — retry policy lives in
    /// `dpaa2-mc`; bead dpaa2-controlplane-f59); this is the honest give-up once the window
    /// did not clear, never a fabricated MC verdict. Distinct from [`Error::RestoolGuard`]:
    /// a guard is a decided refusal, this is a transient an operator can re-run.
    #[error("MC portal busy after {attempts} attempts: {detail}")]
    PortalBusy {
        /// How many attempts were made before giving up.
        attempts: u32,
        /// The verbatim busy diagnostic (e.g. restool's `open() failed : Invalid argument`).
        detail: String,
    },

    /// The portal refused, but the kernel pre-judged the MC status into an errno and
    /// copied no response back, so whether the firmware or the kernel answered is
    /// undecidable (mc-portal-backend design D9). It stays typed rather than folding into
    /// a backend failure, as the six-verdict precedent in `dpaa2-mc`'s equivalence module
    /// rules for the kernel-vs-firmware pair. Distinct from [`Error::McStatus`], a status
    /// the backend actually surfaced, and from [`Error::PortalBusy`], where nothing was
    /// decided.
    #[error("MC portal refused with errno {errno} and no status copied back")]
    PortalAmbiguous {
        /// The errno the failed portal ioctl returned.
        errno: i32,
        /// The MC status byte the errno statically maps back to, when exactly one does;
        /// re-derived, never copied back.
        status: Option<u8>,
    },

    /// The portal backend does not carry this method yet. Campaign-scoped: the variant
    /// retires when restool demotes (mc-portal-backend design D5).
    #[error("the portal backend does not carry `{method}` yet")]
    NotCarried {
        /// The method or method shape that is not carried.
        method: &'static str,
    },

    /// An I/O error occurred.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}
