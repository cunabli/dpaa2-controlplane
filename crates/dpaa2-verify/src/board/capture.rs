//! The passive ioctl-payload capture tap (dpsw-typestate D7; ADR-0004 §6/§8).
//!
//! A board sitting records the 64-byte MC command and response of every
//! `SEND_MC_COMMAND` ioctl with a system-wide bpftrace program filtered on the
//! one request value and on its writers: `comm == "restool"` or the harness's
//! own pid, so the payloads of both backends cross the tap
//! (mc-portal-backend design D10). The widened predicate and the v2 line
//! format need a re-blessed self-test capture at the first sitting that runs
//! them. This module is the
//! offline half — it parses that recorder's text into typed per-step records and
//! serializes them as the `mc-portal-backend` (#10) encode-fixture corpus — and
//! the live half: the `Recorder` seam the driver brackets each step with, its
//! null and bpftrace implementations.
//!
//! The tap never judges. A `PortalStep` keeps the raw command and response
//! bytes and lifts only the two header fields #10's decode is anchored on (the
//! command id and the token); the full decode is #10's own work.
//!
//! The recorder's grammar comes in two versions. The banked v1 corpora hold
//! `CMD fd=<n> <64 bytes>` and `RSP ret=<n> <64 bytes>`, a CMD immediately
//! before its RSP. The v2 program writes keyed fields, `comm` last before the
//! byte field: `CMD ns=<n> cpu=<n> pid=<n> tid=<n> fd=<n> comm=<text> <64 bytes>`
//! and the same with `ret=<n>` for RSP. A v2 RSP pairs with the open CMD of its
//! own tid, so interleaved writers pair exactly; an unknown key is reserved and
//! ignored. A comm may hold spaces, so the 64-byte frame law picks the one
//! split between comm and byte field. An RSP whose `ret` is negative is a
//! refusal. In the banked corpora, tapped at the ioctl, its byte field is the
//! unmodified command; the `mc_send_command` tap (tier-c-families design D6)
//! prints the kernel's copy instead, whose header carries the firmware-written
//! STATUS byte.
//!
//! In the byte field — bpftrace `%r` escaping — a printable ASCII byte prints
//! literally including backslash printed as a single `\` (board-observed, v0.23.2, 2026-10-18); every other byte prints as `\xNN`
//! (two lowercase hex digits).

use std::collections::HashMap;
use std::fs::File;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use dpaa2_hal::core::portal::SEND_MC_COMMAND;

/// The one ioctl request the tap filters on — `dpaa2-hal`'s pinned
/// `SEND_MC_COMMAND` (`_IOWR('R', 0xE0, 64)` = `0xc040_52e0`), derived from the
/// transport so the filter and the portal can never drift (dpsw-typestate D7).
// The cast is portability, not identity: `c_ulong` is u64 on the board targets.
#[allow(clippy::unnecessary_cast)]
pub const MC_IOCTL_CMD: u64 = SEND_MC_COMMAND as u64;

/// The MC command frame length restool's ioctl carries (restool
/// `mc_v10/fsl_mc_cmd.h`: `u64 header` + `u64 params[7]`).
const FRAME_LEN: usize = 64;

/// One MC command captured whole: the restool-sent command bytes and the
/// kernel-written response, plus the two header fields #10's decode anchors on
/// (restool `mc_v10` header layout).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PortalStep {
    /// The file descriptor the CMD ioctl was issued on.
    pub fd: i64,
    /// The value the RSP ioctl returned.
    pub ret: i64,
    /// MC command id — little-endian u16 at header bytes `[6,7]`.
    pub cmd_id: u16,
    /// MC token — little-endian u16 at header bytes `[4,5]`, granted by
    /// `DPRC_OPEN` and carried by every later command.
    pub token: u16,
    /// The 64 command bytes, lowercase hex.
    #[serde(with = "hexbytes")]
    pub cmd: Vec<u8>,
    /// The 64 response bytes, lowercase hex; a refusal's are the echoed command
    /// in an ioctl-level capture, and the command under the firmware-written
    /// header in an `mc_send_command` capture (tier-c-families design D6).
    #[serde(with = "hexbytes")]
    pub rsp: Vec<u8>,
    /// The CMD's monotonic timestamp in ns; v2 lines only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ns: Option<u64>,
    /// The CPU the CMD ran on; v2 lines only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu: Option<u32>,
    /// The writer's pid; v2 lines only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// The writer's tid, the v2 pairing key; v2 lines only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tid: Option<u32>,
    /// The writer's comm; v2 lines only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comm: Option<String>,
}

impl PortalStep {
    /// The positive errno of a refused ioctl (`ret` negative), `None` when answered.
    #[must_use]
    pub fn refusal(&self) -> Option<i32> {
        (self.ret < 0).then(|| i32::try_from(-self.ret).unwrap_or(i32::MAX))
    }
}

/// A suite's captured corpus: the per-step records in capture order.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Corpus {
    /// The captured MC commands, one per `CMD`/`RSP` pair.
    pub steps: Vec<PortalStep>,
}

impl Corpus {
    /// Parses the recorder's output into a corpus, in CMD order. Strict: a v1
    /// CMD must be immediately followed by its RSP, and a v2 CMD by an RSP of its
    /// own tid before that tid's next CMD, so an unpaired CMD (or an RSP with no
    /// CMD) is an error, not a skipped line. Blank lines are ignored, as is
    /// bpftrace's one `Attaching <n> probe(s)...` banner — it rides stdout into
    /// every genuine capture (board sitting 2026-10-18, v0.23.2), so tolerating
    /// exactly that line keeps the self-test parse honest; any other
    /// non-`CMD`/`RSP` line is an error.
    ///
    /// # Errors
    ///
    /// Returns the first grammar breach, naming the line: a broken pair, a byte
    /// field that is not exactly 64 bytes, or a line that is neither kind.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut steps: Vec<PortalStep> = Vec::new();
        let mut pending: Option<(i64, Vec<u8>)> = None;
        let mut open: HashMap<u32, usize> = HashMap::new();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim_end_matches('\r');
            if line.trim().is_empty() {
                continue;
            }
            if line.starts_with("Attaching ")
                && (line.ends_with("probe...") || line.ends_with("probes..."))
            {
                continue;
            }
            let at = n + 1;
            if let Some(rest) = line.strip_prefix("CMD fd=") {
                if pending.is_some() {
                    return Err(format!("line {at}: a CMD with no RSP before the next CMD"));
                }
                pending = Some(split_field(rest, at)?);
            } else if let Some(rest) = line.strip_prefix("RSP ret=") {
                let (fd, cmd) = pending
                    .take()
                    .ok_or_else(|| format!("line {at}: an RSP with no preceding CMD"))?;
                let (ret, rsp) = split_field(rest, at)?;
                steps.push(PortalStep {
                    fd,
                    ret,
                    cmd_id: le16(&cmd, 6),
                    token: le16(&cmd, 4),
                    cmd,
                    rsp,
                    ns: None,
                    cpu: None,
                    pid: None,
                    tid: None,
                    comm: None,
                });
            } else if let Some(rest) = line.strip_prefix("CMD ") {
                let v2 = Keyed::parse(rest, "fd", at)?;
                if open.insert(v2.tid, steps.len()).is_some() {
                    return Err(format!(
                        "line {at}: a CMD with no RSP before the next CMD on tid {}",
                        v2.tid
                    ));
                }
                steps.push(PortalStep {
                    fd: v2.count,
                    ret: 0,
                    cmd_id: le16(&v2.frame, 6),
                    token: le16(&v2.frame, 4),
                    cmd: v2.frame,
                    rsp: Vec::new(),
                    ns: Some(v2.ns),
                    cpu: Some(v2.cpu),
                    pid: Some(v2.pid),
                    tid: Some(v2.tid),
                    comm: Some(v2.comm),
                });
            } else if let Some(rest) = line.strip_prefix("RSP ") {
                let v2 = Keyed::parse(rest, "ret", at)?;
                let i = open.remove(&v2.tid).ok_or_else(|| {
                    format!("line {at}: an RSP with no preceding CMD on tid {}", v2.tid)
                })?;
                steps[i].ret = v2.count;
                steps[i].rsp = v2.frame;
            } else {
                return Err(format!(
                    "line {at}: neither a CMD nor an RSP line: {line:?}"
                ));
            }
        }
        if pending.is_some() {
            return Err("trailing CMD with no RSP".to_owned());
        }
        if let Some(tid) = open.keys().min() {
            return Err(format!("trailing CMD with no RSP on tid {tid}"));
        }
        Ok(Self { steps })
    }

    /// The corpus as pretty JSON, the committed-beside-results fixture form.
    ///
    /// # Errors
    ///
    /// Returns the serializer error (a `Vec<u8>` that is not valid; never, in
    /// practice).
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }
}

/// Splits a `<n> <escaped 64 bytes>` tail into the leading integer and the
/// decoded 64-byte frame.
fn split_field(rest: &str, at: usize) -> Result<(i64, Vec<u8>), String> {
    let (num, payload) = rest
        .split_once(' ')
        .ok_or_else(|| format!("line {at}: no byte field after the count"))?;
    let n: i64 = num
        .parse()
        .map_err(|_| format!("line {at}: bad integer {num:?}"))?;
    Ok((n, unescape(payload, at)?))
}

/// One v2 line's keyed fields and decoded frame; `count` is the CMD's `fd` or
/// the RSP's `ret`.
struct Keyed {
    ns: u64,
    cpu: u32,
    pid: u32,
    tid: u32,
    count: i64,
    comm: String,
    frame: Vec<u8>,
}

impl Keyed {
    /// Parses `key=value ... comm=<text> <64 bytes>`. Keys before `comm` are
    /// single tokens; an unknown one is reserved and skipped. The comm is at
    /// most 15 bytes and may hold spaces, so every split within that bound is
    /// tried and exactly one must decode to 64 bytes.
    fn parse(rest: &str, count_key: &str, at: usize) -> Result<Self, String> {
        let (keys, tail) = rest
            .split_once("comm=")
            .ok_or_else(|| format!("line {at}: no comm field"))?;
        let mut fields: HashMap<&str, &str> = HashMap::new();
        for token in keys.split_whitespace() {
            let (key, value) = token
                .split_once('=')
                .ok_or_else(|| format!("line {at}: {token:?} is not a key=value field"))?;
            fields.insert(key, value);
        }
        let num = |key: &str| -> Result<i64, String> {
            let value = fields
                .get(key)
                .ok_or_else(|| format!("line {at}: no {key} field"))?;
            value
                .parse()
                .map_err(|_| format!("line {at}: bad integer {key}={value:?}"))
        };
        let narrow = |key: &str| -> Result<u32, String> {
            u32::try_from(num(key)?).map_err(|_| format!("line {at}: {key} out of range"))
        };
        let ns = u64::try_from(num("ns")?).map_err(|_| format!("line {at}: ns out of range"))?;
        let (cpu, pid, tid, count) = (
            narrow("cpu")?,
            narrow("pid")?,
            narrow("tid")?,
            num(count_key)?,
        );
        let mut readings = tail
            .match_indices(' ')
            .take_while(|(i, _)| *i <= 15)
            .filter_map(|(i, _)| Some((&tail[..i], unescape(&tail[i + 1..], at).ok()?)));
        match (readings.next(), readings.next()) {
            (Some((comm, frame)), None) => Ok(Self {
                ns,
                cpu,
                pid,
                tid,
                count,
                comm: comm.to_owned(),
                frame,
            }),
            (None, _) => Err(format!(
                "line {at}: no comm split leaves a {FRAME_LEN}-byte field"
            )),
            (Some(_), Some(_)) => Err(format!(
                "line {at}: several comm splits leave a {FRAME_LEN}-byte field"
            )),
        }
    }
}

/// Decodes one bpftrace `%r` byte field into its 64-byte frame under rule R3
/// (bead dpaa2-controlplane-lah.21). A raw `\` is always one 0x5c byte, so a
/// doubled `\\xNN` is `[0x5c, NN]`. The one ambiguous spelling is a `\xHH`
/// run: one escaped byte, or a raw 0x5c then printable `xHH`, three bytes
/// longer. Reading every run as an escape gives the shortest decode, and the
/// 64-byte frame law fixes how many runs must be literal. Only "none" or
/// "all" names one reading; any other count has zero or several 64-byte
/// readings and fails loudly naming the line.
fn unescape(s: &str, at: usize) -> Result<Vec<u8>, String> {
    let b = s.as_bytes();
    let is_run = |i: usize| {
        b[i] == b'\\'
            && b.get(i + 1) == Some(&b'x')
            && i + 3 < b.len()
            && hexpair(b[i + 2], b[i + 3]).is_some()
    };
    // A run holds no backslash past its first byte, so runs never overlap.
    let runs = (0..b.len()).filter(|&i| is_run(i)).count();
    let shortest = b.len() - 3 * runs;
    let literal = match FRAME_LEN.checked_sub(shortest) {
        Some(0) => false,
        Some(d) if runs > 0 && d == 3 * runs => true,
        Some(d) if d % 3 == 0 && d / 3 < runs => {
            return Err(format!(
                "line {at}: several readings of the byte field are {FRAME_LEN} bytes \
                 ({} of {runs} \\xHH runs literal)",
                d / 3
            ));
        }
        _ => {
            return Err(format!(
                "line {at}: no reading of the byte field gives the expected {FRAME_LEN} bytes \
                 ({runs} \\xHH runs, shortest {shortest})"
            ));
        }
    };
    let mut out = Vec::with_capacity(FRAME_LEN);
    let mut i = 0;
    while i < b.len() {
        if !literal && is_run(i) {
            out.push(hexpair(b[i + 2], b[i + 3]).unwrap_or_default());
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Ok(out)
}

/// A little-endian u16 at `frame[at..at+2]`; the frame is always 64 bytes here.
fn le16(frame: &[u8], at: usize) -> u16 {
    u16::from(frame[at]) | (u16::from(frame[at + 1]) << 8)
}

/// The byte two lowercase-or-uppercase hex digits spell, or `None`.
fn hexpair(hi: u8, lo: u8) -> Option<u8> {
    let d = |c: u8| (c as char).to_digit(16);
    u8::try_from((d(hi)? << 4) | d(lo)?).ok()
}

/// Lowercase hex of a byte slice.
fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(char::from_digit(u32::from(b >> 4), 16).unwrap_or('0'));
        s.push(char::from_digit(u32::from(b & 0xf), 16).unwrap_or('0'));
    }
    s
}

/// Bytes from a lowercase hex string.
fn from_hex(s: &str) -> Result<Vec<u8>, String> {
    let b = s.as_bytes();
    if !b.len().is_multiple_of(2) {
        return Err("odd-length hex".to_owned());
    }
    (0..b.len())
        .step_by(2)
        .map(|i| hexpair(b[i], b[i + 1]).ok_or_else(|| format!("bad hex {:?}", &s[i..i + 2])))
        .collect()
}

/// Serde glue serializing the raw frames as hex strings so the committed
/// corpus is a readable byte-level fixture (ADR-0004 §6).
pub(crate) mod hexbytes {
    pub fn serialize<S: serde::Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&super::to_hex(bytes))
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let s = <String as serde::Deserialize>::deserialize(d)?;
        super::from_hex(&s).map_err(serde::de::Error::custom)
    }
}

/// The per-step capture seam (dpsw-typestate D7). The driver brackets each
/// probe step with a recorder; the tap is observation-only and must never
/// alter the driven step, so the recorder runs the step verbatim between its
/// start and stop.
pub trait Recorder {
    /// Proves the whole chain before any mutating step: the recorder is
    /// present, its probes attach, and a read-only self-query yields at least
    /// one CMD/RSP pair. A failure is named and loud (never a silent empty
    /// corpus — the mbt-harness dead-tap scenario).
    ///
    /// # Errors
    ///
    /// Returns the named refusal when any link of the chain is missing.
    fn preamble(&mut self) -> Result<(), String>;

    /// Records one step: starts the recorder and waits for its attach banner,
    /// runs `run` (the step's unchanged argv) only once attached, then stops
    /// the recorder and banks its payload under `tag`.
    ///
    /// # Errors
    ///
    /// Returns a named error — without running the step — when the recorder
    /// does not attach within the bound (the attach race is real).
    fn step(&mut self, tag: &str, run: &mut dyn FnMut()) -> Result<(), String>;
}

/// The null recorder: capture off. It runs the step and nothing else, so a
/// tapped and an untapped run drive byte-identical steps.
pub struct NullRecorder;

impl Recorder for NullRecorder {
    fn preamble(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn step(&mut self, _tag: &str, run: &mut dyn FnMut()) -> Result<(), String> {
        run();
        Ok(())
    }
}

/// The attach-banner wait bound: ten one-second polls of the recorder's
/// output. A timeout is a loud failure, not a shorter capture.
const ATTACH_POLLS: u32 = 10;

/// The longest sanitized tag [`sanitize_tag`] keeps in a capture filename;
/// the driver's `{i:02}-` index prefix survives this bound, so names stay
/// unique and ordered even when long labels share a prefix (ADR-0004 §6).
const TAG_MAX: usize = 60;

/// Maps a tag to its filesystem-safe filename stem: ASCII `[A-Za-z0-9._-]`
/// is kept, every other character maps to `-`, and the result is truncated
/// to [`TAG_MAX`]. The human-readable tag stays untouched in error messages;
/// only the on-disk name is sanitized, so a label carrying a `/` names a flat
/// file rather than a nonexistent subdirectory (dpsw-typestate D7).
fn sanitize_tag(tag: &str) -> String {
    tag.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .take(TAG_MAX)
        .collect()
}

/// The sanitized `capture-<tag>.<suffix>` file name one bracket banks under the
/// results directory.
#[must_use]
pub fn capture_file(tag: &str, suffix: &str) -> String {
    format!("capture-{}.{suffix}", sanitize_tag(tag))
}

/// The live recorder: a system-wide bpftrace program on the ioctl tracepoints
/// and `mc_send_command`, filtered to `SEND_MC_COMMAND` from restool and this harness. One instance per
/// sitting; it spawns a fresh bpftrace per bracket so each bracket's payload is a
/// file of its own
/// (`capture-<tag>.mc` under the results directory). Both the `bpftrace` and
/// `restool` program paths are constructor seams so the preamble is testable
/// with no board.
///
/// The `<tag>` is routed through `sanitize_tag` into a filesystem-safe,
/// bounded stem, and the driver index-prefixes the label (`{i:02}-<label>`),
/// so the committed fixture corpus (ADR-0004 §6) has deterministic,
/// collision-free names even when labels carry slashes or share a long prefix.
pub struct BpftraceRecorder {
    bpftrace: PathBuf,
    results: PathBuf,
    restool: PathBuf,
}

impl BpftraceRecorder {
    /// A recorder spawning `bpftrace` and writing per-step files under
    /// `results`. The self-test probe program defaults to `restool`.
    pub fn new(bpftrace: impl Into<PathBuf>, results: impl Into<PathBuf>) -> Self {
        Self {
            bpftrace: bpftrace.into(),
            results: results.into(),
            restool: PathBuf::from("restool"),
        }
    }

    /// Overrides the self-test probe program (`restool` by default) so the
    /// preamble's spawn path is testable with no board.
    #[cfg(test)]
    pub(crate) fn with_restool(mut self, restool: impl Into<PathBuf>) -> Self {
        self.restool = restool.into();
        self
    }

    /// The bpftrace program text (the recorder's grammar lives in the module
    /// docs). System-wide tracepoints, so restool children are seen with no
    /// follow-forks logic; the harness's own pid admits the portal backend's
    /// frames (mc-portal-backend design D10).
    ///
    /// The frames are read below the errno-flattening ioctl surface
    /// (tier-c-families design D6): the ioctl entry only stashes the gate
    /// (`@p`, the non-null user pointer) and the fd by tid, and the pair is
    /// printed from the kernel's own `struct fsl_mc_command`, the second
    /// argument of `mc_send_command(mc_io, cmd)`. On return that struct holds
    /// the firmware-written header even on a refusal, where the uapi skips
    /// `copy_to_user` (`fsl-mc-uapi.c:466-471`, `mc-sys.c:134-135`), so a
    /// refused RSP carries the true STATUS byte. `ret` is the int the kernel's
    /// status-to-errno table returns (`mc-sys.c:46-66,275-285`), 0 or a
    /// negative errno, cast to 32 bits because only the low half of the
    /// return register is defined. Keying the kprobes on the entry stash keeps
    /// in-kernel callers on other threads out; the ioctl exit clears every
    /// stash, so an ioctl the uapi refuses before sending prints no pair.
    fn program() -> String {
        let harness = std::process::id();
        format!(
            "tracepoint:syscalls:sys_enter_ioctl /(comm == \"restool\" || pid == {harness}) && args->cmd == {MC_IOCTL_CMD:#x}/ \
             {{ @p[tid] = args->arg; @fd[tid] = args->fd; }} \
             kprobe:mc_send_command /@p[tid] != 0/ \
             {{ @k[tid] = arg1; printf(\"CMD ns=%llu cpu=%d pid=%d tid=%d fd=%d comm=%s %r\\n\", \
             nsecs, cpu, pid, tid, @fd[tid], comm, buf(arg1, 64)); }} \
             kretprobe:mc_send_command /@k[tid] != 0/ \
             {{ printf(\"RSP ns=%llu cpu=%d pid=%d tid=%d ret=%d comm=%s %r\\n\", \
             nsecs, cpu, pid, tid, (int32)retval, comm, buf(@k[tid], 64)); @k[tid] = 0; }} \
             tracepoint:syscalls:sys_exit_ioctl /@p[tid] != 0/ \
             {{ @p[tid] = 0; @fd[tid] = 0; @k[tid] = 0; }} \
             END {{ clear(@p); clear(@fd); clear(@k); }}"
        )
    }

    /// The sanitized `capture-<tag>.<suffix>` path under the results
    /// directory — the one seam both the start and attach reads build their
    /// names through (dpsw-typestate D7).
    fn capture_path(&self, tag: &str, suffix: &str) -> PathBuf {
        self.results.join(capture_file(tag, suffix))
    }

    /// Spawns a recorder writing stdout to `<tag>.mc` and stderr to
    /// `<tag>.err`, then waits for bpftrace's `Attaching` banner.
    fn start(&self, tag: &str) -> Result<(Child, PathBuf), String> {
        let out_path = self.capture_path(tag, "mc");
        let err_path = self.capture_path(tag, "err");
        let out = File::create(&out_path).map_err(|e| format!("capture {tag}: {e}"))?;
        let err = File::create(&err_path).map_err(|e| format!("capture {tag}: {e}"))?;
        let child = Command::new(&self.bpftrace)
            .arg("-e")
            .arg(Self::program())
            .stdout(Stdio::from(out))
            .stderr(Stdio::from(err))
            .spawn()
            .map_err(|e| {
                format!(
                    "capture tap requested but bpftrace ({}) failed to spawn: {e} (dpsw-typestate D7)",
                    self.bpftrace.display()
                )
            })?;
        for _ in 0..ATTACH_POLLS {
            if self.attached(tag) {
                return Ok((child, out_path));
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        Ok((child, out_path))
    }

    /// Whether the recorder has attached. bpftrace's `Attaching` banner moved
    /// between streams across versions (board sitting 2026-10-18, v0.23.2 put
    /// it on stdout, not stderr), so either the `.mc` (stdout) or the `.err`
    /// (stderr) file carrying it counts as attached (dpsw-typestate D7).
    fn attached(&self, tag: &str) -> bool {
        let shows = |suffix: &str| {
            std::fs::read_to_string(self.capture_path(tag, suffix))
                .is_ok_and(|s| s.contains("Attaching"))
        };
        shows("mc") || shows("err")
    }

    /// SIGINT the recorder so bpftrace flushes, then reap it.
    fn stop(child: &mut Child) {
        let _ = Command::new("kill")
            .args(["-INT", &child.id().to_string()])
            .status();
        let _ = child.wait();
    }
}

/// Classifies a self-test capture (dpsw-typestate D7): `Ok` once it parsed to
/// at least one `CMD`/`RSP` pair; otherwise a named refusal that tells the two
/// failures apart — a grammar breach surfaces the parse error verbatim, while a
/// cleanly-parsed but empty corpus is the dead-tap refusal.
fn self_test_verdict(text: &str) -> Result<(), String> {
    match Corpus::parse(text) {
        Ok(c) if !c.steps.is_empty() => Ok(()),
        Ok(_) => Err(
            "capture self-test yielded no CMD/RSP pair — a dead tap (dpsw-typestate D7)".to_owned(),
        ),
        Err(e) => Err(format!(
            "capture self-test did not parse: {e} (dpsw-typestate D7)"
        )),
    }
}

impl Recorder for BpftraceRecorder {
    fn preamble(&mut self) -> Result<(), String> {
        Command::new(&self.bpftrace).arg("--version").output().map_err(|e| {
            format!(
                "capture tap requested but bpftrace ({}) is not runnable: {e} (dpsw-typestate D7)",
                self.bpftrace.display()
            )
        })?;
        let (mut child, out_path) = self.start("selftest")?;
        if !self.attached("selftest") {
            Self::stop(&mut child);
            return Err(
                "capture recorder did not attach within the bound (dpsw-typestate D7)".to_owned(),
            );
        }
        let probe = Command::new(&self.restool)
            .arg("dprc")
            .arg("list")
            .output()
            .map_err(|e| {
                format!(
                    "capture self-test could not run restool ({}): {e} (dpsw-typestate D7)",
                    self.restool.display()
                )
            });
        // ponytail: fixed 1s flush sleep; poll the capture file for the CMD/RSP pair if preambles ever flake here
        std::thread::sleep(std::time::Duration::from_secs(1));
        Self::stop(&mut child);
        probe?;
        let text = std::fs::read_to_string(&out_path).map_err(|e| {
            format!(
                "capture self-test could not read the capture file ({}): {e} (dpsw-typestate D7)",
                out_path.display()
            )
        })?;
        self_test_verdict(&text)
    }

    fn step(&mut self, tag: &str, run: &mut dyn FnMut()) -> Result<(), String> {
        let (mut child, _) = self.start(tag)?;
        if !self.attached(tag) {
            Self::stop(&mut child);
            return Err(format!(
                "capture recorder did not attach for step {tag} within the bound (dpsw-typestate D7)"
            ));
        }
        run();
        Self::stop(&mut child);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Serializes the stub-exec tests: one test's Command spawn forks while
    // another's stub .sh is still open for write, and the direct exec of that
    // script returns ETXTBSY (Text file busy).
    static STUB_EXEC: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A 64-byte MC frame: `prefix` then zeros (restool `mc_v10` layout).
    fn frame(prefix: &[u8]) -> [u8; FRAME_LEN] {
        let mut f = [0u8; FRAME_LEN];
        f[..prefix.len()].copy_from_slice(prefix);
        f
    }

    /// Genuine board capture (ADR-0004 §6; board capture 2026-10-17,
    /// `restool dprc list` — the 6.6.52 reference kernel with the tracing
    /// fragment, bpftrace v0.23.2):
    /// `GET_CONTAINER_ID`, `DPRC_OPEN` granting token 0x033e, the object walk,
    /// `DPRC_CLOSE`. The frames hold the genuine bytes; the recorder's `%r`
    /// text is reproduced through the reference escaper, so the fixture is
    /// exact (literal printable bytes and all) and cannot drift by miscount.
    fn board_fixture() -> String {
        let line = |tag: &str, f: &[u8; FRAME_LEN]| {
            let esc: String = f.iter().map(|&b| escape_byte(b)).collect();
            format!("{tag} {esc}\n")
        };
        [
            line(
                "CMD fd=3",
                &frame(&[0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x11, 0x83]),
            ),
            line(
                "RSP ret=0",
                &frame(&[
                    0xd1, 0, 0, 0, 0, 0, 0x11, 0x83, 0, 0, 0, 0, 0x0a, 0, 0, 0, 0x27,
                ]),
            ),
            line(
                "CMD fd=3",
                &frame(&[0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x51, 0x80, 0x01]),
            ),
            line(
                "RSP ret=0",
                &frame(&[0xd1, 0, 0, 0, 0x3e, 0x03, 0x51, 0x80, 0x01]),
            ),
            line(
                "CMD fd=3",
                &frame(&[0x00, 0x00, 0x01, 0x00, 0x3e, 0x03, 0x91, 0x15]),
            ),
            line(
                "RSP ret=0",
                &frame(&[0xd1, 0, 0, 0, 0x3e, 0x03, 0x91, 0x15, 0, 0, 0, 0, 0x61]),
            ),
            line(
                "CMD fd=3",
                &frame(&[0x00, 0x00, 0x01, 0x00, 0x3e, 0x03, 0xa1, 0x15]),
            ),
            line(
                "RSP ret=0",
                &frame(&[
                    0xd1, 0, 0, 0, 0x3e, 0x03, 0xa1, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0x57, 0x19,
                    0x01, 0x00, 0x07, 0, 0, 0, 0x08, 0, 0x05, 0, 0, 0, 0, 0, b'd', b'p', b'n',
                    b'i',
                ]),
            ),
            line(
                "CMD fd=3",
                &frame(&[0x00, 0x00, 0x01, 0x00, 0x3e, 0x03, 0x01, 0x80]),
            ),
            line(
                "RSP ret=0",
                &frame(&[0xd1, 0, 0, 0, 0x3e, 0x03, 0x01, 0x80]),
            ),
        ]
        .concat()
    }

    #[test]
    fn the_board_fixture_parses_to_the_lifted_header_fields() {
        let corpus = Corpus::parse(&board_fixture()).expect("fixture parses");
        assert_eq!(corpus.steps.len(), 5);
        for step in &corpus.steps {
            assert_eq!(step.cmd.len(), 64);
            assert_eq!(step.rsp.len(), 64);
        }
        // GET_CONTAINER_ID with no token yet; then DPRC_OPEN; then the walk
        // under the granted token 0x033e.
        assert_eq!(corpus.steps[0].cmd_id, 0x8311);
        assert_eq!(corpus.steps[0].token, 0x0000);
        assert_eq!(corpus.steps[1].cmd_id, 0x8051);
        assert_eq!(corpus.steps[2].cmd_id, 0x1591);
        assert_eq!(corpus.steps[2].token, 0x033e);
        assert_eq!(corpus.steps[3].cmd_id, 0x15a1);
        assert_eq!(corpus.steps[4].cmd_id, 0x8001);
        // GET_OBJ_COUNT answers 0x61 = 97 at the first param byte (offset 12).
        assert_eq!(corpus.steps[2].rsp[12], 0x61);
        // GET_OBJ RSP carries the family name "dpni" at the string offset.
        assert_eq!(&corpus.steps[3].rsp[32..36], b"dpni");
    }

    /// The committed verbatim recorder output — genuine bpftrace stdout, hand
    /// banked, not generated — is the ground truth for the escaping grammar
    /// (ADR-0004 §6; board capture 2026-10-17, `restool dprc list`). Parsing it
    /// must lift the same header fields, and the reference escaper applied to
    /// the parsed frames must reproduce the file byte-for-byte — so an escaping
    /// bug shared by the escaper and the parser cannot hide behind round-trip.
    #[test]
    fn the_committed_board_capture_parses_and_the_escaper_reproduces_it() {
        use std::fmt::Write as _;
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../models/board/V-DPSW-2/capture-dprc-list.mc"
        ))
        .expect("read committed capture fixture");
        let corpus = Corpus::parse(&text).expect("fixture parses");

        let ids: Vec<u16> = corpus.steps.iter().map(|s| s.cmd_id).collect();
        assert_eq!(ids, [0x8311, 0x8051, 0x1591, 0x15a1, 0x8001]);
        for step in &corpus.steps[2..] {
            assert_eq!(step.token, 0x033e, "token carried from the OPEN onward");
        }
        assert_eq!(corpus.steps[2].rsp[12], 0x61);
        assert_eq!(&corpus.steps[3].rsp[32..36], b"dpni");

        let mut rebuilt = String::new();
        for step in &corpus.steps {
            let esc = |f: &[u8]| -> String { f.iter().map(|&b| escape_byte(b)).collect() };
            let _ = writeln!(rebuilt, "CMD fd={} {}", step.fd, esc(&step.cmd));
            let _ = writeln!(rebuilt, "RSP ret={} {}", step.ret, esc(&step.rsp));
        }
        assert_eq!(
            rebuilt, text,
            "the reference escaper must reproduce bpftrace's bytes"
        );
    }

    #[test]
    fn a_literal_byte_decodes_to_itself() {
        // The RSP of GET_OBJ_COUNT holds a literal `a` (0x61) and `'` (0x27)
        // appears in the first RSP — both printable, printed verbatim by %r.
        let corpus = Corpus::parse(&board_fixture()).unwrap();
        assert_eq!(corpus.steps[0].rsp[16], 0x27);
    }

    #[test]
    fn the_corpus_round_trips_through_json() {
        let corpus = Corpus::parse(&board_fixture()).unwrap();
        let json = corpus.to_json().unwrap();
        let back: Corpus = serde_json::from_str(&json).unwrap();
        assert_eq!(corpus, back);
    }

    #[test]
    fn an_unpaired_cmd_is_an_error_not_a_skip() {
        let fx = board_fixture();
        let only_cmd = fx.lines().next().unwrap();
        assert!(Corpus::parse(only_cmd).unwrap_err().contains("CMD"));

        let two_cmds = format!("{only_cmd}\n{only_cmd}");
        assert!(Corpus::parse(&two_cmds).unwrap_err().contains("no RSP"));

        let orphan_rsp = fx.lines().nth(1).unwrap();
        assert!(
            Corpus::parse(orphan_rsp)
                .unwrap_err()
                .contains("no preceding CMD")
        );
    }

    /// One v2 line of `kind` (`CMD` with `fd=3`, `RSP` with `ret`) on `tid`.
    fn v2(kind: &str, tid: u32, ret: i64, comm: &str, f: &[u8; FRAME_LEN]) -> String {
        let count = if kind == "CMD" {
            "fd=3".to_owned()
        } else {
            format!("ret={ret}")
        };
        let esc: String = f.iter().map(|&b| escape_byte(b)).collect();
        format!("{kind} ns=1000{tid} cpu=2 pid=77 tid={tid} {count} comm={comm} {esc}\n")
    }

    /// An answered v2 pair lifts its keyed fields; a comm with a space and a
    /// payload with a literal space still split one way, and an unknown key is
    /// reserved and ignored.
    #[test]
    fn a_v2_pair_lifts_its_keyed_fields() {
        let mut cmd = frame(&[0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x11, 0x83]);
        cmd[20] = b' ';
        let rsp = frame(&[0xd1, 0, 0, 0, 0, 0, 0x11, 0x83]);
        let text = format!(
            "Attaching 2 probes...\n{}{}",
            v2("CMD", 9, 0, "my tool", &cmd).replace(" fd=3", " fd=3 later=x"),
            v2("RSP", 9, 0, "my tool", &rsp)
        );
        let corpus = Corpus::parse(&text).expect("v2 parses");
        let step = &corpus.steps[0];
        assert_eq!(
            (step.cmd.as_slice(), step.rsp.as_slice()),
            (&cmd[..], &rsp[..])
        );
        assert_eq!((step.fd, step.ret, step.cmd_id), (3, 0, 0x8311));
        assert_eq!(
            (step.ns, step.cpu, step.pid, step.tid),
            (Some(10009), Some(2), Some(77), Some(9))
        );
        assert_eq!(step.comm.as_deref(), Some("my tool"));
        assert_eq!(step.refusal(), None);
        let back: Corpus = serde_json::from_str(&corpus.to_json().unwrap()).unwrap();
        assert_eq!(corpus, back);
    }

    /// A refused v2 call (`ret=-13`) pairs on its tid; its byte field is the
    /// echoed command and the refusal is the errno.
    #[test]
    fn a_refused_v2_cmd_pairs_as_a_refusal() {
        let cmd = frame(&[0x00, 0x00, 0x01, 0x00, 0x3e, 0x03, 0xa1, 0x15]);
        let text = v2("CMD", 4, 0, "restool", &cmd) + &v2("RSP", 4, -13, "restool", &cmd);
        let step = Corpus::parse(&text).unwrap().steps.remove(0);
        assert_eq!(step.refusal(), Some(13));
        assert_eq!(step.rsp, step.cmd);
    }

    /// Two writers interleave: adjacency would hand tid 2's answer to tid 1's
    /// command; per-tid pairing keeps each pair whole, in CMD order.
    #[test]
    fn interleaved_v2_writers_pair_per_tid() {
        let a = frame(&[0, 0, 1, 0, 0, 0, 0x11, 0x83]);
        let b = frame(&[0, 0, 1, 0, 0, 0, 0x51, 0x80, 0x01]);
        let (ra, rb) = (
            frame(&[0xd1, 0, 0, 0, 0, 0, 0x11, 0x83]),
            frame(&[0xd1, 0, 0, 0, 0x3e, 0x03, 0x51, 0x80]),
        );
        let text = [
            v2("CMD", 1, 0, "restool", &a),
            v2("CMD", 2, 0, "dpaa2-verify", &b),
            v2("RSP", 2, 0, "dpaa2-verify", &rb),
            v2("RSP", 1, 0, "restool", &ra),
        ]
        .concat();
        let steps = Corpus::parse(&text).unwrap().steps;
        assert_eq!((steps[0].tid, steps[0].rsp.as_slice()), (Some(1), &ra[..]));
        assert_eq!((steps[1].tid, steps[1].rsp.as_slice()), (Some(2), &rb[..]));
        let esc = |f: &[u8; FRAME_LEN]| -> String { f.iter().map(|&b| escape_byte(b)).collect() };
        let adjacent = format!(
            "CMD fd=3 {}\nCMD fd=3 {}\nRSP ret=0 {}\nRSP ret=0 {}\n",
            esc(&a),
            esc(&b),
            esc(&rb),
            esc(&ra)
        );
        assert!(Corpus::parse(&adjacent).unwrap_err().contains("no RSP"));
    }

    /// An unpaired v2 CMD stays an error naming its tid, as does an RSP on a
    /// tid with no open CMD.
    #[test]
    fn an_unpaired_v2_cmd_is_an_error_naming_the_tid() {
        let cmd = frame(&[0, 0, 1, 0, 0, 0, 0x11, 0x83]);
        let err = Corpus::parse(&v2("CMD", 5, 0, "restool", &cmd)).unwrap_err();
        assert!(err.contains("trailing CMD with no RSP on tid 5"), "{err}");
        let err = Corpus::parse(&v2("RSP", 6, 0, "restool", &cmd)).unwrap_err();
        assert!(err.contains("no preceding CMD on tid 6"), "{err}");
    }

    #[test]
    fn a_short_frame_is_an_error() {
        assert!(
            Corpus::parse("CMD fd=3 \\x00\\x01\nRSP ret=0 \\x00")
                .unwrap_err()
                .contains("expected 64")
        );
    }

    #[test]
    fn the_attach_banner_is_tolerated_like_a_blank_line() {
        let esc = |f: &[u8; FRAME_LEN]| -> String { f.iter().map(|&b| escape_byte(b)).collect() };
        let cmd = frame(&[0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x11, 0x83]);
        let rsp = frame(&[0xd1, 0, 0, 0, 0, 0, 0x11, 0x83]);
        let text = format!(
            "Attaching 2 probes...\nCMD fd=3 {}\nRSP ret=0 {}\n",
            esc(&cmd),
            esc(&rsp)
        );
        let corpus = Corpus::parse(&text).expect("banner tolerated like a blank");
        assert_eq!(corpus.steps.len(), 1);
        assert_eq!(corpus.steps[0].cmd_id, 0x8311);
    }

    #[test]
    fn an_arbitrary_non_cmd_line_is_still_an_error() {
        assert!(
            Corpus::parse("totally bogus line")
                .unwrap_err()
                .contains("neither a CMD nor an RSP")
        );
        assert!(
            Corpus::parse("Attaching probes now")
                .unwrap_err()
                .contains("neither a CMD nor an RSP")
        );
    }

    #[test]
    fn the_filter_constant_is_the_transport_request() {
        assert_eq!(MC_IOCTL_CMD, 0xc040_52e0);
    }

    /// The program reads both frames from `mc_send_command`'s kernel struct,
    /// keyed on the unchanged ioctl-entry predicate, and the ioctl exit clears
    /// every stash (tier-c-families design D6).
    #[test]
    fn the_program_taps_mc_send_command_under_the_ioctl_predicate() {
        let p = BpftraceRecorder::program();
        let predicate = format!(
            "tracepoint:syscalls:sys_enter_ioctl /(comm == \"restool\" || pid == {}) && args->cmd == 0xc04052e0/ \
             {{ @p[tid] = args->arg; @fd[tid] = args->fd; }}",
            std::process::id()
        );
        assert!(p.starts_with(&predicate), "{p}");
        for probe in [
            "kprobe:mc_send_command /@p[tid] != 0/ { @k[tid] = arg1; printf(\"CMD ns=%llu cpu=%d pid=%d tid=%d fd=%d comm=%s %r\\n\"",
            "nsecs, cpu, pid, tid, @fd[tid], comm, buf(arg1, 64)); }",
            "kretprobe:mc_send_command /@k[tid] != 0/ { printf(\"RSP ns=%llu cpu=%d pid=%d tid=%d ret=%d comm=%s %r\\n\"",
            "nsecs, cpu, pid, tid, (int32)retval, comm, buf(@k[tid], 64)); @k[tid] = 0; }",
            "tracepoint:syscalls:sys_exit_ioctl /@p[tid] != 0/ { @p[tid] = 0; @fd[tid] = 0; @k[tid] = 0; }",
            "END { clear(@p); clear(@fd); clear(@k); }",
        ] {
            assert!(p.contains(probe), "missing {probe:?} in {p}");
        }
        assert_eq!(p.matches("printf").count(), 2, "one CMD and one RSP line");
        assert!(
            !p.contains("delete("),
            "delete of an absent key warns into stdout: {p}"
        );
    }

    /// The `mc_send_command` tap's output: an answered pair and a refused one
    /// whose RSP keeps the command's params under the firmware-written header
    /// (`src_id` 0xd1, STATUS 0x8 `NO_RESOURCE`, `ret=-119` ENAVAIL).
    fn kernel_tap_fixture() -> (String, [u8; FRAME_LEN], [u8; FRAME_LEN]) {
        let open = frame(&[0, 0, 1, 0, 0, 0, 0x21, 0x80, 0x07]);
        let mut refused = open;
        refused[0] = 0xd1;
        refused[2] = 0x08;
        let get = frame(&[0, 0, 1, 0, 0, 0, 0x11, 0x83]);
        let answer = frame(&[0xd1, 0, 0, 0, 0, 0, 0x11, 0x83, 0x0a]);
        let text = [
            "Attaching 5 probes...\n".to_owned(),
            v2("CMD", 7, 0, "dpaa2-verify", &get),
            v2("RSP", 7, 0, "dpaa2-verify", &answer),
            v2("CMD", 7, 0, "dpaa2-verify", &open),
            v2("RSP", 7, -119, "dpaa2-verify", &refused),
        ]
        .concat();
        (text, open, refused)
    }

    /// The new program's lines parse unchanged: fd, ret, and both frames land.
    #[test]
    fn the_kernel_tap_output_parses_unchanged() {
        let (text, open, refused) = kernel_tap_fixture();
        let steps = Corpus::parse(&text)
            .expect("kernel tap output parses")
            .steps;
        assert_eq!(steps.len(), 2);
        assert_eq!((steps[0].fd, steps[0].ret, steps[0].cmd_id), (3, 0, 0x8311));
        assert_eq!((steps[1].fd, steps[1].refusal()), (3, Some(119)));
        assert_eq!(
            (steps[1].cmd.as_slice(), steps[1].rsp.as_slice()),
            (&open[..], &refused[..])
        );
    }

    /// The acceptance of tier-c-families task 6.0, synthetic
    /// `tier-c/kernel-tap@A1`: the refused pair the new tap emits reaches a
    /// witnessed verdict, not the bare-echo `Unwitnessed`.
    #[test]
    fn a_kernel_tapped_refusal_reaches_a_witnessed_verdict() {
        use dpaa2_hal::{Capabilities, McStatus};
        use dpaa2_mc::portal_judgment::HeldCapabilities;

        use crate::board::refusal::{RefusalVerdict, referee_refusal};

        let (text, _, _) = kernel_tap_fixture();
        let step = Corpus::parse(&text).unwrap().steps.remove(1);
        let held = HeldCapabilities {
            effective: Capabilities::NET_ADMIN,
        };
        let verdict = referee_refusal(&step, Capabilities::NONE, held).unwrap();
        assert!(
            matches!(
                verdict,
                RefusalVerdict::Agreed {
                    witnessed: McStatus::NoResource,
                    ..
                }
            ),
            "{verdict:?}"
        );
    }

    /// The escape reference the parser must invert exactly. Backslash (0x5c) is
    /// a printable, so bpftrace prints it as a single literal `\`.
    fn escape_byte(b: u8) -> String {
        match b {
            0x20..=0x7e => (b as char).to_string(),
            _ => format!("\\x{b:02x}"),
        }
    }

    proptest::proptest! {
        /// Every 64-byte frame with a unique 64-byte reading round-trips. A
        /// frame holding both a literal `[0x5c, x, hex, hex]` run and an
        /// escaped byte has several 64-byte readings (rule R3, bead
        /// dpaa2-controlplane-lah.21), so only that case is filtered out.
        #[test]
        fn unescape_inverts_the_reference_escape(
            bytes in proptest::collection::vec(proptest::prelude::any::<u8>(), FRAME_LEN)
        ) {
            let literal_run = bytes.windows(4).any(|w| {
                w[0] == 0x5c && w[1] == b'x' && hexpair(w[2], w[3]).is_some()
            });
            let escaped_byte = bytes.iter().any(|b| !(0x20..=0x7e).contains(b));
            proptest::prop_assume!(!(literal_run && escaped_byte));
            let escaped: String = bytes.iter().map(|&b| escape_byte(b)).collect();
            proptest::prop_assert_eq!(unescape(&escaped, 1).unwrap(), bytes);
        }
    }

    #[test]
    fn a_dead_tap_refuses_at_the_preamble() {
        let tmp = std::env::temp_dir();
        let mut rec = BpftraceRecorder::new("/nonexistent/bpftrace-xyz", tmp);
        let err = rec.preamble().unwrap_err();
        assert!(err.contains("bpftrace"), "{err}");
        assert!(err.contains("D7"), "{err}");
    }

    /// Regression (board sitting 2026-10-18, bpftrace v0.23.2): the attach
    /// banner lands on stdout, with stderr empty. A stub bpftrace reproducing
    /// that must still attach and parse — the old stderr-only detection and
    /// strict parser both loud-failed a healthy board here.
    #[test]
    fn the_preamble_accepts_the_banner_on_stdout_only() {
        use std::io::Write as _;
        use std::os::unix::fs::PermissionsExt as _;

        let _guard = STUB_EXEC
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("capture-stub-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let esc = |f: &[u8; FRAME_LEN]| -> String { f.iter().map(|&b| escape_byte(b)).collect() };
        let cmd = frame(&[0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x11, 0x83]);
        let rsp = frame(&[0xd1, 0, 0, 0, 0, 0, 0x11, 0x83]);
        let data = dir.join("capture.txt");
        std::fs::write(
            &data,
            format!(
                "Attaching 2 probes...\nCMD fd=3 {}\nRSP ret=0 {}\n",
                esc(&cmd),
                esc(&rsp)
            ),
        )
        .unwrap();

        // `--version` must answer fast: the preamble's precheck blocks on `output()`.
        let script = dir.join("bpftrace-stub.sh");
        let mut f = File::create(&script).unwrap();
        writeln!(
            f,
            "#!/bin/sh\ncase \"$1\" in --version) echo stub; exit 0;; esac\ncat {}\nsleep 30",
            data.display()
        )
        .unwrap();
        drop(f);
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mut rec = BpftraceRecorder::new(&script, &dir).with_restool("/bin/true");
        rec.preamble()
            .expect("banner on stdout only must attach and parse");
    }

    /// The refusal attributes the spawn cause instead of folding it into the
    /// dead-tap verdict: an unspawnable restool names restool, its path, and
    /// the dpsw-typestate D7 anchor.
    #[test]
    fn a_missing_restool_names_the_spawn_cause() {
        use std::io::Write as _;
        use std::os::unix::fs::PermissionsExt as _;

        let _guard = STUB_EXEC
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("capture-restool-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let esc = |f: &[u8; FRAME_LEN]| -> String { f.iter().map(|&b| escape_byte(b)).collect() };
        let cmd = frame(&[0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x11, 0x83]);
        let rsp = frame(&[0xd1, 0, 0, 0, 0, 0, 0x11, 0x83]);
        let data = dir.join("capture.txt");
        std::fs::write(
            &data,
            format!(
                "Attaching 2 probes...\nCMD fd=3 {}\nRSP ret=0 {}\n",
                esc(&cmd),
                esc(&rsp)
            ),
        )
        .unwrap();

        let script = dir.join("bpftrace-stub.sh");
        let mut f = File::create(&script).unwrap();
        writeln!(
            f,
            "#!/bin/sh\ncase \"$1\" in --version) echo stub; exit 0;; esac\ncat {}\nsleep 30",
            data.display()
        )
        .unwrap();
        drop(f);
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mut rec = BpftraceRecorder::new(&script, &dir).with_restool("/nonexistent/restool-xyz");
        let err = rec.preamble().unwrap_err();
        assert!(err.contains("restool"), "{err}");
        assert!(err.contains("/nonexistent/restool-xyz"), "{err}");
        assert!(err.contains("dpsw-typestate D7"), "{err}");
        assert!(!err.contains("dead tap"), "{err}");
    }

    /// A backslash byte (0x5c → a single `\`) and a literal space (0x20) at the
    /// very frame edge survive escape and parse byte-for-byte — the edge space
    /// pins the `\r`-only line trim that must not eat a legal payload byte.
    #[test]
    fn a_backslash_and_an_edge_space_round_trip() {
        let esc = |f: &[u8; FRAME_LEN]| -> String { f.iter().map(|&b| escape_byte(b)).collect() };
        let cmd = frame(&[0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x11, 0x83, 0x5c]);
        let mut rsp = frame(&[0xd1, 0, 0, 0, 0, 0, 0x11, 0x83]);
        rsp[FRAME_LEN - 1] = 0x20;
        let text = format!("CMD fd=3 {}\nRSP ret=0 {}\n", esc(&cmd), esc(&rsp));
        let corpus = Corpus::parse(&text).expect("backslash and edge space parse");
        assert_eq!(corpus.steps.len(), 1);
        assert_eq!(corpus.steps[0].cmd, cmd.to_vec());
        assert_eq!(corpus.steps[0].rsp, rsp.to_vec());
    }

    /// The exact board line (live capture-selftest.mc, bpftrace v0.23.2, the
    /// walk step whose object-index byte is 0x5c). bpftrace printed 0x5c as one
    /// literal `\`, so the text carries a single backslash before the next
    /// `\x00`, not three. Pinned VERBATIM as a Rust literal — not rebuilt with
    /// `escape_byte` — so it proves board truth, not escaper self-consistency.
    #[test]
    fn the_board_backslash_line_parses() {
        let esc = |f: &[u8; FRAME_LEN]| -> String { f.iter().map(|&b| escape_byte(b)).collect() };
        let cmd_line = format!(
            "CMD fd=3 \\x00\\x00\\x01\\x00t\\x02\\xa1\\x15\\{}",
            "\\x00".repeat(55)
        );
        let rsp = frame(&[0xd1, 0, 0, 0, 0x3e, 0x03, 0xa1, 0x15]);
        let text = format!("{cmd_line}\nRSP ret=0 {}\n", esc(&rsp));
        let corpus = Corpus::parse(&text).expect("board backslash line parses");
        assert_eq!(corpus.steps.len(), 1);
        assert_eq!(
            corpus.steps[0].cmd,
            frame(&[0x00, 0x00, 0x01, 0x00, 0x74, 0x02, 0xa1, 0x15, 0x5c]).to_vec()
        );
    }

    /// The 64-byte frame law settles a `\xHH` run that can only be literal: a
    /// frame of printables holding `[0x5c, b'x', b'4', b'1']` reads one byte
    /// short as an escape, so the one 64-byte reading is the literal one
    /// (rule R3, bead dpaa2-controlplane-lah.21).
    #[test]
    fn a_backslash_x_run_settled_by_length_parses_literal() {
        let esc = |f: &[u8; FRAME_LEN]| -> String { f.iter().map(|&b| escape_byte(b)).collect() };
        let mut cmd = [b'a'; FRAME_LEN];
        cmd[8..12].copy_from_slice(b"\\x41");
        let text = format!("CMD fd=3 {}\nRSP ret=0 {}\n", esc(&cmd), esc(&cmd));
        let corpus = Corpus::parse(&text).expect("length settles the run");
        assert_eq!(corpus.steps[0].cmd, cmd.to_vec());
    }

    /// The genuinely unsettleable collision fails loudly, naming the line: a
    /// frame `[0x5c, b'x', b'0', b'0']` then zeros has 61 `\x00` runs, one of
    /// which must be literal, so 61 readings are 64 bytes. A bare short field
    /// has no 64-byte reading at all.
    #[test]
    fn an_ambiguous_backslash_x_run_fails_loudly() {
        let esc = |f: &[u8; FRAME_LEN]| -> String { f.iter().map(|&b| escape_byte(b)).collect() };
        let cmd = frame(&[0x5c, 0x78, 0x30, 0x30]);
        let err = Corpus::parse(&format!("CMD fd=3 {}", esc(&cmd))).unwrap_err();
        assert!(err.contains("line 1: several readings"), "{err}");
        let err = Corpus::parse(&format!("CMD fd=3 {}", "\\x00".repeat(63))).unwrap_err();
        assert!(err.contains("line 1: no reading"), "{err}");
    }

    /// The self-test verdict tells the two refusals apart: a grammar breach
    /// carries the parse error text; a clean but empty corpus is the dead tap.
    #[test]
    fn the_self_test_verdict_splits_parse_error_from_dead_tap() {
        let parse_err = self_test_verdict("totally bogus line").unwrap_err();
        assert!(parse_err.contains("did not parse"), "{parse_err}");
        assert!(
            parse_err.contains("neither a CMD nor an RSP"),
            "{parse_err}"
        );
        assert!(parse_err.contains("D7"), "{parse_err}");
        let dead = self_test_verdict("Attaching 2 probes...\n").unwrap_err();
        assert!(dead.contains("a dead tap"), "{dead}");
        assert!(dead.contains("D7"), "{dead}");
    }

    /// The board label that ENOENT'd step 2 (live sitting 2026-10-18,
    /// V-DPSW-2) sanitizes to a slash-free, bounded stem — the `/` that made
    /// `File::create` target a nonexistent subdirectory is gone. Two long
    /// tags differing only past the bound still collide here, which is WHY
    /// the driver index-prefixes the label: the `{i:02}-` survives truncation
    /// and keeps the committed corpus names unique (ADR-0004 §6).
    #[test]
    fn the_sanitizer_is_slash_free_bounded_and_collides_past_the_bound() {
        let board = "DPSW-I3/I9 defer face: create the bindable reference dpsw + its dpmcp at root, WITHOUT a dpbp";
        let safe = sanitize_tag(board);
        assert!(!safe.contains('/'), "the slash is gone: {safe}");
        assert!(safe.len() <= TAG_MAX, "bounded: {}", safe.len());

        let a = sanitize_tag(&format!("{}-aaa", "x".repeat(TAG_MAX)));
        let b = sanitize_tag(&format!("{}-bbb", "x".repeat(TAG_MAX)));
        assert_eq!(a, b, "tags differing only past the bound collide");
    }

    /// A slashed tag must not ENOENT: `step` sanitizes it to a flat filename,
    /// so the recorder spawns, attaches, runs the step, and banks the capture
    /// file (live sitting 2026-10-18 — the raw `/` label failed `File::create`
    /// before the step ran). Reuses the stdout-banner stub pattern.
    #[test]
    fn a_slashed_step_tag_banks_a_sanitized_file() {
        use std::io::Write as _;
        use std::os::unix::fs::PermissionsExt as _;

        let _guard = STUB_EXEC
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("capture-slash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let script = dir.join("bpftrace-stub.sh");
        let mut f = File::create(&script).unwrap();
        writeln!(
            f,
            "#!/bin/sh\ncase \"$1\" in --version) echo stub; exit 0;; esac\necho 'Attaching 2 probes...'\nsleep 30"
        )
        .unwrap();
        drop(f);
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mut rec = BpftraceRecorder::new(&script, &dir);
        let tag = "00-DPSW-I3/I9 defer face: create the bindable reference dpsw";
        let mut ran = false;
        rec.step(tag, &mut || ran = true)
            .expect("a slashed tag must not ENOENT");
        assert!(ran, "the step ran");
        assert!(
            dir.join(format!("capture-{}.mc", sanitize_tag(tag)))
                .exists(),
            "the sanitized capture file is on disk"
        );
    }
}
