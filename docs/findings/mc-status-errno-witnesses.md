# MC status ↔ errno witnesses from the tier-C S2 sitting

Bead: dpaa2-controlplane-lvt1.17. Date: 2026-12-01. Sitting: V-TIERC-S2-1 rev 1
(tier-c-families task 7.2, design D6). Anchors: ADR-0021 (the `/dev/dprc.N` portal),
ADR-0026 (typed board facts and their evidence).

The S2 sitting fired the declared refusal probes under the ioctl tap. Each refused
pair below is banked under `models/board/V-TIERC-S2-1/corpus/`. The tap reads the
kernel's command buffer after the firmware answered, so the RSP line's STATUS byte
(byte 2 of the header) is the firmware's own status, and `ret` is the errno the
kernel hands back. `crates/dpaa2-verify/tests/refusal_differential.rs` re-derives every
verdict here from these files, board-free.

## 1. STATUS 0x6 maps to ENXIO (6)

The firmware answers CONFIG_ERROR (0x6), and the kernel returns ENXIO. Three frames
witness it, the first tap-witnessed 0x6 in the corpus:

| Probe | Leg | CMD | RSP (STATUS 0x6, `ret=-6`) |
|---|---|---|---|
| `dpaiop.create` (0x90a1) | portal | `capture-refusal-probes-portal-dpaiop-create.mc@L4` | `@L5` |
| `dpaiop.create` (0x90a1) | restool | `capture-refusal-probes-restool-dpaiop-create.mc@L6` | `@L7` |
| `dpaiop.open` of the never-created dpaiop.0 (0x80a1) | portal | `capture-refusal-probes-portal-dpaiop-open-absent.mc@L2` | `@L3` |

restool reads the same create refusal back as `exit 250: MC error: Configuration error
(status 0x6)` (`models/board/V-TIERC-S2-1/record/dpaiop-transcript.jsonl@L4`), so its
errno-to-status guess holds for this errno. LX2160 has no AIOP, which is why the create
refuses (`docs/baseline/dpaiop.md`, DPAIOP-I1). The `enxio` row of
`data/dpaa2/lx2160a/errors.cue` drops its `unwitnessed` marker and cites the three RSP
lines.

## 2. An open of a never-created object refuses 0x6, not 0x8

The `dpaiop-open-absent` probe declared an expected 0x8, borrowed from the V-FLIP-DPSW-1
dead-open precedent. The board falsified the guess: the RSP carries 0x6 under ENXIO
(`capture-refusal-probes-portal-dpaiop-open-absent.mc@L3`). The precedent is a different
case: the dpsw.open of the destroyed id 0 refused 0x8 under ENAVAIL
(`models/board/V-FLIP-DPSW-1/corpus/capture-deadopen-portal.mc@L3`). So an open of an
id that never existed reads as a configuration error, and an open of a destroyed id
reads as no resource. The declaration in `data/dpaa2/lx2160a/operands.cue` now expects
0x6.

## 3. STATUS 0x8 maps to ENAVAIL (119), witnessed again

Three more probes re-witness the known NO_RESOURCE (0x8) to ENAVAIL mapping:

| Probe | Leg | CMD | RSP (STATUS 0x8, `ret=-119`) |
|---|---|---|---|
| `dpaiop.destroy` of the absent dpaiop.0 (0x98a1) | portal | `capture-refusal-probes-portal-dpaiop-destroy-absent.mc@L4` | `@L5` |
| `dpaiop.get_api_version` on token 0 (0xa0a1) | portal | `capture-refusal-probes-portal-dpaiop-api-version-token0.mc@L2` | `@L3` |
| `dprtc.create` while dprtc.0 stands (0x9101) | portal | `capture-refusal-probes-portal-dprtc-create-second.mc@L4` | `@L5` |
| `dprtc.create` while dprtc.0 stands (0x9101) | restool | `capture-refusal-probes-restool-dprtc-create-second.mc@L6` | `@L7` |

The token-0 read is declared `unknown` by design, since either outcome banks; it banked
0x8, and the declaration keeps `unknown`. The destroy of an absent object refuses 0x8,
unlike the open of one (section 2).

## 4. The portal's own view lacks the status

Each probe's `portal` field in the transcripts reads "no status copied back"
(`record/dpaiop-transcript.jsonl@L3-L6`, `record/dprtc-transcript.jsonl@L3`), while the
tap shows the status byte written in every RSP above. The status verdict therefore
comes from the tap, never from the portal's return alone, as tier-c-families design D6 requires.
