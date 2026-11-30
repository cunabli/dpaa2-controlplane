#!/usr/bin/env python3
"""Count MC command verbs per object family across the banked .mc captures.

What: scans every `*.mc` capture under models/board/, decodes each 64-byte
CMD/RSP frame the bpftrace tap printed, and attributes each command word to a
family and verb from the restool flib headers (mc_v10/fsl_*_cmd.h). It prints
the per-family census and, with --out-dir, also writes census.txt and
census_long.csv there.

Why: the per-verb counts and the capture lines behind them are the evidence
the interface-descriptor IR cites (ADR-0026, change interface-descriptor-ir
design D6). This is the one sanctioned raw decoder over the capture corpora
(rule R3 escape, bead dpaa2-controlplane-fbb). It only reads the corpus.

With --evidence it also harvests the crates' capture citations into
data/dpaa2/lx2160a/evidence.cue (task 3.3).

Usage: python3 -I models/helpers/mc_census.py [--repo R] [--restool T] [--out-dir D] [--evidence]
"""
import argparse
import csv
import glob
import os
import re
from collections import Counter, defaultdict
from pathlib import Path

SCRIPT = Path(__file__).resolve()
REPO = SCRIPT.parents[2]  # models/helpers/mc_census.py -> repo root
ROOT = REPO.parent.parent

UNATTR = "unattributed"
AMBIG = object()  # token minted twice to different families

# v1 `CMD fd=<n> <frame>`, or v2 with ns/cpu/pid/tid before and comm after.
LINE_RE = re.compile(r"^(CMD|RSP) (?:(?:ns|cpu|pid|tid)=\d+ )*(fd|ret)=(-?\d+) (?:comm=\S+ )?(.*)$")
# #define DP<FAM>_CMDID_<VERB> <MACRO>(0xNNN)   (MACRO may be DPX_CMD, DPX_CMD_V2, DPX_CMD_V1 ...)
DEF_RE = re.compile(r"#define\s+(\w+?)_CMDID_(\w+)\s+\w+\(\s*(0x[0-9a-fA-F]+|\d+)\s*\)")
HEX2 = re.compile(r"[0-9a-fA-F]{2}")


def decode_payload(text):
    """Decode a bpftrace %r buffer into bytes (rule R3).

    The tap prints `buf(..., 64)` with %r: a printable byte (0x20..0x7e, the
    backslash included) appears as its raw character, any other byte as \\xNN.
    So a raw backslash is always one 0x5C byte, and a doubled backslash
    before xNN is [0x5C, NN]. The one unresolvable spelling, a raw 0x5C then
    the printable chars x, hex, hex, never occurs in the banked corpora (every
    line decodes to 64 bytes).
    """
    out = bytearray()
    i = 0
    n = len(text)
    while i < n:
        if text[i] == "\\" and text[i + 1:i + 2] == "x" and HEX2.fullmatch(text[i + 2:i + 4] or ""):
            out.append(int(text[i + 2:i + 4], 16))
            i += 4
        else:
            out.append(ord(text[i]))
            i += 1
    return bytes(out)


def parse_capture(path):
    """Return (frames, problems). frames = list of dicts with kind, num, bytes."""
    frames, problems = [], []
    with open(path, encoding="latin-1", newline="") as fh:
        for lineno, raw in enumerate(fh, 1):
            line = raw.rstrip("\r\n")
            if line == "" or line.startswith("Attaching "):
                continue
            m = LINE_RE.match(line)
            if not m:
                problems.append(f"{path}:{lineno}: unrecognised line {line[:40]!r}")
                continue
            kind, _, num, payload = m.group(1), m.group(2), int(m.group(3)), m.group(4)
            try:
                data = decode_payload(payload)
            except ValueError as exc:
                problems.append(f"{path}:{lineno}: {exc}")
                continue
            if len(data) != 64:
                problems.append(f"{path}:{lineno}: decoded {len(data)} bytes, expected 64")
                continue
            frames.append({"kind": kind, "num": num, "bytes": data, "line": lineno})
    return frames, problems


def word_fields(data):
    token = data[4] | (data[5] << 8)
    word = data[6] | (data[7] << 8)
    return token, word, word >> 4, word & 0xF


def build_header_maps(restool_dir):
    names = defaultdict(lambda: defaultdict(set))  # fam -> base -> {verb}
    problems = []
    for hdr in sorted(glob.glob(os.path.join(restool_dir, "fsl_*_cmd.h"))):
        with open(hdr, encoding="utf-8", errors="replace") as fh:
            for lineno, line in enumerate(fh, 1):
                if "CMDID" not in line or "#define" not in line:
                    continue
                m = DEF_RE.search(line)
                if not m:
                    problems.append(f"{os.path.basename(hdr)}:{lineno}: CMDID line not parsed: {line.strip()}")
                    continue
                fam, verb, base_s = m.group(1), m.group(2), m.group(3)
                names[fam][int(base_s, 0)].add(verb)
    base_fams = defaultdict(set)
    for fam, bases in names.items():
        for base in bases:
            base_fams[base].add(fam)
    return names, base_fams, problems


def attribute_capture(frames, names, base_fams, stats):
    """Attribute each CMD/RSP pair. Yields one tuple per command.

    Rule: a base defined by exactly one family names that family's verb, whatever
    the token. Such commands include CREATE/DESTROY, which MC sends on the DPRC
    handle, so their token belongs to the DPRC and is NOT the target family; the
    token-family disagreement is recorded as a conflict, not used. A shared base
    (CLOSE, GET_ATTR, ...) is attributed by token: OPEN's response mints the
    token, CLOSE retires it. Token 0 with a shared base stays unattributed.
    """
    if len(frames) % 2:
        stats["odd_frame_count"] += 1
    tokmap = {}
    for idx in range(0, len(frames) - 1, 2):
        cmd, rsp = frames[idx], frames[idx + 1]
        if cmd["kind"] != "CMD" or rsp["kind"] != "RSP":
            stats["alternation_violations"] += 1
            continue
        token, word, base, ver = word_fields(cmd["bytes"])
        fams = base_fams.get(base, set())
        if not fams:
            stats["no_header_match_words"][word] += 1
        tok_fam = None
        if token:
            t = tokmap.get(token)
            tok_fam = None if t is None or t is AMBIG else t
        fam, how = UNATTR, ""
        if len(fams) == 1:
            fam, how = next(iter(fams)), "base-unique"
        elif token == 0:
            how = "token0-shared-base" if fams else "token0-no-header"
        else:
            if tokmap.get(token) is None:
                how = "token-unseen"
            elif tokmap[token] is AMBIG:
                how = "token-ambiguous"
            else:
                fam, how = tokmap[token], "token"
        verb = None
        if fam != UNATTR:
            vs = names[fam].get(base)
            if vs is None:
                stats["base_not_in_family"][(fam, base)] += 1
            else:
                verb = "/".join(sorted(vs))
            if tok_fam is not None and tok_fam != fam:
                stats["token_base_conflict"][(tok_fam, fam, verb or f"{base:#05x}")] += 1
        is_err = rsp["num"] != 0
        yield fam, base, verb, word, how, is_err, fams, (cmd["line"], rsp["line"])

        # token lifecycle: OPEN mints a token from its response; CLOSE retires one.
        if fam != UNATTR and verb == "OPEN" and how == "base-unique" and not is_err:
            minted = rsp["bytes"][4] | (rsp["bytes"][5] << 8)
            if minted:
                prev = tokmap.get(minted)
                if prev is not None and prev is not AMBIG and prev != fam:
                    stats["token_collisions"] += 1
                    tokmap[minted] = AMBIG
                elif prev is AMBIG:
                    pass
                else:
                    tokmap[minted] = fam
        if fam != UNATTR and verb == "CLOSE" and how == "token" and not is_err:
            tokmap.pop(token, None)


# The two spellings a crate fixture cites a capture's evidence id
# <suite>/<stem>@L<line> with: a fixture tuple's "<id>" label, and a doc
# comment's evidence `<id>`. The id maps back to <suite>/corpus/<stem>.mc.
CITE_RES = (re.compile(r'"([\w-]+)/([\w.-]+)@L(\d+)"'),
            re.compile(r"evidence `([\w-]+)/([\w.-]+)@L(\d+)`\."))
# A frame-addressed <suite>/<stem>@F<index> id has no harvest path yet; the
# harvest refuses it rather than dropping it silently.
FRAME_CITE_RE = re.compile(r"[\w-]+/[\w.-]+@F\d+")

EVIDENCE_HEAD = """// generated by models/helpers/mc_census.py --evidence; do not edit by hand.
package lx2160a

import "cunabli.dev/dpaa2/dpaa2"

// Capture citations harvested from the crates' Rust sources, keyed by evidence id
// (ADR-0026, interface-descriptor-ir design D6).
_evidence: [ID=string]: dpaa2.#Evidence & {id: ID, provenance: _pin}
_evidence: {
"""

EVIDENCE_JOIN = """
// Every armed name is a raw row and every armed id a harvested citation.
_armed: [string]: [...or([for id, _ in _evidence {id}])]
_armedRows: [for name, _ in _armed {name & or([for r in _whitelist_raw {r.name}])}]

// The exported whitelist: the raw rows in kernel order, an armed row marked
// portal-backed with its evidence, so the schema's evidence floor applies.
// Each raw row is already a #WhitelistRow; restating the list constraint
// here would reorder every row's exported keys.
whitelist: [for r in _whitelist_raw {
	r
	for name, ids in _armed if name == r.name {
		portal_backed: true
		evidence: [for id in ids {_evidence[id]}]
	}
}]
"""


def write_evidence(repo, names, base_fams, counts):
    """Harvest the crates' capture citations into evidence.cue.

    Each citation's corpus line decodes to a command word; the word picks the
    whitelist row it crosses (mc-ioctl-policy.py's matcher over the exported
    rows), and its attributed family/verb names the census count kept in the
    row comment. A citation that is no frame line, or crosses no row, stops
    the harvest. Rerunning is byte-identical.
    """
    import importlib.util
    import json
    spec = importlib.util.spec_from_file_location("policy", SCRIPT.parent / "mc-ioctl-policy.py")
    policy = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(policy)
    rows = json.loads((repo / "data/dpaa2/lx2160a/gen/lx2160a.json").read_text())["whitelist"]
    entries = [dict(name=r["name"], value=r["value"], mask=r["mask"],
                    flags=int(r["check_module_id"]) | 2 * int(r["cap_net_admin"])) for r in rows]

    cites = set()
    # Every crate source and test, so no citation goes unharvested.
    for rs in sorted([*repo.glob("crates/*/src/**/*.rs"), *repo.glob("crates/*/tests/**/*.rs")]):
        text = rs.read_text()
        if m := FRAME_CITE_RE.search(text):
            raise SystemExit(f"{rs}: frame-addressed citation {m.group(0)} "
                             "is not yet harvestable (only @L<line> ids are)")
        for cre in CITE_RES:
            cites.update((f"{m.group(1)}/corpus/{m.group(2)}.mc", int(m.group(3)))
                         for m in cre.finditer(text))
    by_line = {}
    for f in sorted({f for f, _ in cites}):
        frames, _ = parse_capture(repo / "models/board" / f)
        for fam, base, verb, word, _, _, _, pair in attribute_capture(
                frames, names, base_fams, defaultdict(Counter)):
            label = f"{fam} {verb}" if verb else f"{fam} {base:#05x}"
            for line in pair:
                by_line[(f, line)] = (word, label)

    armed, evidence, bad = defaultdict(set), {}, []
    labels = defaultdict(set)
    for f, line in sorted(cites):
        if (f, line) not in by_line:
            bad.append(f"{f}:{line}: not a CMD/RSP frame line")
            continue
        word, label = by_line[(f, line)]
        e, refused = policy.match(entries, word)
        if e is None or refused:
            bad.append(f"{f}:{line}: word {word:#06x} ({label}) crosses no whitelist row")
            continue
        suite, stem = f.split("/", 1)[0], Path(f).stem
        eid = f"{suite}/{stem}@L{line}"
        evidence[eid] = (f, line)
        armed[e["name"]].add(eid)
        labels[e["name"]].add(label)
    if bad:
        raise SystemExit("unmappable citations:\n  " + "\n  ".join(bad))

    q = json.dumps
    L = [EVIDENCE_HEAD.rstrip("\n")]
    L += [f"\t{q(eid)}: {{file: {q('models/board/' + f)}, line: {line}}}"
          for eid, (f, line) in sorted(evidence.items())]
    L += ["}", "", "// Whitelist row -> the citations of the verbs crossing it; the comment",
          "// carries each verb's command count in the corpus census, under restool's",
          "// verb name (fsl_*_cmd.h); the row name stays the kernel's.", "_armed: {"]
    for name in sorted(armed):
        census = ", ".join(f"{lb}: {counts[tuple(lb.split(' ', 1))]}"
                           for lb in sorted(labels[name]))
        L.append(f"\t// {census}")
        L.append(f"\t{q(name)}: [")
        L += [f"\t\t{q(eid)}," for eid in sorted(armed[name])]
        L.append("\t]")
    L.append("}")
    out = repo / "data/dpaa2/lx2160a/evidence.cue"
    out.write_text("\n".join(L) + "\n" + EVIDENCE_JOIN)
    print(f"wrote {out}: {len(cites)} citations, {len(evidence)} evidence rows, "
          f"{len(armed)} whitelist rows armed")


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--repo", type=Path, default=REPO)
    ap.add_argument("--restool", type=Path, default=ROOT / "src/restool")
    ap.add_argument("--out-dir", type=Path, default=None,
                    help="also write census.txt and census_long.csv here")
    ap.add_argument("--evidence", action="store_true",
                    help="also harvest the crate citations into "
                         "data/dpaa2/lx2160a/evidence.cue")
    args = ap.parse_args()
    repo, restool_dir, out_dir = str(args.repo), str(args.restool / "mc_v10"), args.out_dir
    if out_dir:
        os.makedirs(out_dir, exist_ok=True)
    names, base_fams, hdr_problems = build_header_maps(restool_dir)

    # Decoder self-check against the known first frames.
    probe = os.path.join(repo, "models/board/V-DPSW-5/corpus/capture-02-step-1-flat-converge.mc")
    pframes, _ = parse_capture(probe)
    w0 = word_fields(pframes[0]["bytes"])[1]
    w1 = word_fields(pframes[2]["bytes"])[1]
    assert w0 == 0x8311, f"first CMD word {w0:#x}"
    assert w1 == 0x8051, f"second CMD word {w1:#x}"
    assert word_fields(pframes[0]["bytes"])[0] == 0, "first CMD token not 0"
    print(f"decoder self-check OK: first CMD {w0:#06x}, second CMD {w1:#06x}")

    files = sorted(glob.glob(os.path.join(repo, "models/board", "**", "*.mc"), recursive=True))
    counts = Counter()  # (fam, verb-label) -> n
    fam_total = Counter()
    fam_err = Counter()
    how_count = Counter()
    per_dir = defaultdict(lambda: Counter())
    all_problems = list(hdr_problems)
    no_header = Counter()
    base_not_in_family = Counter()
    stats_total = Counter()
    conflicts = Counter()
    versions = Counter()
    global_names = defaultdict(set)
    for fam, bases in names.items():
        for base, vs in bases.items():
            global_names[base] |= vs

    for path in files:
        rel = os.path.relpath(path, repo)
        d = os.path.dirname(rel)
        frames, probs = parse_capture(path)
        all_problems += probs
        stats = Counter()
        stats["no_header_match_words"] = Counter()
        stats["base_not_in_family"] = Counter()
        stats["token_base_conflict"] = Counter()
        for fam, base, verb, word, how, is_err, fams, _ in attribute_capture(frames, names, base_fams, stats):
            versions[word & 0xF] += 1
            per_dir[d]["commands"] += 1
            per_dir[d][f"how:{how}"] += 1
            how_count[how] += 1
            fam_total[fam] += 1
            if is_err:
                fam_err[fam] += 1
            if fam == UNATTR:
                label = f"{base:#05x}" + (f" ({'/'.join(sorted(global_names[base]))})" if global_names.get(base) else " (no header row)")
                counts[(UNATTR, label)] += 1
            else:
                counts[(fam, verb if verb else f"{base:#05x} (base not in family header)")] += 1
        per_dir[d]["files"] += 1
        per_dir[d]["frames"] += len(frames)
        for w, c in stats["no_header_match_words"].items():
            no_header[w] += c
        for k, c in stats["base_not_in_family"].items():
            base_not_in_family[k] += c
        for k in ("odd_frame_count", "alternation_violations", "token_collisions"):
            stats_total[k] += stats[k]
        for k, c in stats["token_base_conflict"].items():
            conflicts[k] += c
        per_dir[d]["file_list"] += 0

    # ---- outputs ----
    lines = []
    lines.append("# MC command census (all banked .mc corpora)")
    lines.append(f"files: {len(files)}  commands attributed: {sum(fam_total.values())}")
    lines.append("")
    lines.append("## Per family: commands, errors (RSP ret!=0), distinct verbs, verb:count")
    fam_order = sorted(fam_total, key=lambda f: (f == UNATTR, -fam_total[f]))
    for fam in fam_order:
        verbs = sorted([(v, c) for (f, v), c in counts.items() if f == fam], key=lambda x: -x[1])
        lines.append(f"{fam:<13} cmds={fam_total[fam]:<7} err={fam_err[fam]:<6} verbs={len(verbs):<3} " +
                     ", ".join(f"{v}:{c}" for v, c in verbs))
    lines.append("")
    lines.append("## Attribution path counts")
    for how, c in how_count.most_common():
        lines.append(f"  {how or '(none)':<22} {c}")
    lines.append("")
    lines.append("## Per corpus directory totals")
    for d in sorted(per_dir):
        p = per_dir[d]
        lines.append(f"{d}: files={p['files']} frames={p['frames']} commands={p['commands']} "
                     f"attributed={p['commands'] - p.get('how:token-unseen', 0) - p.get('how:token-ambiguous', 0) - p.get('how:token0-shared-base', 0) - p.get('how:token0-no-header', 0)} "
                     f"unattributed={p.get('how:token-unseen', 0) + p.get('how:token-ambiguous', 0) + p.get('how:token0-shared-base', 0) + p.get('how:token0-no-header', 0)}")
    lines.append("")
    lines.append("## Version nibbles seen (word & 0xf): " + ", ".join(f"{k}:{v}" for k, v in sorted(versions.items())))
    lines.append("")
    lines.append("## FLAG: command words whose base matched NO header row")
    if no_header:
        for w, c in no_header.most_common():
            lines.append(f"  word={w:#06x} base={w >> 4:#05x} count={c}")
    else:
        lines.append("  none")
    lines.append("")
    lines.append("## FLAG: base seen under a family whose header does not define it")
    if base_not_in_family:
        for (f, b), c in base_not_in_family.most_common():
            lines.append(f"  {f} base={b:#05x} count={c}")
    else:
        lines.append("  none")
    lines.append("")
    lines.append(f"## Integrity: odd_frame_count={stats_total['odd_frame_count']} "
                 f"alternation_violations={stats_total['alternation_violations']} "
                 f"token_collisions={stats_total['token_collisions']}")
    lines.append("## Token-vs-base conflicts (token says family A, unique base says B): expected for CREATE/DESTROY sent on DPRC handle")
    for (tf, bf, v), c in conflicts.most_common():
        lines.append(f"  token-family={tf} base-family={bf} verb={v} count={c}")
    lines.append(f"## Parse problems: {len(all_problems)}")
    for p in all_problems[:50]:
        lines.append("  " + p)

    # leaf-family check
    lines.append("")
    lines.append("## Leaf candidates: distinct verbs seen; create/destroy/set present?")
    for fam in ["dpseci", "dpmac", "dpbp", "dpio", "dpcon", "dpmcp"]:
        F = fam.upper()
        seen = sorted(v for (f, v) in counts if f == F)
        hdr = sorted(v for b in names.get(F, {}) for v in names[F][b])
        wr = [v for v in seen if re.match(r"(CREATE|DESTROY|SET)", v)]
        lines.append(f"{fam}: distinct verbs seen={len(seen)} (header defines {len(hdr)}); "
                     f"create/destroy/set seen: {', '.join(wr) if wr else 'NONE'}")

    text = "\n".join(lines) + "\n"
    if out_dir:
        with open(os.path.join(out_dir, "census.txt"), "w") as fh:
            fh.write(text)
        with open(os.path.join(out_dir, "census_long.csv"), "w", newline="") as fh:
            w = csv.writer(fh)
            w.writerow(["family", "verb", "commands"])
            for (f, v), c in sorted(counts.items(), key=lambda x: (x[0][0], -x[1])):
                w.writerow([f, v, c])
    print(text)
    if args.evidence:
        write_evidence(args.repo, names, base_fams, counts)


if __name__ == "__main__":
    main()
